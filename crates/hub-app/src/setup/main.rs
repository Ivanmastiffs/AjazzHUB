//! AJAZZ HUB setup and uninstaller: one window in the app's style, with the
//! steps on the left, the terms to accept, a progress bar and nothing else.
//!
//! `ajazz-hub-setup.exe` installs (the app is appended to it, see
//! [`install`]); `uninstall.exe --uninstall` removes everything. The app
//! updates itself with `ajazz-hub-setup.exe --update <folder> <process>`:
//! no window, no questions.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// brand.rs and theme.rs are shared with the app, which uses more of them.
#![allow(dead_code)]

#[path = "../brand.rs"]
mod brand;
mod install;
#[path = "../streamdeck/takeover.rs"]
mod takeover;
#[path = "../theme.rs"]
mod theme;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText,
    Sense, Stroke, Vec2,
};
use hub_config::{ConfigStore, Language, Theme};
use hub_i18n::tr;
use install::{Image, Options, Progress, Shared};
use std::sync::{Arc, Mutex};
use theme::palette;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TERMS_IT: &str = include_str!("../../../../installer/TERMINI.txt");
const TERMS_EN: &str = include_str!("../../../../installer/TERMS.txt");
/// Name eframe stores window data under (nothing is stored any more).
const STORAGE_NAME: &str = "AJAZZ HUB Setup";

fn main() -> eframe::Result {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "--update") {
        let pid = args.get(3).and_then(|p| p.to_str()?.parse().ok());
        if let (Some(dir), Some(pid)) = (args.get(2), pid) {
            install::update(std::path::Path::new(dir), pid);
        }
        return Ok(());
    }
    let uninstall = std::env::args().any(|a| a == "--uninstall");
    if uninstall && install::relaunch_from_temp() {
        return Ok(());
    }
    // The uninstaller speaks the language the app was set to; the setup
    // starts in English and asks.
    let language = if uninstall {
        app_language()
    } else {
        Language::English
    };
    hub_i18n::set_english(language == Language::English);
    // The setup follows Windows' light or dark; the uninstaller, the theme
    // the app was set to.
    let app_theme = if uninstall {
        app_theme()
    } else {
        Theme::System
    };
    let image = Arc::new(Image::read().unwrap_or(Image {
        program: Vec::new(),
        payload: None,
    }));
    // Same proportions as on the design screen, from the first frame: the
    // window cannot be resized once open.
    let zoom = theme::primary_screen_zoom();
    let icon_size = 128;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(window_title(uninstall))
            .with_inner_size([780.0 * zoom, 520.0 * zoom])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(Arc::new(egui::IconData {
                rgba: brand::app_icon_rgba(icon_size),
                width: icon_size,
                height: icon_size,
            })),
        centered: true,
        // Nothing of the setup is kept: no saved window size, no files left.
        persist_window: false,
        ..Default::default()
    };
    let result = eframe::run_native(
        STORAGE_NAME,
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            cc.egui_ctx.set_zoom_factor(zoom);
            theme::set_oled(&cc.egui_ctx, app_theme == Theme::Oled);
            cc.egui_ctx.set_theme(match app_theme {
                Theme::System => egui::ThemePreference::System,
                Theme::Light => egui::ThemePreference::Light,
                Theme::Dark | Theme::Oled => egui::ThemePreference::Dark,
            });
            Ok(Box::new(Setup::new(uninstall, image, language)))
        }),
    );
    // Older setups saved their window under %APPDATA%\AJAZZ HUB Setup.
    if let Some(data) = eframe::storage_dir(STORAGE_NAME)
        && let Some(dir) = data.parent()
    {
        let _ = std::fs::remove_dir_all(dir);
    }
    if uninstall {
        install::delete_self_later();
    }
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Welcome,
    Terms,
    Progress,
    Done,
}

struct Setup {
    uninstall: bool,
    image: Arc<Image>,
    step: Step,
    language: Language,
    accepted: bool,
    desktop: bool,
    /// The program folder.
    dest: std::path::PathBuf,
    launch: bool,
    shared: Shared,
    running: bool,
    /// Progress as drawn: follows the job smoothly.
    shown: f32,
}

