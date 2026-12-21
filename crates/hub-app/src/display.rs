//! The TFT display, configured from the Configuratore (click the LCD on the
//! photo): 128×128 preview with a File / Editor switch, picture or GIF,
//! pixel editor, upload with progress and cancel, saved pictures. Uploads go through `hub_device::write` like the
//! Luci page (switch in Impostazioni, USB, AJAZZ app closed).

use crate::configurator::photo_view::Screen;
use crate::lighting::{Event, target};
use crate::pixel_editor::PixelEditor;
use crate::ui_kit::{self, self as panel};
use eframe::egui::{self, ColorImage, RichText, TextureHandle, TextureOptions, Vec2};
use hub_device::Snapshot;
use hub_device::write::{self, Progress};
use hub_i18n::tr;
use hub_imaging::{Fit, Prepared};
use hub_protocol::ops::TftImage;
use hub_protocol::ops::tft::{self, CHUNK_LEN};
use hub_protocol::{Operation, Timing};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

struct Loaded {
    path: PathBuf,
    prepared: Prepared,
    chunks: usize,
    textures: Vec<TextureHandle>,
}

struct SavedMedia {
    path: PathBuf,
    texture: TextureHandle,
}

/// How an upload ended.
enum Outcome {
    Sent(TftImage),
    /// Cancelled, then the previous display content or a safe fallback was sent.
    Restored,
    /// Cancelled, and the still picture could not be sent either.
    RestoreFailed(String),
    Failed(String),
}

struct Upload {
    progress: Progress,
    /// Set by the upload thread while it restores the display after a cancel.
    restoring: Arc<AtomicBool>,
    total: usize,
    done: Receiver<Outcome>,
}

pub struct DisplayPage {
    path_text: String,
    fit: Fit,
    loading: Option<Receiver<(PathBuf, Result<Prepared, String>)>>,
    loaded: Option<Loaded>,
    upload: Option<Upload>,
    media_dir: PathBuf,
    saved: Vec<SavedMedia>,
    previous_sent: Option<TftImage>,
    /// File (pictures and GIFs) or Editor (pixel by pixel).
    mode: Mode,
    editor: PixelEditor,
    /// The picture AJAZZ HUB last sent to the display (kept across
    /// restarts), and the source being sent right now.
    on_device: Option<Frames>,
    sending: Option<(PathBuf, Fit)>,
}

/// Frames of a picture for the previews, with their delays.
struct Frames {
    textures: Vec<TextureHandle>,
    delays_ms: Vec<u16>,
    /// First frame, to start the editor from.
    first: image::RgbaImage,
}

/// How the display is being set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    File,
    Editor,
}

/// File in the media folder that remembers the last picture sent.
const LAST_SENT: &str = "last-sent.txt";

impl DisplayPage {
    pub fn new(ctx: &egui::Context, media_dir: PathBuf) -> Self {
        let mut page = Self {
            path_text: String::new(),
            fit: Fit::Cover,
            loading: None,
            loaded: None,
            upload: None,
            media_dir,
            saved: Vec::new(),
            previous_sent: None,
            mode: Mode::File,
            editor: PixelEditor::new(ctx),
            on_device: None,
            sending: None,
        };
        page.refresh_saved(ctx);
        page.on_device = page
            .load_last_sent(ctx)
            .or_else(|| page.load_newest_saved(ctx));
        page
    }

    /// The picture last sent, from `last-sent.txt` ("cover" or "contain",
    /// then the path). `None` if nothing was sent or the file is gone.
    fn load_last_sent(&self, ctx: &egui::Context) -> Option<Frames> {
        let text = std::fs::read_to_string(self.media_dir.join(LAST_SENT)).ok()?;
        let (fit, path) = text.split_once('\n')?;
        let fit = if fit.trim() == "contain" {
            Fit::Contain
        } else {
            Fit::Cover
        };
        load_frames(ctx, std::path::Path::new(path.trim()), fit)
    }

