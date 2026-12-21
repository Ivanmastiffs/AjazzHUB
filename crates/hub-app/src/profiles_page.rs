//! "Profili" page (phase 10): complete keyboard setups. A profile holds the
//! lighting, both key layers, the macro library and optionally the display
//! picture. Applying one rewrites all of them, always in the same order
//! (macros, base layer, Fn layer, lighting, display), so switching profile
//! gives the same keyboard every time whatever was on it before.
//!
//! New profiles are taken from what AJAZZ HUB last applied to the keyboard,
//! so the user's existing changes (Home → Stamp) are part of them. Export
//! writes a self-contained JSON (picture embedded) to Downloads; import takes
//! a JSON dropped on the page.

use crate::display::DisplayPage;
use crate::keymaps::KeymapEditor;
use crate::lighting::{self, to_operation};
use crate::theme::palette;
use crate::ui_kit::{self as kit, Icon};
use eframe::egui::{self, RichText};
use hub_config::{AppliedKeys, DisplayFit, DisplayPicture, Lighting, Profile, ProfileStore};
use hub_device::Snapshot;
use hub_device::write;
use hub_i18n::tr;
use hub_imaging::Fit;
use hub_protocol::ops::{Layer, TftImage};
use hub_protocol::{Operation, Timing};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};

/// What applying a profile changed, for the rest of the app to record.
pub struct Applied {
    pub name: String,
    /// Keymap and macro writes that succeeded, in order.
    pub key_writes: Vec<Operation>,
    /// The lighting, if it was written.
    pub lighting: Option<Lighting>,
    /// The display picture, if it was sent.
    pub display: Option<(PathBuf, Fit, TftImage)>,
    /// First failure; the steps after it were not sent.
    pub error: Option<String>,
}

pub enum Event {
    Info(String),
    Error(String),
    Applied(Applied),
    /// The active profile was renamed or deleted (`None`).
    ActiveRenamed(Option<String>),
}

/// What the page needs from the rest of the app for one frame.
pub struct Inputs<'a> {
    pub snapshot: Option<&'a Snapshot>,
    pub writes_enabled: bool,
    /// Lighting last applied, else the one on the Luci page.
    pub lighting: Lighting,
    pub lighting_applied: bool,
    pub keys: &'a KeymapEditor,
    pub display: &'a DisplayPage,
    pub active: Option<&'a str>,
}

/// One step of applying a profile, as shown while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Macros,
    Base,
    Fn,
    Lighting,
    Display,
}

impl Step {
    fn label(self) -> &'static str {
        match self {
            Step::Macros => "macro",
            Step::Base => tr("livello base", "base layer"),
            Step::Fn => tr("livello Fn", "Fn layer"),
            Step::Lighting => "luci",
            Step::Display => tr("display (alcuni secondi)", "display (a few seconds)"),
        }
    }
}

struct Job {
    steps: Vec<Step>,
    current: Arc<AtomicUsize>,
    done: Receiver<Applied>,
}

pub struct ProfilesPage {
    store: ProfileStore,
    /// Saved profiles with their one-line summary.
    names: Vec<(String, String)>,
    /// The app's display media folder (pictures of the profiles).
    media: PathBuf,
    selected: Option<String>,
    /// Content of the selected profile.
    loaded: Option<Profile>,
    /// Name field of the selected profile.
    name_edit: String,
    confirm_delete: bool,
    job: Option<Job>,
}

impl ProfilesPage {
    pub fn new(store: ProfileStore, media: PathBuf) -> Self {
        let mut page = Self {
            store,
            names: Vec::new(),
            media,
            selected: None,
            loaded: None,
            name_edit: String::new(),
            confirm_delete: false,
            job: None,
        };
        page.refresh();
        page
    }

    fn refresh(&mut self) {
        match self.store.list() {
            Ok(names) => {
                self.names = names
                    .into_iter()
                    .map(|n| {
                        let summary = self.store.load(&n).map_or_else(
                            |_| tr("file non leggibile", "file not readable").into(),
                            |p| short_summary(&p),
                        );
                        (n, summary)
                    })
                    .collect();
            }
            Err(e) => tracing::warn!(error = %e, "cannot list profiles"),
        }
    }