impl Setup {
    fn new(uninstall: bool, image: Arc<Image>, language: Language) -> Self {
        Self {
            uninstall,
            image,
            step: if uninstall {
                Step::Welcome
            } else {
                Step::Terms
            },
            language,
            accepted: false,
            desktop: true,
            dest: install::default_dir(),
            launch: true,
            shared: Arc::new(Mutex::new(Progress::default())),
            running: false,
            shown: 0.0,
        }
    }

    fn steps(&self) -> Vec<(Step, &'static str)> {
        if self.uninstall {
            vec![
                (Step::Welcome, tr("Disinstallazione", "Uninstall")),
                (Step::Progress, tr("Rimozione", "Removal")),
                (Step::Done, tr("Completato", "Completed")),
            ]
        } else {
            vec![
                (Step::Terms, tr("Termini e lingua", "Terms and language")),
                (Step::Welcome, tr("Opzioni", "Options")),
                (Step::Progress, tr("Installazione", "Installation")),
                (Step::Done, tr("Completato", "Completed")),
            ]
        }
    }

    fn start(&mut self) {
        self.shared = Arc::new(Mutex::new(Progress::default()));
        self.shown = 0.0;
        self.running = true;
        self.step = Step::Progress;
        let shared = self.shared.clone();
        if self.uninstall {
            std::thread::spawn(move || install::uninstall(shared));
        } else {
            let image = self.image.clone();
            let options = Options {
                desktop_shortcut: self.desktop,
                dest: self.dest.clone(),
                language: self.language,
            };
            std::thread::spawn(move || install::install(image, options, shared));
        }
    }

    fn progress(&self) -> Progress {
        self.shared.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

impl eframe::App for Setup {
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // No closing half-way through.
        if self.step == Step::Progress
            && self.running
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.step == Step::Progress {
            let p = self.progress();
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            // Follows the job, at most a whole bar in ~1.1 s: smooth even
            // when the job is quick.
            self.shown = (self.shown + dt * 0.9).min(p.fraction);
            if p.error.is_some() {
                self.running = false;
            } else if p.done && self.shown >= 0.999 {
                self.running = false;
                self.step = Step::Done;
            }
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let p = palette(ui);
        egui::Panel::left("steps")
            .resizable(false)
            .exact_size(232.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.chrome).inner_margin(Margin {
                left: 28,
                right: 20,
                top: 30,
                bottom: 24,
            }))
            .show(ui, |ui| self.sidebar(ui));
        egui::Panel::bottom("actions")
            .resizable(false)
            .exact_size(76.0)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.canvas)
                    .inner_margin(Margin::symmetric(36, 22)),
            )
            .show(ui, |ui| {
                let line = ui.max_rect().expand2(egui::vec2(36.0, 22.0));
                ui.painter()
                    .hline(line.x_range(), line.top(), Stroke::new(1.0, p.border));
                self.actions(ui);
            });
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.canvas).inner_margin(Margin {
                left: 40,
                right: 40,
                top: 36,
                bottom: 16,
            }))
            .show(ui, |ui| self.page(ui));
    }
}

// ------------------------------------------------------------------ parts

impl Setup {
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let p = palette(ui);
        let rect = ui.max_rect();
        let logo = brand::logo_texture(ui.ctx(), ui.visuals().dark_mode);
        brand::paint_fitted(
            ui.painter(),
            &logo,
            rect.left(),
            rect.top() + 12.0,
            22.0,
            Color32::WHITE,
        );
        // The panel's right edge.
        let full = ui.clip_rect();
        ui.painter().vline(
            full.right() - 0.5,
            full.y_range(),
            Stroke::new(1.0, p.border),
        );