    /// Without a remembered upload: the most recent picture in the media
    /// folder, which is most likely the one on the display.
    fn load_newest_saved(&self, ctx: &egui::Context) -> Option<Frames> {
        let newest = self.saved.first()?;
        load_frames(ctx, &newest.path, Fit::Cover)
    }

    /// The custom picture of the display: the loaded picture (how it will
    /// look), else the last one sent, else the most recent saved one.
    pub fn screen(&self, ui: &egui::Ui) -> Screen {
        if self.mode == Mode::Editor {
            // The drawing, live, on every preview.
            return Screen::Picture(self.editor.texture_id());
        }
        let frames = self
            .loaded
            .as_ref()
            .map(|l| (&l.textures, &l.prepared.image.delays_ms))
            .or_else(|| self.on_device.as_ref().map(|d| (&d.textures, &d.delays_ms)));
        frames
            .and_then(|(t, d)| t.get(frame_index(ui, t.len(), d)))
            .map_or(Screen::Empty, |t| Screen::Picture(t.id()))
    }

    fn refresh_saved(&mut self, ctx: &egui::Context) {
        let _ = std::fs::create_dir_all(&self.media_dir);
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&self.media_dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        matches!(
                            ext.to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "bmp" | "gif"
                        )
                    })
            })
            .collect();
        paths.sort_by(|a, b| {
            b.metadata()
                .and_then(|m| m.modified())
                .ok()
                .cmp(&a.metadata().and_then(|m| m.modified()).ok())
        });

        self.saved.clear();
        for path in paths {
            let Ok(prepared) = hub_imaging::load(&path, Fit::Cover) else {
                continue;
            };
            let Some(frame) = prepared.preview.first() else {
                continue;
            };
            let image = ColorImage::from_rgba_unmultiplied(
                [frame.width() as usize, frame.height() as usize],
                frame.as_raw(),
            );
            let texture = ctx.load_texture(
                format!("saved-{}", self.saved.len()),
                image,
                TextureOptions::NEAREST,
            );
            self.saved.push(SavedMedia { path, texture });
        }
    }

    fn save_media_copy(&self, path: &PathBuf) -> Option<PathBuf> {
        let _ = std::fs::create_dir_all(&self.media_dir);
        if path.starts_with(&self.media_dir) {
            return Some(path.clone());
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("immagine");
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("png");
        let mut target = self.media_dir.join(format!("{stem}.{ext}"));
        let mut copy = 2;
        while target.exists() {
            target = self.media_dir.join(format!("{stem}-{copy}.{ext}"));
            copy += 1;
        }
        std::fs::copy(path, &target).ok().map(|_| target)
    }

    fn start_loading(&mut self, ctx: &egui::Context, path: PathBuf) {
        let (tx, rx) = channel();
        let fit = self.fit;
        let ctx = ctx.clone();
        self.path_text = path.display().to_string();
        std::thread::spawn(move || {
            let result = hub_imaging::load(&path, fit).map_err(|e| e.to_string());
            let _ = tx.send((path, result));
            ctx.request_repaint();
        });
        self.loading = Some(rx);
    }

    /// Finishes background work; returns a message for the status bar.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Event> {
        if let Some(rx) = &self.loading
            && let Ok((path, result)) = rx.try_recv()
        {
            self.loading = None;
            return Some(match result {
                Ok(prepared) => {
                    let chunks = tft::encode(&prepared.image)
                        .map(|p| p.len() / CHUNK_LEN)
                        .unwrap_or(0);
                    let textures = textures(ctx, "tft", &prepared);
                    self.save_media_copy(&path);
                    self.refresh_saved(ctx);
                    self.loaded = Some(Loaded {
                        path,
                        prepared,
                        chunks,
                        textures,
                    });
                    Event::Info(
                        tr(
                            "Immagine pronta (non ancora inviata)",
                            "Image ready (not sent yet)",
                        )
                        .into(),
                    )
                }
                Err(e) => Event::Error(format!("{}: {e}", path.display())),
            });
        }
        if let Some(up) = &self.upload
            && let Ok(result) = up.done.try_recv()
        {
            self.upload = None;
            return Some(match result {
                Outcome::Sent(image) => {
                    self.previous_sent = Some(image);
                    self.remember_sent(ctx);
                    Event::Info(
                        tr("Immagine inviata al display", "Image sent to the display").into(),
                    )
                }
                Outcome::Restored => Event::Info(
                    tr(
                        "Invio annullato: display ripristinato al contenuto precedente disponibile",
                        "Sending cancelled: display restored to the previous content available",
                    )
                    .into(),
                ),
                Outcome::RestoreFailed(e) => Event::Error(tr!(
                    "Invio annullato e display incompleto ({e}). \
                     Scollega e ricollega la tastiera, poi invia di nuovo un'immagine.",
                    "Sending cancelled and display incomplete ({e}). \
                     Unplug and reconnect the device, then send an image again."
                )),
                Outcome::Failed(e) => Event::Error(tr!(
                    "Invio al display non riuscito: {e}",
                    "Sending to the display failed: {e}"
                )),
            });
        }
        None
    }

    /// Loads a file dropped on the window; returns whether a file is being dragged over it.
    fn take_dropped_file(&mut self, ui: &egui::Ui) -> bool {
        let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            self.start_loading(ui.ctx(), path);
        }
        ui.ctx().input(|i| !i.raw.hovered_files.is_empty())
    }

    fn file_row(&mut self, ui: &mut egui::Ui, width: f32) {
        ui.add(
            egui::TextEdit::singleline(&mut self.path_text)
                .hint_text(tr(
                    "Trascina qui un'immagine o scrivi il percorso",
                    "Drop an image here or type its path",
                ))
                .desired_width(width),
        );
        let can_open = !self.path_text.trim().is_empty() && self.loading.is_none();
        if ui
            .add_enabled(can_open, egui::Button::new(tr("Apri", "Open")))
            .clicked()
        {
            let path = PathBuf::from(self.path_text.trim().trim_matches('"'));
            self.start_loading(ui.ctx(), path);
        }
    }

    fn fit_row(&mut self, ui: &mut egui::Ui) {
        let before = self.fit;
        ui.selectable_value(
            &mut self.fit,
            Fit::Cover,
            tr("Riempi (ritaglia)", "Fill (crop)"),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.selectable_value(
            &mut self.fit,
            Fit::Contain,
            tr("Intera (bande nere)", "Whole (black bars)"),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
        if self.fit != before
            && let Some(l) = &self.loaded
        {
            let path = l.path.clone();
            self.start_loading(ui.ctx(), path);
        }
    }

    /// The picture last sent to the display, as a file in the media folder
    /// (copied there if it was sent from elsewhere), with its fit.
    pub fn current_picture(&self) -> Option<(PathBuf, Fit)> {
        let text = std::fs::read_to_string(self.media_dir.join(LAST_SENT)).ok()?;
        let (fit, path) = text.split_once('\n')?;
        let fit = if fit.trim() == "contain" {
            Fit::Contain
        } else {
            Fit::Cover
        };
        let path = PathBuf::from(path.trim());
        if path.starts_with(&self.media_dir) {
            return path.exists().then_some((path, fit));
        }
        // Same file already copied into the media folder?
        let name = path.file_name()?;
        let copy = self.media_dir.join(name);
        let same = |a: &std::path::Path, b: &std::path::Path| matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y);
        if copy.exists() && same(&copy, &path) {
            return Some((copy, fit));
        }
        self.save_media_copy(&path).map(|p| (p, fit))
    }

    /// A picture sent by someone else (a profile being applied) is now on the display.
    pub fn record_sent(&mut self, ctx: &egui::Context, path: PathBuf, fit: Fit, image: TftImage) {
        self.previous_sent = Some(image);
        self.sending = Some((path, fit));
        self.remember_sent(ctx);
        self.refresh_saved(ctx);
    }

    /// After a successful upload: the sent picture becomes what is on the
    /// display, also after a restart.
    fn remember_sent(&mut self, ctx: &egui::Context) {
        let Some((path, fit)) = self.sending.take() else {
            return;
        };
        let fit_name = match fit {
            Fit::Cover => "cover",
            Fit::Contain => "contain",
        };
        let _ = std::fs::create_dir_all(&self.media_dir);
        if let Err(e) = std::fs::write(
            self.media_dir.join(LAST_SENT),
            format!("{fit_name}\n{}", path.display()),
        ) {
            tracing::warn!(error = %e, "cannot remember the picture sent to the display");
        }
        if let Some(frames) = load_frames(ctx, &path, fit) {
            self.on_device = Some(frames);
        }
    }

    /// First frame of the custom picture (loaded, else last set), for the editor.
    fn current_image(&self) -> Option<image::RgbaImage> {
        self.loaded
            .as_ref()
            .and_then(|l| l.prepared.preview.first().cloned())
            .or_else(|| self.on_device.as_ref().map(|d| d.first.clone()))
    }

    /// The 128×128 preview with the File / Editor switch centred under it;
    /// in Editor mode the preview is the canvas, followed by the tools.
    pub fn preview_ui(&mut self, ui: &mut egui::Ui) -> Option<Event> {
        let mut event = None;
        panel::section(ui, tr("Anteprima 128×128", "Preview 128×128"), |ui| {
            let side = ui.available_width().min(300.0);
            match self.mode {
                Mode::File => {
                    let screen = self.screen(ui);
                    ui.vertical_centered(|ui| screen_square(ui, screen, side));
                    if screen == Screen::Empty {
                        ui.add_space(4.0);
                        panel::note(ui, tr("Nessuna immagine.", "No image."));
                    }
                }
                Mode::Editor => {
                    ui.vertical_centered(|ui| self.editor.canvas_ui(ui, side));
                    ui.add_space(6.0);
                    self.editor.view_bar(ui);
                }
            }
            ui.add_space(10.0);
            let before = self.mode;
            let (row, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), egui::Sense::hover());
            ui_kit::pill_switch(
                ui,
                "display-mode",
                row.center(),
                &mut self.mode,
                &[(Mode::File, "File"), (Mode::Editor, "Editor")],
                &[],
            );
            // The first time, the editor starts from the current picture.
            if before != self.mode
                && self.mode == Mode::Editor
                && !self.editor.touched
                && let Some(image) = self.current_image()
            {
                self.editor.load(&image);
            }
        });
        if self.mode == Mode::Editor {
            panel::section(ui, tr("Strumento", "Tool"), |ui| self.editor.tools_ui(ui));
            panel::section(ui, tr("Colore", "Colour"), |ui| self.editor.color_ui(ui));
            panel::section(ui, tr("Modifica", "Edit"), |ui| self.editor.actions_ui(ui));
            // Action row under the last card: start again from the picture
            // on the display (left), save and send the drawing (right).
            let current = self.current_image();
            let (restart, send) = ui_kit::action_bar(
                ui,
                Some((tr("Ripristina", "Reset"), current.is_some())),
                (tr("Usa nel display", "Use on the display"), true),
            );
            if restart.is_some_and(|r| {
                r.on_hover_text(tr(
                    "Riparti dall'immagine attuale",
                    "Start again from the current image",
                ))
                .clicked()
            }) && let Some(image) = current
            {
                self.editor.load(&image);
            }
            if send.clicked() {
                event = Some(self.save_drawing(ui.ctx()));
            }
        }
        event
    }

    /// Saves the drawing as a PNG in the media folder and loads it.
    fn save_drawing(&mut self, ctx: &egui::Context) -> Event {
        let _ = std::fs::create_dir_all(&self.media_dir);
        let stem = hub_device::local_time().map_or_else(
            || "disegno".to_owned(),
            |t| {
                format!(
                    "disegno-{:04}{:02}{:02}-{:02}{:02}{:02}",
                    t.year, t.month, t.day, t.hour, t.minute, t.second
                )
            },
        );
        let path = self.media_dir.join(format!("{stem}.png"));
        match self
            .editor
            .image()
            .save_with_format(&path, image::ImageFormat::Png)
        {
            Ok(()) => {
                self.refresh_saved(ctx);
                self.start_loading(ctx, path);
                self.mode = Mode::File;
                Event::Info(
                    tr(
                        "Disegno salvato e caricato: ora puoi inviarlo al display",
                        "Drawing saved and loaded: you can now send it to the display",
                    )
                    .into(),
                )
            }
            Err(e) => Event::Error(tr!(
                "Impossibile salvare il disegno: {e}",
                "Cannot save the drawing: {e}"
            )),
        }
    }

    /// The display section of the configurator panel in File mode: file,
    /// fit, upload with progress and saved items. Nothing in Editor mode
    /// (the editor is in [`Self::preview_ui`]).
    pub fn panel_ui(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        writes_enabled: bool,
    ) -> Option<Event> {
        let mut event = None;
        let hovering = self.take_dropped_file(ui);
        if self.mode == Mode::Editor {
            return None;
        }

        panel::section(ui, tr("Immagine o GIF", "Image or GIF"), |ui| {
            if let Some(l) = &self.loaded
                && l.prepared.truncated()
            {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr!(
                        "GIF di {} fotogrammi: verranno inviati i primi {}.",
                        "GIF of {} frames: the first {} will be sent.",
                        l.prepared.source_frames,
                        l.prepared.preview.len()
                    ),
                );
            }
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 56.0).max(80.0);
                self.file_row(ui, width);
            });
            ui.horizontal_wrapped(|ui| self.fit_row(ui));
            if hovering {
                ui.label(
                    RichText::new(tr(
                        "Rilascia il file per caricarlo",
                        "Drop the file to load it",
                    ))
                    .strong(),
                );
            }
            if self.loading.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Conversione…", "Converting…"));
                });
            }
            if self.loaded.is_some() {
                ui.add_space(4.0);
                if let Some(e) = self.upload_bar(ui, snapshot, writes_enabled) {
                    event = Some(e);
                }
            }
        });

        if !self.saved.is_empty() {
            panel::section(ui, tr("Elementi salvati", "Saved items"), |ui| {
                if let Some(e) = self.saved_ui(ui) {
                    event = Some(e);
                }
            });
        }
        event
    }

    /// Thumbnails of the saved pictures: click loads; the × on hover or the
    /// right-click menu deletes; the menu also opens one in the editor.
    fn saved_ui(&mut self, ui: &mut egui::Ui) -> Option<Event> {
        enum Action {
            Load(usize),
            Edit(usize),
            Delete(usize),
        }
        let p = crate::theme::palette(ui);
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
            for (i, media) in self.saved.iter().enumerate() {
                let name = media
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("immagine");
                let (rect, thumb) = ui.allocate_exact_size(Vec2::splat(56.0), egui::Sense::click());
                let thumb = thumb.on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter().image(
                    media.texture.id(),
                    rect,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                // Delete badge, on top of the thumbnail.
                let close = egui::Rect::from_center_size(
                    rect.right_top() + egui::vec2(-9.0, 9.0),
                    Vec2::splat(16.0),
                );
                let close_response = ui
                    .interact(
                        close,
                        egui::Id::unique(("saved-delete", i)),
                        egui::Sense::click(),
                    )
                    .on_hover_text(tr("Elimina", "Delete"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if thumb.hovered() || close_response.hovered() {
                    let fill = if close_response.hovered() {
                        p.accent
                    } else {
                        egui::Color32::from_black_alpha(190)
                    };
                    let c = close.center();
                    ui.painter().circle_filled(c, 8.0, fill);
                    let stroke = egui::Stroke::new(1.5, egui::Color32::WHITE);
                    let d = 3.0;
                    ui.painter()
                        .line_segment([c + egui::vec2(-d, -d), c + egui::vec2(d, d)], stroke);
                    ui.painter()
                        .line_segment([c + egui::vec2(-d, d), c + egui::vec2(d, -d)], stroke);
                }
                if close_response.clicked() {
                    action = Some(Action::Delete(i));
                } else if thumb.clicked() {
                    action = Some(Action::Load(i));
                }
                thumb
                    .on_hover_text(tr!(
                        "{name} — clic per caricare, tasto destro per altro",
                        "{name} — click to load, right click for more"
                    ))
                    .context_menu(|ui| {
                        if ui.button(tr("Carica", "Load")).clicked() {
                            action = Some(Action::Load(i));
                            ui.close();
                        }
                        if ui
                            .button(tr("Modifica nell'editor", "Edit in the editor"))
                            .clicked()
                        {
                            action = Some(Action::Edit(i));
                            ui.close();
                        }
                        if ui.button(tr("Elimina", "Delete")).clicked() {
                            action = Some(Action::Delete(i));
                            ui.close();
                        }
                    });
            }
        });
        let ctx = ui.ctx().clone();
        match action? {
            Action::Load(i) => {
                let path = self.saved[i].path.clone();
                self.start_loading(&ctx, path);
                None
            }
            Action::Edit(i) => {
                let path = self.saved[i].path.clone();
                match hub_imaging::load(&path, Fit::Cover) {
                    Ok(prepared) => {
                        if let Some(first) = prepared.preview.first() {
                            self.editor.load(first);
                            self.mode = Mode::Editor;
                        }
                        None
                    }
                    Err(e) => Some(Event::Error(format!("{}: {e}", path.display()))),
                }
            }
            Action::Delete(i) => {
                let path = self.saved[i].path.clone();
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("immagine")
                    .to_owned();
                let result = std::fs::remove_file(&path);
                self.refresh_saved(&ctx);
                Some(match result {
                    Ok(()) => Event::Info(tr!("«{name}» eliminato", "“{name}” deleted")),
                    Err(e) => Event::Error(tr!(
                        "Impossibile eliminare «{name}»: {e}",
                        "Cannot delete “{name}”: {e}"
                    )),
                })
            }
        }
    }

    fn upload_bar(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        writes_enabled: bool,
    ) -> Option<Event> {
        let l = self.loaded.as_ref()?;
        if let Some(up) = &self.upload {
            let done = up.progress.chunks_done.load(Ordering::Relaxed);
            let cancelling = up.progress.cancel.load(Ordering::Relaxed);
            ui.horizontal(|ui| {
                ui.add(
                    egui::ProgressBar::new(done as f32 / up.total.max(1) as f32)
                        .desired_width((ui.available_width() - 90.0).clamp(120.0, 320.0))
                        .text(format!("{done} / {}", up.total)),
                );
                if up.restoring.load(Ordering::Relaxed) {
                    ui.spinner();
                    ui.label(tr("Ripristino del display…", "Restoring the display…"));
                } else if cancelling {
                    ui.label(tr("Annullamento…", "Cancelling…"));
                } else if ui
                    .button(tr("Annulla", "Cancel"))
                    .on_hover_text(tr(
                        "Interrompe l'invio e ripristina l'ultimo contenuto inviato \
                         con successo; altrimenti usa il primo fotogramma.",
                        "Stops sending and restores the last content sent \
                         successfully; otherwise uses the first frame.",
                    ))
                    .clicked()
                {
                    up.progress.cancel.store(true, Ordering::Relaxed);
                }
            });
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return None;
        }

        let operation = Operation::UploadTft(l.prepared.image.clone());
        let target = target(snapshot, &operation);
        let mut event = None;
        ui.vertical(|ui| {
            let ready = writes_enabled && target.is_ok();
            if ui_kit::primary_action(ui, ready, tr("Invia al display", "Send to the display"))
                .clicked()
                && let Ok(d) = &target
            {
                let device = (*d).clone();
                let progress = Progress::default();
                let shared = progress.clone();
                let restoring = Arc::new(AtomicBool::new(false));
                let restoring_flag = restoring.clone();
                let restore_image = self.previous_sent.clone();
                let sent_image = l.prepared.image.clone();
                self.sending = Some((l.path.clone(), self.fit));
                let (tx, rx) = channel();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let timing = Timing::default();
                    let cancel = shared.cancel.clone();
                    let result = match write::send_with_progress(
                        &device,
                        &operation,
                        &[],
                        &timing,
                        shared,
                    ) {
                        Ok(report) => report.result.map_err(|e| e.to_string()),
                        Err(refusal) => Err(refusal.to_string()),
                    };
                    let outcome = match result {
                        Ok(()) => Outcome::Sent(sent_image),
                        // Cancelled: the display holds a new header and old frames.
                        Err(_) if cancel.load(Ordering::Relaxed) => {
                            restoring_flag.store(true, Ordering::Relaxed);
                            ctx.request_repaint();
                            let Operation::UploadTft(image) = &operation else {
                                unreachable!("the display page only uploads images")
                            };
                            let restore_image =
                                restore_image.unwrap_or_else(|| hub_protocol::ops::TftImage {
                                    frames: image.frames.first().cloned().into_iter().collect(),
                                    delays_ms: vec![],
                                });
                            match write::recover_tft(&device, &restore_image, &timing) {
                                Ok(r) => match r.result {
                                    Ok(()) => Outcome::Restored,
                                    Err(e) => Outcome::RestoreFailed(e.to_string()),
                                },
                                Err(refusal) => Outcome::RestoreFailed(refusal.to_string()),
                            }
                        }
                        Err(e) => Outcome::Failed(e),
                    };
                    let _ = tx.send(outcome);
                    ctx.request_repaint();
                });
                self.upload = Some(Upload {
                    progress,
                    restoring,
                    total: l.chunks,
                    done: rx,
                });
                event = Some(Event::Info(
                    tr("Invio al display…", "Sending to the display…").into(),
                ));
            }
            if !writes_enabled {
                ui.label(
                    RichText::new(tr(
                        "Scritture disattivate: abilitale in Impostazioni.",
                        "Writes are off: turn them on in Settings.",
                    ))
                    .weak(),
                );
            } else if let Err(reason) = &target {
                ui.colored_label(ui.visuals().warn_fg_color, reason);
            }
        });
        event
    }
}

