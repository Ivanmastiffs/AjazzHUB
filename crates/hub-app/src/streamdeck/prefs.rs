//! The profiles, and the settings of the device and of the titles.

use super::engine::{Engine, Link, State};
use super::inspector::{has_elgato, title_options};
use super::model::{Place, Profile};
use super::page::{Desk, Files, Want};
use super::transfer;

use crate::ui_kit::{self as kit, Icon};
use eframe::egui::{self, Key, vec2};
use hub_i18n::tr;

#[derive(Default)]
pub struct Prefs {
    /// The profile being renamed, and the name being written.
    edit: Option<(u64, String)>,
    /// To delete, once confirmed.
    delete: Option<u64>,
}

pub fn columns(ui: &mut egui::Ui, mut draw: impl FnMut(&mut egui::Ui, bool)) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 10.0);
            if ui.available_width() < 700.0 {
                kit::panel(ui, |ui| draw(ui, true));
                ui.add_space(12.0);
                kit::panel(ui, |ui| draw(ui, false));
            } else {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.columns(2, |ui| {
                    kit::panel(&mut ui[0], |ui| draw(ui, true));
                    kit::panel(&mut ui[1], |ui| draw(ui, false));
                });
            }
        });
}

impl Desk {
    pub fn header(&self, ui: &mut egui::Ui, state: &State, title: &str) {
        let connected = state.link == Link::Ours;
        kit::page_header(ui, title, Some((&state.config.name, connected)));
    }

    pub fn profiles_page(&mut self, ui: &mut egui::Ui, state: &mut State, engine: &Engine) {
        self.header(ui, state, tr("Profili", "Profiles"));
        if let Some((words, _)) = &self.said {
            kit::card(ui, |ui| ui.label(words));
            ui.add_space(8.0);
        }
        columns(ui, |ui, left| {
            if left {
                kit::section(ui, tr("Profili", "Profiles"), |ui| {
                    self.profile_list(ui, state)
                });
            } else {
                self.profile_options(ui, state, engine);
            }
        });
        self.confirm(ui, state);
    }