    fn select(&mut self, name: Option<String>) -> Option<Event> {
        self.confirm_delete = false;
        self.selected = name;
        self.loaded = None;
        let name = self.selected.clone()?;
        self.name_edit = name.clone();
        match self.store.load(&name) {
            Ok(p) => {
                self.loaded = Some(p);
                None
            }
            Err(e) => Some(Event::Error(tr!(
                "Impossibile leggere «{name}»: {e}",
                "Cannot read “{name}”: {e}"
            ))),
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Drains a finished apply.
    pub fn poll(&mut self) -> Option<Event> {
        let job = self.job.as_ref()?;
        let applied = job.done.try_recv().ok()?;
        self.job = None;
        Some(Event::Applied(applied))
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, inputs: &Inputs) -> Option<Event> {
        if self.selected.is_none() && !self.names.is_empty() {
            let first = inputs
                .active
                .filter(|a| self.names.iter().any(|(n, _)| n == a))
                .map(str::to_owned)
                .unwrap_or_else(|| self.names[0].0.clone());
            if let Some(e) = self.select(Some(first)) {
                return Some(e);
            }
        }
        let mut event = self.take_dropped(ui);

        kit::page_header(ui, tr("Profili", "Profiles"), None);
        let list_width = 280.0_f32.min(ui.available_width() * 0.4);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(list_width);
                // Library and import/export in one card.
                kit::panel(ui, |ui| {
                    if let Some(e) = self.library(ui, inputs) {
                        event = Some(e);
                    }
                    if let Some(e) = self.share_card(ui) {
                        event = Some(e);
                    }
                });
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_max_width(640.0);
                if let Some(e) = self.detail_card(ui, inputs) {
                    event = Some(e);
                }
            });
        });
        event
    }

    // ------------------------------------------------------------- library

    fn library(&mut self, ui: &mut egui::Ui, inputs: &Inputs) -> Option<Event> {
        let mut event = None;
        kit::section(ui, tr("Libreria", "Library"), |ui| {
            if self.names.is_empty() {
                kit::note(ui, tr("Nessun profilo.", "No profiles."));
                ui.add_space(6.0);
            }
            let mut clicked = None;
            egui::ScrollArea::vertical()
                .id_salt("profile-list")
                .max_height(360.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (name, detail) in &self.names {
                        let selected = self.selected.as_deref() == Some(name.as_str());
                        let tag = (inputs.active == Some(name.as_str())).then_some("attivo");
                        if kit::list_row(ui, name, detail, tag, selected).clicked() {
                            clicked = Some(name.clone());
                        }
                    }
                });
            if let Some(name) = clicked {
                event = self.select(Some(name));
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    !self.busy(),
                    egui::Button::new(tr("+  Nuovo profilo", "+  New profile"))
                        .min_size(egui::vec2(ui.available_width(), 30.0)),
                )
                .on_hover_text(tr(
                    "Salva la configurazione attuale della periferica in un nuovo profilo",
                    "Saves the device's current configuration in a new profile",
                ))
                .clicked()
            {
                let name = next_name(|n| self.store.exists(n));
                let profile = current_state(&name, inputs);
                event = Some(match self.store.save(&profile) {
                    Ok(_) => {
                        self.refresh();
                        self.select(Some(name.clone()));
                        Event::Info(tr!(
                            "Profilo «{name}» creato dalla configurazione attuale",
                            "Profile “{name}” created from the current configuration"
                        ))
                    }
                    Err(e) => Event::Error(tr!(
                        "Impossibile creare il profilo: {e}",
                        "Cannot create the profile: {e}"
                    )),
                });
            }
        });
        event
    }

    fn share_card(&mut self, ui: &mut egui::Ui) -> Option<Event> {
        let mut event = None;
        kit::section(ui, tr("Importa ed esporta", "Import and export"), |ui| {
            let hovering = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
            if hovering {
                ui.label(
                    RichText::new(tr(
                        "Rilascia il file per importarlo",
                        "Drop the file to import it",
                    ))
                    .strong(),
                );
            } else {
                kit::note(
                    ui,
                    tr(
                        "Trascina qui un file .json per importarlo.",
                        "Drop a .json file here to import it.",
                    ),
                );
            }
            ui.add_space(4.0);
            // One row: open the folder on the left, export on the right.
            let (row, _) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::hover());
            let mut left = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(row)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let open = left.add(
                egui::Button::new(tr("Apri cartella", "Open folder"))
                    .min_size(egui::vec2(110.0, 30.0)),
            );
            let mut right = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(row)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            if right
                .add_enabled(
                    self.selected.is_some(),
                    egui::Button::new(tr("Esporta", "Export")).min_size(egui::vec2(110.0, 30.0)),
                )
                .on_hover_text(tr(
                    "Un file .json con tutto il profilo, immagine del display compresa",
                    "A .json file with the whole profile, display image included",
                ))
                .clicked()
                && let Some(name) = self.selected.clone()
            {
                event = Some(self.export(&name));
            }
            if open.clicked() {
                let dir = self.store.dir().to_owned();
                let result = std::fs::create_dir_all(&dir)
                    .and_then(|()| std::process::Command::new("explorer").arg(&dir).spawn());
                if let Err(e) = result {
                    event = Some(Event::Error(tr!(
                        "Impossibile aprire {}: {e}",
                        "Cannot open {}: {e}",
                        dir.display()
                    )));
                }
            }
        });
        event
    }

    fn export(&mut self, name: &str) -> Event {
        let Some(dir) = downloads_dir() else {
            return Event::Error(
                tr(
                    "Cartella Download non trovata",
                    "Downloads folder not found",
                )
                .into(),
            );
        };
        let dest = free_file(&dir, name);
        let media = self.media_dir();
        match self.store.export(name, &media, &dest) {
            Ok(()) => {
                show_in_explorer(&dest);
                Event::Info(tr!(
                    "Profilo «{name}» esportato in {}",
                    "Profile “{name}” exported to {}",
                    dest.display()
                ))
            }
            Err(e) => Event::Error(tr!("Esportazione non riuscita: {e}", "Export failed: {e}")),
        }
    }

    fn media_dir(&self) -> PathBuf {
        self.media.clone()
    }

    /// Imports `.json` files dropped on the window while this page is shown.
    fn take_dropped(&mut self, ui: &egui::Ui) -> Option<Event> {
        let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        let mut event = None;
        for path in dropped {
            let is_json = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"));
            if !is_json {
                event = Some(Event::Error(tr!(
                    "{}: non è un profilo (serve un file .json)",
                    "{}: not a profile (a .json file is needed)",
                    path.display()
                )));
                continue;
            }
            event = Some(match self.store.import(&path, &self.media) {
                Ok(name) => {
                    self.refresh();
                    self.select(Some(name.clone()));
                    Event::Info(tr!(
                        "Profilo importato come «{name}»",
                        "Profile imported as “{name}”"
                    ))
                }
                Err(e) => Event::Error(tr!("Importazione non riuscita: {e}", "Import failed: {e}")),
            });
        }
        event
    }

    // -------------------------------------------------------------- detail

    fn detail_card(&mut self, ui: &mut egui::Ui, inputs: &Inputs) -> Option<Event> {
        let Some(profile) = self.loaded.clone() else {
            kit::card(ui, |ui| {
                kit::note(
                    ui,
                    tr(
                        "Seleziona o crea un profilo.",
                        "Select or create a profile.",
                    ),
                );
            });
            return None;
        };
        let mut event = None;
        let p = palette(ui);
        let in_sync = matches_keyboard(&profile, inputs);
        kit::card(ui, |ui| {
            // Name (rename on Enter or when leaving the field) and delete.
            ui.horizontal(|ui| {
                let response = ui.add_enabled(
                    !self.busy(),
                    egui::TextEdit::singleline(&mut self.name_edit)
                        .font(crate::theme::semibold(16.0))
                        .desired_width(ui.available_width() - 44.0)
                        .char_limit(64),
                );
                if response.lost_focus() && self.name_edit.trim() != profile.name {
                    event = Some(self.rename(&profile.name, inputs.active));
                }
                if kit::icon_button(
                    ui,
                    Icon::Trash,
                    tr("Elimina il profilo", "Delete the profile"),
                    !self.busy(),
                    false,
                )
                .clicked()
                {
                    self.confirm_delete = true;
                }
            });
            if self.confirm_delete {
                match kit::confirm_dialog(
                    ui,
                    "delete-profile",
                    tr("Eliminare il profilo?", "Delete the profile?"),
                    &tr!(
                        "«{}» verrà eliminato definitivamente.",
                        "“{}” will be deleted for good.",
                        profile.name
                    ),
                    tr("Elimina", "Delete"),
                ) {
                    Some(true) => {
                        self.confirm_delete = false;
                        event = Some(self.delete(&profile.name, inputs.active));
                    }
                    Some(false) => self.confirm_delete = false,
                    None => {}
                }
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let (color, text) = if in_sync {
                    (
                        p.success,
                        tr(
                            "Uguale alla configurazione della periferica",
                            "Same as the device configuration",
                        ),
                    )
                } else {
                    (
                        p.text_muted,
                        tr(
                            "Diverso dalla configurazione della periferica",
                            "Different from the device configuration",
                        ),
                    )
                };
                kit::dot(ui, color);
                ui.label(RichText::new(text).small().color(p.text_secondary));
            });
            kit::divider(ui);

            kit::section_title(ui, tr("Contenuto", "Contents"));
            kit::row(
                ui,
                tr("Luci", "Lighting"),
                lighting_summary(&profile.lighting),
            );
            match &profile.keys {
                Some(keys) => {
                    kit::row(
                        ui,
                        tr("Livello base", "Base layer"),
                        layer_summary(keys, Layer::Base),
                    );
                    kit::row(
                        ui,
                        tr("Livello Fn", "Fn layer"),
                        layer_summary(keys, Layer::Fn),
                    );
                    kit::row(ui, tr("Macro", "Macros"), macros_summary(keys));
                }
                None => kit::row(
                    ui,
                    tr("Tasti e macro", "Keys and macros"),
                    RichText::new(tr(
                        "non inclusi (profilo solo luci)",
                        "not included (lighting-only profile)",
                    ))
                    .color(p.text_muted),
                ),
            }
            let display_text = match &profile.display {
                Some(d) => format!("{} · {}", d.file, fit_label(d.fit)),
                None => tr(
                    "non incluso: il display resta com'è",
                    "not included: the display stays as it is",
                )
                .into(),
            };
            kit::row(ui, "Display", display_text);
            ui.add_space(4.0);
            let mut include = profile.display.is_some();
            let current_picture = inputs.display.current_picture();
            ui.add_enabled_ui(
                !self.busy() && (include || current_picture.is_some()),
                |ui| {
                    if ui
                        .checkbox(
                            &mut include,
                            tr(
                                "Includi l'immagine del display",
                                "Include the display image",
                            ),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(tr(
                            "L'invio dell'immagine richiede alcuni secondi e sostituisce \
                         quella attuale del display.",
                            "Sending the image takes a few seconds and replaces \
                         the one on the display.",
                        ))
                        .clicked()
                    {
                        let mut changed = profile.clone();
                        changed.display = if include {
                            current_picture
                                .as_ref()
                                .map(|(path, fit)| picture(path, *fit))
                        } else {
                            None
                        };
                        if let Some(e) = self.save(changed) {
                            event = Some(e);
                        }
                    }
                },
            );
            kit::divider(ui);

            // Apply on the right, update from the keyboard on the left.
            let (applied, update) = self.apply_section(ui, &profile, inputs, !in_sync);
            if let Some(e) = applied {
                event = Some(e);
            }
            if update {
                let mut updated = current_state(&profile.name, inputs);
                if profile.display.is_none() {
                    updated.display = None;
                }
                if let Some(e) = self.save(updated) {
                    event = Some(e);
                } else {
                    event = Some(Event::Info(tr!(
                        "Profilo «{}» aggiornato",
                        "Profile “{}” updated",
                        profile.name
                    )));
                }
            }
        });
        event
    }

    /// Apply and «Aggiorna» (save what the keyboard has now into the
    /// profile). Returns the apply event and whether «Aggiorna» was clicked.
    fn apply_section(
        &mut self,
        ui: &mut egui::Ui,
        profile: &Profile,
        inputs: &Inputs,
        can_update: bool,
    ) -> (Option<Event>, bool) {
        let mut event = None;
        let target = lighting::target(inputs.snapshot, &to_operation(&profile.lighting));
        let other_write = inputs.keys.busy();
        if let Some(job) = &self.job {
            let i = job.current.load(Ordering::Relaxed).min(job.steps.len() - 1);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr!(
                    "Applicazione {}/{}: {}…",
                    "Applying {}/{}: {}…",
                    i + 1,
                    job.steps.len(),
                    job.steps[i].label()
                ));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
            return (None, false);
        }
        let replaces = profile.keys.is_some() && inputs.keys.anything_pending();
        let ready = inputs.writes_enabled && target.is_ok() && !other_write;
        let (update, apply) = kit::action_bar_with(
            ui,
            replaces.then_some(tr(
                "Sostituisce le modifiche non applicate.",
                "Replaces the changes not applied.",
            )),
            Some((tr("Aggiorna", "Update"), can_update && !self.busy())),
            (tr("Applica", "Apply"), ready),
        );
        let update = update.is_some_and(|u| {
            u.on_hover_text(tr(
                "Salva nel profilo la configurazione attuale della periferica",
                "Saves the device's current configuration in the profile",
            ))
            .clicked()
        });
        if apply.clicked()
            && let Ok(device) = &target
        {
            event = Some(self.start(
                profile,
                (*device).clone(),
                inputs.keys.applied(),
                ui.ctx().clone(),
            ));
        }
        if !inputs.writes_enabled {
            kit::note(
                ui,
                tr(
                    "Scritture disattivate: abilitale in Impostazioni.",
                    "Writes are off: turn them on in Settings.",
                ),
            );
        } else if let Err(reason) = &target {
            ui.colored_label(ui.visuals().warn_fg_color, reason);
        } else if other_write {
            kit::note(
                ui,
                tr(
                    "Un'altra scrittura è in corso.",
                    "Another write is in progress.",
                ),
            );
        }
        (event, update)
    }

    /// Sends every part of the profile in a fixed order; stops at the first failure.
    fn start(
        &mut self,
        profile: &Profile,
        device: hub_device::DetectedDevice,
        applied: &hub_config::AppliedKeys,
        ctx: egui::Context,
    ) -> Event {
        let mut writes: Vec<(Step, Operation)> = Vec::new();
        if let Some(keys) = &profile.keys {
            writes.push((Step::Macros, Operation::SetMacros(keys.macros.clone())));
            writes.push((
                Step::Base,
                Operation::SetKeymap {
                    layer: Layer::Base,
                    map: keys.base.clone(),
                },
            ));
            writes.push((
                Step::Fn,
                Operation::SetKeymap {
                    layer: Layer::Fn,
                    map: keys.fn_layer.clone(),
                },
            ));
        }
        if crate::keymaps::is_receiver(&device) {
            writes = writes
                .into_iter()
                .filter_map(|(step, op)| {
                    crate::keymaps::for_receiver(op, applied).map(|op| (step, op))
                })
                .collect();
        }
        writes.push((Step::Lighting, to_operation(&profile.lighting)));
        // The display needs the cable: through the receiver the rest of the
        // profile is applied and the picture is left as it is.
        let display = profile
            .display
            .as_ref()
            .filter(|_| !crate::keymaps::is_receiver(&device))
            .map(|d| (self.media_dir().join(&d.file), to_fit(d.fit)));
        let mut steps: Vec<Step> = writes.iter().map(|(s, _)| *s).collect();
        if display.is_some() {
            steps.push(Step::Display);
        }

        let current = Arc::new(AtomicUsize::new(0));
        let progress = current.clone();
        let (tx, rx) = channel();
        let name = profile.name.clone();
        let lighting = profile.lighting.clone();
        std::thread::spawn(move || {
            let timing = Timing::default();
            let send = |op: &Operation| match write::send(&device, op, &[], &timing) {
                Ok(report) => report.result.map_err(|e| e.to_string()),
                Err(refusal) => Err(refusal.to_string()),
            };
            let mut out = Applied {
                name,
                key_writes: Vec::new(),
                lighting: None,
                display: None,
                error: None,
            };
            for (i, (step, op)) in writes.into_iter().enumerate() {
                progress.store(i, Ordering::Relaxed);
                ctx.request_repaint();
                if let Err(e) = send(&op) {
                    out.error = Some(format!("{}: {e}", step.label()));
                    break;
                }
                match step {
                    Step::Lighting => out.lighting = Some(lighting.clone()),
                    _ => out.key_writes.push(op),
                }
            }
            if out.error.is_none()
                && let Some((path, fit)) = display
            {
                progress.store(steps_len_before_display(&out), Ordering::Relaxed);
                ctx.request_repaint();
                match hub_imaging::load(&path, fit) {
                    Ok(prepared) => {
                        let image = prepared.image;
                        match send(&Operation::UploadTft(image.clone())) {
                            Ok(()) => out.display = Some((path, fit, image)),
                            Err(e) => out.error = Some(format!("display: {e}")),
                        }
                    }
                    Err(e) => out.error = Some(format!("display, {}: {e}", path.display())),
                }
            }
            let _ = tx.send(out);
            ctx.request_repaint();
        });
        self.job = Some(Job {
            steps,
            current,
            done: rx,
        });
        Event::Info(tr!(
            "Applicazione del profilo «{}»…",
            "Applying profile “{}”…",
            profile.name
        ))
    }

    fn save(&mut self, profile: Profile) -> Option<Event> {
        match self.store.save(&profile) {
            Ok(_) => {
                self.loaded = Some(profile);
                None
            }
            Err(e) => Some(Event::Error(tr!(
                "Impossibile salvare il profilo: {e}",
                "Cannot save the profile: {e}"
            ))),
        }
    }

    fn rename(&mut self, old: &str, active: Option<&str>) -> Event {
        let new = self.name_edit.trim().to_owned();
        match self.store.rename(old, &new) {
            Ok(()) => {
                self.refresh();
                self.select(Some(new.clone()));
                if active == Some(old) {
                    Event::ActiveRenamed(Some(new))
                } else {
                    Event::Info(tr!(
                        "Profilo rinominato in «{new}»",
                        "Profile renamed to “{new}”"
                    ))
                }
            }
            Err(e) => {
                self.name_edit = old.to_owned();
                Event::Error(tr!("Impossibile rinominare: {e}", "Cannot rename: {e}"))
            }
        }
    }

    fn delete(&mut self, name: &str, active: Option<&str>) -> Event {
        match self.store.delete(name) {
            Ok(()) => {
                self.refresh();
                self.select(None);
                if active == Some(name) {
                    Event::ActiveRenamed(None)
                } else {
                    Event::Info(tr!(
                        "Profilo «{name}» eliminato",
                        "Profile “{name}” deleted"
                    ))
                }
            }
            Err(e) => Event::Error(tr!(
                "Impossibile eliminare «{name}»: {e}",
                "Cannot delete “{name}”: {e}"
            )),
        }
    }
}