        let steps = self.steps();
        let current = steps.iter().position(|(s, _)| *s == self.step).unwrap_or(0);
        let failed = self.progress().error.is_some();
        let top = rect.top() + 70.0;
        let gap = 48.0;
        for (i, (_, label)) in steps.iter().enumerate() {
            let y = top + i as f32 * gap;
            let centre = egui::pos2(rect.left() + 12.0, y);
            if i + 1 < steps.len() {
                let color = if i < current { p.accent } else { p.border };
                ui.painter().line_segment(
                    [
                        egui::pos2(centre.x, y + 16.0),
                        egui::pos2(centre.x, y + gap - 16.0),
                    ],
                    Stroke::new(1.5, color),
                );
            }
            let done = i < current || (self.step == Step::Done && i == current);
            if done {
                ui.painter().circle_filled(centre, 12.0, p.accent);
                check(ui.painter(), centre, 5.5, p.on_accent);
            } else if i == current {
                let color = if failed { p.error } else { p.accent };
                ui.painter()
                    .circle(centre, 11.5, p.accent_soft, Stroke::new(1.5, color));
                ui.painter().text(
                    centre,
                    Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    theme::semibold(12.5),
                    p.text,
                );
            } else {
                ui.painter()
                    .circle_stroke(centre, 11.5, Stroke::new(1.5, p.border));
                ui.painter().text(
                    centre,
                    Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    FontId::proportional(12.5),
                    p.text_muted,
                );
            }
            let (font, color) = if i == current {
                (theme::semibold(14.0), p.text)
            } else if i < current {
                (FontId::proportional(14.0), p.text_secondary)
            } else {
                (FontId::proportional(14.0), p.text_muted)
            };
            ui.painter().text(
                egui::pos2(centre.x + 24.0, y),
                Align2::LEFT_CENTER,
                label,
                font,
                color,
            );
        }
        ui.painter().text(
            egui::pos2(rect.left(), rect.bottom()),
            Align2::LEFT_BOTTOM,
            hub_i18n::tr!("Versione {VERSION}", "Version {VERSION}"),
            FontId::proportional(12.0),
            p.text_muted,
        );
    }

    fn page(&mut self, ui: &mut egui::Ui) {
        let progress = self.progress();
        match (self.step, self.uninstall) {
            (Step::Welcome, false) => {
                title(
                    ui,
                    tr("Opzioni di installazione", "Installation options"),
                    &hub_i18n::tr!(
                        "Installerà AJAZZ HUB {VERSION} sul computer.",
                        "AJAZZ HUB {VERSION} will be installed on this computer."
                    ),
                );
                let size = self.image.installed_size() as f32 / (1024.0 * 1024.0);
                let mut browse = false;
                card(ui, |ui| {
                    let p = palette(ui);
                    ui.label(
                        RichText::new(tr("Cartella di installazione", "Installation folder"))
                            .color(p.text_secondary),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let button_w = button_width(ui, tr("Sfoglia", "Browse"));
                        let field_w = ui.available_width() - button_w - 8.0;
                        let (field, _) =
                            ui.allocate_exact_size(egui::vec2(field_w, 34.0), Sense::hover());
                        ui.painter().rect(
                            field,
                            CornerRadius::same(8),
                            p.raised,
                            Stroke::new(1.0, p.border),
                            egui::StrokeKind::Inside,
                        );
                        let clip = field.shrink2(egui::vec2(12.0, 0.0));
                        let text = fit_tail(ui, &self.dest.display().to_string(), clip.width());
                        ui.painter().with_clip_rect(clip).text(
                            egui::pos2(clip.left(), field.center().y),
                            Align2::LEFT_CENTER,
                            text,
                            FontId::proportional(14.0),
                            p.text,
                        );
                        browse = secondary(ui, tr("Sfoglia", "Browse")).clicked();
                    });
                    ui.add_space(14.0);
                    row(
                        ui,
                        tr("Spazio richiesto", "Space required"),
                        &format!("{size:.1} MB"),
                    );
                });
                if browse {
                    let start = self
                        .dest
                        .parent()
                        .filter(|p| p.exists())
                        .map(std::path::Path::to_path_buf)
                        .unwrap_or_else(|| self.dest.clone());
                    if let Some(picked) = rfd::FileDialog::new()
                        .set_title(tr(
                            "Scegli dove installare AJAZZ HUB",
                            "Choose where to install AJAZZ HUB",
                        ))
                        .set_directory(start)
                        .pick_folder()
                    {
                        self.dest = install::app_folder_in(&picked);
                    }
                }
                ui.add_space(18.0);
                checkbox(
                    ui,
                    &mut self.desktop,
                    tr(
                        "Crea un collegamento sul desktop",
                        "Create a desktop shortcut",
                    ),
                );
            }
            (Step::Terms, _) => {
                title(
                    ui,
                    tr("Benvenuto in AJAZZ HUB", "Welcome to AJAZZ HUB"),
                    tr(
                        "Accetta i termini e scegli la lingua per continuare.",
                        "Accept the terms and choose the language to continue.",
                    ),
                );
                // Room left below for the check box and the language.
                let height = (ui.available_height() - 92.0).max(80.0);
                card(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(height - 32.0)
                        .auto_shrink([false, false])
                        .show(ui, terms);
                });
                ui.add_space(14.0);
                checkbox(
                    ui,
                    &mut self.accepted,
                    tr(
                        "Ho letto e accetto i termini e le condizioni",
                        "I have read and accept the terms and conditions",
                    ),
                );
                ui.add_space(12.0);
                self.language_row(ui);
            }
            (Step::Welcome, true) => {
                title(
                    ui,
                    tr("Disinstalla AJAZZ HUB", "Uninstall AJAZZ HUB"),
                    tr(
                        "AJAZZ HUB verrà rimosso completamente dal computer.",
                        "AJAZZ HUB will be removed completely from this computer.",
                    ),
                );
                card(ui, |ui| {
                    row(
                        ui,
                        tr("Programma e collegamenti", "Program and shortcuts"),
                        tr("Rimossi", "Removed"),
                    );
                    ui.add_space(8.0);
                    row(
                        ui,
                        tr(
                            "Impostazioni, profili e macro",
                            "Settings, profiles and macros",
                        ),
                        tr("Rimossi", "Removed"),
                    );
                    ui.add_space(8.0);
                    row(
                        ui,
                        tr("Immagini del display", "Display pictures"),
                        tr("Rimosse", "Removed"),
                    );
                });
            }
            (Step::Progress, uninstall) => {
                if let Some(error) = &progress.error {
                    title(
                        ui,
                        if uninstall {
                            tr("Disinstallazione non riuscita", "Uninstall failed")
                        } else {
                            tr("Installazione non riuscita", "Installation failed")
                        },
                        error,
                    );
                } else {
                    title(
                        ui,
                        if uninstall {
                            tr("Disinstallazione in corso", "Uninstalling")
                        } else {
                            tr("Installazione in corso", "Installing")
                        },
                        tr("Attendi qualche secondo.", "Please wait a few seconds."),
                    );
                }
                ui.add_space(8.0);
                progress_bar(ui, self.shown, progress.error.is_some());
                ui.add_space(10.0);
                let p = palette(ui);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if progress.error.is_some() {
                            tr("Interrotta", "Stopped")
                        } else {
                            progress.step
                        })
                        .color(p.text_secondary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.0}%", self.shown * 100.0))
                                .color(p.text_secondary),
                        );
                    });
                });
            }
            (Step::Done, uninstall) => {
                let p = palette(ui);
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                ui.painter()
                    .circle_filled(rect.center(), 28.0, p.accent_soft);
                ui.painter()
                    .circle_stroke(rect.center(), 27.0, Stroke::new(1.5, p.accent));
                check(ui.painter(), rect.center(), 11.0, p.accent);
                ui.add_space(20.0);
                if uninstall {
                    title(
                        ui,
                        tr("Disinstallazione completata", "Uninstall completed"),
                        tr(
                            "AJAZZ HUB è stato rimosso dal computer.",
                            "AJAZZ HUB has been removed from this computer.",
                        ),
                    );
                } else {
                    title(
                        ui,
                        tr("Installazione completata", "Installation completed"),
                        tr("AJAZZ HUB è pronto all'uso.", "AJAZZ HUB is ready to use."),
                    );
                    checkbox(
                        ui,
                        &mut self.launch,
                        tr("Avvia AJAZZ HUB", "Start AJAZZ HUB"),
                    );
                }
            }
        }
    }

    /// The language of the setup and of the app: a label and a drop-down.
    fn language_row(&mut self, ui: &mut egui::Ui) {
        let p = palette(ui);
        let before = self.language;
        ui.horizontal(|ui| {
            ui.set_min_height(34.0);
            ui.label(RichText::new(tr("Lingua", "Language")).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = |l: Language| match l {
                    Language::Italian => "Italiano",
                    Language::English => "English",
                };
                egui::ComboBox::from_id_salt("language")
                    .width(180.0)
                    .selected_text(label(self.language))
                    .show_ui(ui, |ui| {
                        for l in [Language::English, Language::Italian] {
                            ui.selectable_value(&mut self.language, l, label(l))
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                        }
                    })
                    .response
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
            });
        });
        if self.language != before {
            hub_i18n::set_english(self.language == Language::English);
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(window_title(false).to_owned()));
        }
    }

    /// The buttons, together on the right: the main one last.
    fn actions(&mut self, ui: &mut egui::Ui) {
        let failed = self.progress().error.is_some();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            match (self.step, self.uninstall) {
                (Step::Terms, _) => {
                    if primary(ui, tr("Avanti", "Next"), self.accepted).clicked() {
                        self.step = Step::Welcome;
                    }
                    if secondary(ui, tr("Annulla", "Cancel")).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                (Step::Welcome, false) => {
                    if primary(ui, tr("Installa", "Install"), true).clicked() {
                        self.start();
                    }
                    if secondary(ui, tr("Indietro", "Back")).clicked() {
                        self.step = Step::Terms;
                    }
                }
                (Step::Welcome, true) => {
                    if primary(ui, tr("Disinstalla", "Uninstall"), true).clicked() {
                        self.start();
                    }
                    if secondary(ui, tr("Annulla", "Cancel")).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                (Step::Progress, _) if failed => {
                    if primary(ui, tr("Riprova", "Retry"), true).clicked() {
                        self.start();
                    }
                    if secondary(ui, tr("Chiudi", "Close")).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                (Step::Progress, _) => {
                    let _ = primary(ui, tr("Avanti", "Next"), false);
                }
                (Step::Done, uninstall) => {
                    let label = if uninstall {
                        tr("Chiudi", "Close")
                    } else {
                        tr("Fine", "Finish")
                    };
                    if primary(ui, label, true).clicked() {
                        if !uninstall && self.launch {
                            install::launch_app(&self.dest);
                        }
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        });
    }
}

/// The window title in the current language.
fn window_title(uninstall: bool) -> &'static str {
    if uninstall {
        tr("Disinstallazione di AJAZZ HUB", "AJAZZ HUB uninstall")
    } else {
        tr("Installazione di AJAZZ HUB", "AJAZZ HUB setup")
    }
}

/// The language the installed app is set to (English when unknown).
fn app_language() -> Language {
    hub_core::AppPaths::standard()
        .and_then(|paths| ConfigStore::new(paths.config_file()).load().ok())
        .map(|config| config.language)
        .unwrap_or_default()
}

/// The theme the installed app is set to (Windows' own when unknown).
fn app_theme() -> Theme {
    hub_core::AppPaths::standard()
        .and_then(|paths| ConfigStore::new(paths.config_file()).load().ok())
        .map_or(Theme::System, |config| config.theme)
}

// ---------------------------------------------------------------- widgets

fn title(ui: &mut egui::Ui, text: &str, subtitle: &str) {
    let p = palette(ui);
    ui.label(
        RichText::new(text)
            .font(theme::semibold(26.0))
            .color(p.text),
    );
    ui.add_space(6.0);
    ui.label(RichText::new(subtitle).size(14.5).color(p.text_secondary));
    ui.add_space(26.0);
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let p = palette(ui);
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn row(ui: &mut egui::Ui, label: &str, value: &str) {
    let p = palette(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(p.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(value).color(p.text)).truncate());
        });
    });
}