    fn profile_list(&mut self, ui: &mut egui::Ui, state: &mut State) {
        const BUTTONS: f32 = 84.0;
        let profiles: Vec<(u64, String, usize, bool)> = (state.config.profiles.iter())
            .map(|p| {
                (
                    p.id,
                    p.name.clone(),
                    p.pages.len(),
                    p.id == state.config.first,
                )
            })
            .collect();
        for (id, name, pages, first) in &profiles {
            if self.prefs.edit.as_ref().is_some_and(|(e, _)| e == id) {
                self.name_field(ui, state);
                continue;
            }
            let used = state.place.profile == *id;
            let mut detail = if *pages == 1 {
                tr("1 pagina", "1 page").to_owned()
            } else {
                tr!("{pages} pagine", "{pages} pages")
            };
            if *first {
                detail.push_str(tr(" · predefinito", " · default"));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let width = ui.available_width() - BUTTONS;
                let row = ui
                    .allocate_ui(vec2(width, 46.0), |ui| {
                        let tag = used.then(|| tr("In uso", "In use"));
                        kit::list_row(ui, name, &detail, tag, used)
                    })
                    .inner;
                row.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, used, name)
                });
                if row.clicked() && !used {
                    state.go(Place {
                        profile: *id,
                        ..Place::default()
                    });
                    self.selected = None;
                }
                let rename = tr("Rinomina", "Rename");
                if kit::icon_button(ui, Icon::Pencil, rename, true, false).clicked() {
                    self.prefs.edit = Some((*id, name.clone()));
                }
                let delete = tr("Elimina", "Delete");
                let many = profiles.len() > 1;
                if kit::icon_button(ui, Icon::Trash, delete, many, false).clicked() {
                    self.prefs.delete = Some(*id);
                }
            });
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("+ Nuovo profilo", "+ New profile")).clicked() {
                let name = tr("Nuovo profilo", "New profile").to_owned();
                let new = Profile::new(name.clone());
                self.prefs.edit = Some((new.id, name));
                state.config.profiles.push(new);
            }
            if ui.button(tr("Importa…", "Import…")).clicked() {
                self.choose(Want::ImportProfile, Files::Ours, "");
            }
        });
    }

    fn name_field(&mut self, ui: &mut egui::Ui, state: &mut State) {
        let Some((id, text)) = &mut self.prefs.edit else {
            return;
        };
        let field = ui.add(
            egui::TextEdit::singleline(text)
                .margin(vec2(10.0, 8.0))
                .desired_width(f32::INFINITY),
        );
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if enter || (field.lost_focus() && !escape) {
            let name = text.trim();
            if !name.is_empty() {
                state.config.profile_mut(*id).name = name.to_owned();
            }
            self.prefs.edit = None;
        } else if escape {
            self.prefs.edit = None;
        } else {
            field.request_focus();
        }
    }

    /// Of the profile in use, and the way to those of Elgato's program.
    fn profile_options(&mut self, ui: &mut egui::Ui, state: &mut State, engine: &Engine) {
        let id = state.place.profile;
        let profile = state.config.profile(id).clone();
        kit::section(ui, &profile.name, |ui| {
            kit::setting_row(
                ui,
                tr("Mostralo all'avvio", "Show it at start"),
                tr(
                    "È il profilo predefinito dello Stream Deck",
                    "It is the default profile of the Stream Deck",
                ),
                |ui| {
                    let mut on = state.config.first == id;
                    if ui
                        .add_enabled_ui(!on, |ui| kit::toggle(ui, &mut on))
                        .inner
                        .changed()
                    {
                        state.config.first = id;
                    }
                },
            );
            kit::setting_row(
                ui,
                tr("Attivalo con un programma", "Switch to it with a program"),
                tr(
                    "Appare da solo quando quel programma è in primo piano",
                    "It shows by itself while that program is in front",
                ),
                |ui| {
                    let app = profile.app.clone().unwrap_or_default();
                    let name = std::path::Path::new(&app).file_stem();
                    let name = name
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let none = tr("Togli", "Remove");
                    if profile.app.is_some()
                        && kit::icon_button(ui, Icon::Eraser, none, true, false).clicked()
                    {
                        state.config.profile_mut(id).app = None;
                    }
                    if let Some(new) = self.app_choice(ui, "profile-app", &name) {
                        if new.exe.is_empty() {
                            let words = tr(
                                "Windows non dice quale programma apre: scegline un altro.",
                                "Windows does not tell which program it opens: choose another.",
                            );
                            self.said = Some((words.to_owned(), false));
                        } else {
                            state.config.profile_mut(id).app = Some(new.exe);
                        }
                    }
                },
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Duplica", "Duplicate")).clicked() {
                    let name = format!("{} 2", profile.name);
                    state.config.profiles.push(transfer::copy_of(
                        &profile,
                        name,
                        state.config.kind,
                    ));
                }
                if ui.button(tr("Esporta…", "Export…")).clicked() {
                    self.choose(Want::ExportProfile(id), Files::SaveOurs, &profile.name);
                }
            });
        });
        if has_elgato() {
            ui.add_space(14.0);
            kit::section(
                ui,
                tr("Dal programma Elgato", "From Elgato's program"),
                |ui| {
                    kit::note(
                        ui,
                        tr(
                            "Copia qui profili, pagine, cartelle e icone che hai già. Gli originali non cambiano.",
                            "Copies here the profiles, pages, folders and icons you already have. The originals do not change.",
                        ),
                    );
                    ui.add_space(6.0);
                    let button = kit::primary_button(ui, tr("Copia i miei tasti", "Copy my keys"));
                    if ui.horizontal(|ui| ui.add(button)).inner.clicked() {
                        self.fetch_elgato(engine);
                    }
                },
            );
        }
    }

    fn confirm(&mut self, ui: &egui::Ui, state: &mut State) {
        let Some(id) = self.prefs.delete else { return };
        let name = state.config.profile(id).name.clone();
        let answer = kit::confirm_dialog(
            ui,
            "deck-delete",
            tr("Eliminare il profilo?", "Delete the profile?"),
            &tr!(
                "«{name}» e tutti i suoi tasti saranno eliminati.",
                "\"{name}\" and all its keys will be deleted."
            ),
            tr("Elimina", "Delete"),
        );
        if answer == Some(true) {
            state.config.profiles.retain(|p| p.id != id);
        }
        if answer.is_some() {
            self.prefs.delete = None;
        }
    }

    pub fn settings_page(&mut self, ui: &mut egui::Ui, state: &mut State, _: &Engine) {
        self.header(ui, state, tr("Impostazioni", "Settings"));
        columns(ui, |ui, left| {
            if left {
                kit::section(ui, tr("Dispositivo", "Device"), |ui| self.device(ui, state));
            } else {
                self.style(ui, state);
            }
        });
    }

    fn device(&mut self, ui: &mut egui::Ui, state: &mut State) {
        let config = &mut state.config;
        kit::setting_row(
            ui,
            tr("Comandato da questa app", "Driven by this app"),
            tr(
                "Spento, lo Stream Deck resta libero per altri programmi",
                "When off, the Stream Deck is free for other programs",
            ),
            |ui| {
                kit::toggle(ui, &mut config.enabled);
            },
        );
        kit::setting_row(ui, tr("Nome", "Name"), "", |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut config.name)
                    .char_limit(40)
                    .margin(vec2(8.0, 6.0))
                    .desired_width(180.0),
            );
        });
        if config.kind.screen.is_some() {
            kit::setting_row(ui, tr("Luminosità", "Brightness"), "", |ui| {
                ui.spacing_mut().slider_width = 150.0;
                kit::slider(
                    ui,
                    egui::Slider::new(&mut config.brightness, 5..=100).suffix("%"),
                );
            });
        }
        kit::setting_row(
            ui,
            tr("Orientamento", "Orientation"),
            tr("Se lo tieni girato", "If you keep it turned"),
            |ui| {
                let options = [(0, "0°"), (1, "90°"), (2, "180°"), (3, "270°")];
                kit::dropdown(ui, "deck-turns", &mut config.turns, &options);
            },
        );
        let minutes = [1, 2, 5, 10, 15, 30, 60, 120];
        let names: Vec<String> = minutes.iter().map(|m| format!("{m} min")).collect();
        let mut options = vec![(0, tr("Mai", "Never"))];
        options.extend(
            minutes
                .iter()
                .copied()
                .zip(names.iter().map(String::as_str)),
        );
        kit::setting_row(
            ui,
            tr("Sospendi dopo", "Sleep after"),
            tr("Se non tocchi nessun tasto", "When no key is touched"),
            |ui| {
                kit::dropdown(ui, "deck-sleep", &mut config.sleep_after, &options);
            },
        );
        kit::setting_row(
            ui,
            tr("Salvaschermo", "Screensaver"),
            tr(
                "Immagine o GIF su tutti i tasti mentre è sospeso",
                "Picture or GIF across the keys while it sleeps",
            ),
            |ui| {
                let none = tr("Togli", "Remove");
                if config.screensaver.is_some()
                    && kit::icon_button(ui, Icon::Eraser, none, true, false).clicked()
                {
                    config.screensaver = None;
                }
                let words = if config.screensaver.is_some() {
                    tr("Cambia…", "Change…")
                } else {
                    tr("Scegli…", "Choose…")
                };
                if ui.button(words).clicked() {
                    self.choose(Want::Screensaver, Files::Pictures, "");
                }
            },
        );
        if let Some(firmware) = &state.firmware {
            kit::divider(ui);
            kit::row(ui, "Firmware", firmware.as_str());
        }
    }

    fn style(&mut self, ui: &mut egui::Ui, state: &mut State) {
        kit::section(ui, tr("Titoli dei tasti", "Key titles"), |ui| {
            kit::note(
                ui,
                tr(
                    "Come sono scritti i titoli dei tasti nuovi.",
                    "How the titles of new keys are written.",
                ),
            );
            ui.add_space(6.0);
            title_options(ui, &mut state.config.look, "global");
            ui.add_space(8.0);
            let words = tr("Usa su tutti i tasti", "Apply to every key");
            if ui.horizontal(|ui| ui.button(words)).inner.clicked() {
                let look = state.config.look.clone();
                for profile in &mut state.config.profiles {
                    let pages = profile.pages.iter_mut().chain(profile.folders.values_mut());
                    for keys in pages.map(|p| &mut p.keys).chain([&mut profile.pinned]) {
                        let looks = keys.values_mut().flat_map(|k| &mut k.looks);
                        looks.for_each(|l| l.write_as(&look));
                    }
                }
            }
        });
        ui.add_space(14.0);
        kit::section(ui, tr("Azioni multiple", "Multi Actions"), |ui| {
            kit::setting_row(
                ui,
                tr("Mostra l'avanzamento", "Show progress"),
                tr(
                    "Una barra sul tasto mentre fa le sue azioni",
                    "A bar on the key while it does its actions",
                ),
                |ui| {
                    kit::toggle(ui, &mut state.config.show_progress);
                },
            );
        });
    }
}