/// Index of the display step: the writes before it all succeeded.
fn steps_len_before_display(out: &Applied) -> usize {
    out.key_writes.len() + usize::from(out.lighting.is_some())
}

/// The keyboard's configuration as AJAZZ HUB last applied it.
fn current_state(name: &str, inputs: &Inputs) -> Profile {
    let display = inputs
        .display
        .current_picture()
        .map(|(path, fit)| picture(&path, fit));
    Profile::new(
        name,
        inputs.lighting.clone(),
        Some(inputs.keys.applied().clone()),
        display,
    )
}

/// The profile is what the keyboard holds now (as far as AJAZZ HUB knows).
fn matches_keyboard(profile: &Profile, inputs: &Inputs) -> bool {
    if !inputs.lighting_applied || profile.lighting != inputs.lighting {
        return false;
    }
    if let Some(keys) = &profile.keys
        && keys != inputs.keys.applied()
    {
        return false;
    }
    match &profile.display {
        None => true,
        Some(d) => inputs.display.current_picture().is_some_and(|(path, fit)| {
            path.file_name()
                .is_some_and(|n| n.to_string_lossy() == d.file)
                && to_fit(d.fit) == fit
        }),
    }
}

fn picture(path: &Path, fit: Fit) -> DisplayPicture {
    DisplayPicture {
        file: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        fit: match fit {
            Fit::Cover => DisplayFit::Cover,
            Fit::Contain => DisplayFit::Contain,
        },
        embedded: None,
    }
}