/// The terms, with the numbered headings in semibold.
fn terms(ui: &mut egui::Ui) {
    let p = palette(ui);
    ui.spacing_mut().item_spacing.y = 4.0;
    let text = if hub_i18n::english() {
        TERMS_EN
    } else {
        TERMS_IT
    };
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.is_empty() {
            ui.add_space(6.0);
            continue;
        }
        let heading = i == 0 || line.chars().next().is_some_and(|c| c.is_ascii_digit());
        let text = if heading {
            RichText::new(line)
                .font(theme::semibold(14.0))
                .color(p.text)
        } else {
            RichText::new(line).size(13.5).color(p.text_secondary)
        };
        ui.add(egui::Label::new(text).wrap());
    }
}

fn checkbox(ui: &mut egui::Ui, on: &mut bool, text: &str) {
    let p = palette(ui);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(14.0), p.text);
    let size = egui::vec2(18.0 + 10.0 + galley.size().x, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        *on = !*on;
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id, *on, theme::anim(0.12));
    let boxed = Rect::from_center_size(
        egui::pos2(rect.left() + 9.0, rect.center().y),
        Vec2::splat(18.0),
    );
    let border = if response.hovered() {
        p.text_muted
    } else {
        p.border
    };
    ui.painter()
        .rect_filled(boxed, CornerRadius::same(5), p.raised);
    ui.painter().rect_stroke(
        boxed,
        CornerRadius::same(5),
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    if t > 0.0 {
        ui.painter()
            .rect_filled(boxed, CornerRadius::same(5), p.accent.gamma_multiply(t));
        check(
            ui.painter(),
            boxed.center(),
            4.5,
            p.on_accent.gamma_multiply(t),
        );
    }
    ui.painter().galley(
        egui::pos2(
            boxed.right() + 10.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        p.text,
    );
}

/// A check mark centred on `c`, `r` wide on each side.
fn check(painter: &egui::Painter, c: egui::Pos2, r: f32, color: Color32) {
    let stroke = Stroke::new((r * 0.38).max(1.6), color);
    painter.line(
        vec![
            egui::pos2(c.x - r, c.y),
            egui::pos2(c.x - r * 0.3, c.y + r * 0.7),
            egui::pos2(c.x + r, c.y - r * 0.65),
        ],
        stroke,
    );
}

fn progress_bar(ui: &mut egui::Ui, value: f32, failed: bool) {
    let p = palette(ui);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), p.raised);
    let w = (rect.width() * value.clamp(0.0, 1.0)).max(if value > 0.0 { 8.0 } else { 0.0 });
    if w > 0.0 {
        let fill = Rect::from_min_size(rect.min, egui::vec2(w, rect.height()));
        ui.painter().rect_filled(
            fill,
            CornerRadius::same(4),
            if failed { p.error } else { p.accent },
        );
    }
}