/// The display content, `size` points square, on black.
pub fn screen_square(ui: &mut egui::Ui, screen: Screen, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, egui::Color32::BLACK);
    crate::configurator::photo_view::paint_screen_content(painter, rect, screen);
    painter.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0, crate::theme::palette(ui).border),
        egui::StrokeKind::Outside,
    );
}

/// Every frame of a picture or GIF file, ready for the previews.
fn load_frames(ctx: &egui::Context, path: &std::path::Path, fit: Fit) -> Option<Frames> {
    let prepared = hub_imaging::load(path, fit).ok()?;
    Some(Frames {
        textures: textures(ctx, "tft-sent", &prepared),
        delays_ms: prepared.image.delays_ms.clone(),
        first: prepared.preview.first()?.clone(),
    })
}

/// 128×128 textures of every frame of a prepared picture.
fn textures(ctx: &egui::Context, name: &str, prepared: &Prepared) -> Vec<TextureHandle> {
    prepared
        .preview
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let img = ColorImage::from_rgba_unmultiplied(
                [f.width() as usize, f.height() as usize],
                f.as_raw(),
            );
            ctx.load_texture(format!("{name}-{i}"), img, TextureOptions::NEAREST)
        })
        .collect()
}

/// Frame of a picture or GIF of `count` frames to show now, following the delays.
fn frame_index(ui: &egui::Ui, count: usize, delays: &[u16]) -> usize {
    if count > 1 {
        let cycle: u64 = delays.iter().map(|&d| u64::from(d)).sum::<u64>().max(1);
        let now = (ui.input(|i| i.time) * 1000.0) as u64 % cycle;
        let mut acc = 0;
        let mut idx = 0;
        for (i, &d) in delays.iter().enumerate() {
            acc += u64::from(d);
            if now < acc {
                idx = i;
                break;
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(15));
        idx
    } else {
        0
    }
}