fn to_fit(fit: DisplayFit) -> Fit {
    match fit {
        DisplayFit::Cover => Fit::Cover,
        DisplayFit::Contain => Fit::Contain,
    }
}

fn fit_label(fit: DisplayFit) -> &'static str {
    match fit {
        DisplayFit::Cover => "riempi",
        DisplayFit::Contain => "intera",
    }
}

/// "Profilo 1", "Profilo 2", … the first one not taken.
fn next_name(exists: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| format!("Profilo {n}"))
        .find(|n| !exists(n))
        .unwrap_or_else(|| "Profilo".into())
}

fn lighting_summary(l: &Lighting) -> String {
    match l {
        Lighting::OnBoard { effect } => {
            tr!(
                "{} · luminosità {}",
                "{} · brightness {}",
                effect.mode.name(),
                effect.brightness
            )
        }
        Lighting::PerKey { colors, brightness } => tr!(
            "Colori per tasto · {} tasti · luminosità {brightness}",
            "Per-key colours · {} keys · brightness {brightness}",
            colors.keys.len()
        ),
    }
}

fn layer_summary(keys: &AppliedKeys, layer: Layer) -> String {
    let map = keys.layer(layer);
    let mut names: Vec<String> = map
        .keys
        .keys()
        .map(|id| hub_protocol::layout::key(id).map_or_else(|| id.clone(), |k| k.label.to_owned()))
        .collect();
    match names.len() {
        0 => "predefinito".into(),
        1 => tr!("1 modificato: {}", "1 changed: {}", names[0]),
        2..=4 => {
            names.sort();
            tr!(
                "{} modificati: {}",
                "{} changed: {}",
                names.len(),
                names.join(", ")
            )
        }
        n => tr!("{n} tasti modificati", "{n} keys changed"),
    }
}