fn button_width(ui: &egui::Ui, text: &str) -> f32 {
    let w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::semibold(14.0), Color32::WHITE)
        .size()
        .x;
    (w + 40.0).max(112.0)
}

fn primary(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let p = palette(ui);
    let button = egui::Button::new(
        RichText::new(text)
            .font(theme::semibold(14.0))
            .color(p.on_accent),
    )
    .fill(p.accent)
    .stroke(Stroke::NONE);
    let w = button_width(ui, text);
    ui.add_enabled_ui(enabled, |ui| ui.add_sized([w, 34.0], button))
        .inner
}

fn secondary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let w = button_width(ui, text);
    ui.add_sized([w, 34.0], egui::Button::new(RichText::new(text).size(14.0)))
}

/// `text` when it fits in `width`, else its end after "…": of a path, the
/// folder names that matter.
fn fit_tail(ui: &egui::Ui, text: &str, width: f32) -> String {
    let fits = |t: &str| {
        ui.painter()
            .layout_no_wrap(t.to_owned(), FontId::proportional(14.0), Color32::WHITE)
            .size()
            .x
            <= width
    };
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    (1..chars.len())
        .map(|skip| format!("…{}", chars[skip..].iter().collect::<String>()))
        .find(|t| fits(t))
        .unwrap_or_default()
}