fn macros_summary(keys: &AppliedKeys) -> String {
    let names: Vec<&str> = keys.macros.macros.iter().map(|m| m.name.as_str()).collect();
    match names.len() {
        0 => "nessuna".into(),
        1..=3 => names.join(", "),
        n => tr!("{n} macro", "{n} macros"),
    }
}

/// One line under the name in the library.
fn short_summary(p: &Profile) -> String {
    let lighting = match &p.lighting {
        Lighting::OnBoard { effect } => effect.mode.name().to_owned(),
        Lighting::PerKey { .. } => tr("Colori per tasto", "Per-key colours").into(),
    };
    match &p.keys {
        Some(k) => {
            let changed = k.base.keys.len() + k.fn_layer.keys.len();
            let keys = if changed == 1 {
                tr("1 tasto", "1 key").to_owned()
            } else {
                tr!("{changed} tasti", "{changed} keys")
            };
            tr!(
                "{lighting} · {keys} · {} macro",
                "{lighting} · {keys} · {} macros",
                k.macros.macros.len()
            )
        }
        None => tr!("{lighting} · solo luci", "{lighting} · lighting only"),
    }
}

fn downloads_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("USERPROFILE")?).join("Downloads");
    dir.is_dir().then_some(dir)
}

/// `dir/<name>.json`, or `dir/<name> (2).json`, … if taken.
fn free_file(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(format!("{name}.json"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{name} ({n}).json")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

fn show_in_explorer(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let result = std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn();
        if let Err(e) = result {
            tracing::warn!(error = %e, "cannot show the exported profile");
        }
    }
    #[cfg(not(windows))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_protocol::ops::KeyAction;

    #[test]
    fn new_names_fill_the_first_gap() {
        let taken = ["Profilo 1", "Profilo 3"];
        assert_eq!(next_name(|n| taken.contains(&n)), "Profilo 2");
        assert_eq!(next_name(|_| false), "Profilo 1");
    }

    #[test]
    fn summaries() {
        let mut keys = AppliedKeys::default();
        assert_eq!(layer_summary(&keys, Layer::Base), "predefinito");
        keys.base.keys.insert(
            "Home".into(),
            KeyAction::Key {
                modifiers: 0,
                usage: 0x46,
            },
        );
        assert_eq!(layer_summary(&keys, Layer::Base), "1 modificato: Home");
        assert_eq!(macros_summary(&keys), "nessuna");
        let p = Profile::new("x", Lighting::default(), Some(keys), None);
        assert!(
            short_summary(&p).ends_with("1 tasto · 0 macro"),
            "{}",
            short_summary(&p)
        );
    }

    #[test]
    fn export_names_do_not_overwrite() {
        let dir = tempfile_dir();
        let a = free_file(&dir, "Gioco");
        std::fs::write(&a, "{}").unwrap();
        assert_eq!(
            free_file(&dir, "Gioco").file_name().unwrap(),
            "Gioco (2).json"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tempfile_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ajazz-hub-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
