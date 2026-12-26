//! The profiles of the mixer and of the microphone: a click uses one. What
//! is changed meanwhile stays in the one in use, with nothing to save.

use super::keeper::Action;
use super::pages::halves;
use super::profiles::{DEVICE, Kind};
use super::{Goxlr, factory};
use crate::share::{self, Picked, Share};
use crate::theme::palette;
use crate::ui_kit::{self as kit, Icon};
use eframe::egui::{self, Key, vec2};
use hub_i18n::tr;

#[derive(Default)]
pub struct ProfilesPage {
    /// The name being written.
    edit: Option<Edit>,
    /// The profile to delete, once confirmed.
    delete: Option<(Kind, String)>,
    /// The profile to take back to the original, once confirmed.
    restore: Option<(Kind, String)>,
    mixer: Share,
    mic: Share,
}

struct Edit {
    kind: Kind,
    /// The profile being renamed; none for a new one.
    old: Option<String>,
    text: String,
    /// The field has been given the keyboard.
    focused: bool,
}

impl ProfilesPage {
    pub fn ui(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        for file in share::dropped(ui) {
            let mic = file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("goxlrMicProfile"))
                || share::read(&file, DEVICE).is_ok_and(|(_, c)| c.get("mic").is_some());
            let kind = if mic { Kind::Mic } else { Kind::Mixer };
            g.profile(kind, Action::Import(file));
        }
        halves(ui, g, |ui, g, left| {
            let kind = if left { Kind::Mixer } else { Kind::Mic };
            kit::panel(ui, |ui| self.list(ui, g, kind));
        });
        kit::note(
            ui,
            tr(
                "Clicca un profilo per usarlo. Le modifiche restano nel profilo in uso, senza salvare.",
                "Click a profile to use it. Changes stay in the profile in use, with nothing to save.",
            ),
        );
        self.confirm(ui, g);
    }

    fn list(&mut self, ui: &mut egui::Ui, g: &mut Goxlr, kind: Kind) {
        const BUTTONS: f32 = 126.0;
        let (title, detail) = match kind {
            Kind::Mixer => (
                "Mixer",
                tr(
                    "Volumi, instradamento, tasti e luci",
                    "Volumes, routing, buttons and lighting",
                ),
            ),
            Kind::Mic => (
                tr("Microfono", "Microphone"),
                tr(
                    "Guadagno, equalizzatore, rumore e compressore",
                    "Gain, equaliser, noise gate and compressor",
                ),
            ),
        };
        let names = g.profiles.clone();
        let (all, active) = names.of(kind);
        kit::section(ui, title, |ui| {
            let (original, own): (Vec<_>, Vec<_>) =
                all.iter().partition(|name| factory::has(kind, name));
            let first_own = own.first().copied();
            for name in original.iter().copied().chain(own.iter().copied()) {
                if original.first() == Some(&name) {
                    group(ui, tr("Predefiniti", "Default"));
                } else if first_own == Some(name) {
                    group(ui, tr("I tuoi", "Yours"));
                }
                if self.edits(kind, Some(name)) {
                    self.field(ui, g);
                    continue;
                }
                let used = active == Some(name.as_str());
                ui.horizontal(|ui| {
                    let width = ui.available_width() - BUTTONS;
                    let row = ui
                        .allocate_ui(vec2(width, 46.0), |ui| {
                            let tag = used.then(|| tr("In uso", "In use"));
                            kit::list_row(ui, name, detail, tag, used)
                        })
                        .inner;
                    row.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, used, name)
                    });
                    if row.clicked() && !used {
                        let name = name.clone();
                        g.profile(
                            kind,
                            Action::Use {
                                name,
                                phantom: false,
                            },
                        );
                    }
                    if factory::has(kind, name) {
                        let restore = tr("Ripristina l'originale", "Restore the original");
                        if kit::icon_button(ui, Icon::Undo, restore, true, false).clicked() {
                            self.restore = Some((kind, name.clone()));
                        }
                    } else {
                        ui.add_space(42.0);
                    }
                    let rename = tr("Rinomina", "Rename");
                    if kit::icon_button(ui, Icon::Pencil, rename, true, false).clicked() {
                        self.start(kind, Some(name.clone()));
                    }
                    let delete = if used {
                        tr("Il profilo in uso non si elimina", "The one in use stays")
                    } else {
                        tr("Elimina", "Delete")
                    };
                    if kit::icon_button(ui, Icon::Trash, delete, !used, false).clicked() {
                        self.delete = Some((kind, name.clone()));
                    }
                });
            }
            ui.add_space(8.0);
            if self.edits(kind, None) {
                self.field(ui, g);
            } else if ui
                .button(tr("+ Nuovo profilo", "+ New profile"))
                .on_hover_text(tr(
                    "Una copia delle impostazioni di adesso",
                    "A copy of the settings as they are now",
                ))
                .clicked()
            {
                self.start(kind, None);
            }
            ui.add_space(8.0);
            let (files, extensions): (_, &[&str]) = match kind {
                Kind::Mixer => (&mut self.mixer, &["json", "goxlr"]),
                Kind::Mic => (&mut self.mic, &["json", "goxlrMicProfile"]),
            };
            match files.buttons(ui, true, active, extensions) {
                Some(Picked::Import(file)) => g.profile(kind, Action::Import(file)),
                Some(Picked::Export(file)) => {
                    if let Some(name) = active.map(str::to_owned) {
                        g.profile(kind, Action::Export { name, file });
                    }
                }
                None => {}
            }
        });
    }

    fn edits(&self, kind: Kind, old: Option<&String>) -> bool {
        self.edit
            .as_ref()
            .is_some_and(|e| e.kind == kind && e.old.as_ref() == old)
    }

    fn start(&mut self, kind: Kind, old: Option<String>) {
        self.edit = Some(Edit {
            kind,
            text: old.clone().unwrap_or_default(),
            old,
            focused: false,
        });
    }

    /// The name: Enter or the button keeps it, Esc leaves it.
    fn field(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        let Some(edit) = &mut self.edit else {
            return;
        };
        let mut done = false;
        let mut close = false;
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut edit.text)
                    .hint_text(tr("Nome del profilo", "Profile name"))
                    .desired_width(ui.available_width() - 190.0)
                    .char_limit(64),
            );
            if !edit.focused {
                edit.focused = true;
                field.request_focus();
            }
            let named = !edit.text.trim().is_empty();
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let keep = kit::primary_button(ui, tr("Salva", "Save"));
            done = named && (ui.add_enabled(named, keep).clicked() || enter);
            close = ui.button(tr("Annulla", "Cancel")).clicked()
                || ui.input(|i| i.key_pressed(Key::Escape));
        });
        if done && let Some(edit) = self.edit.take() {
            let new = edit.text.trim().to_owned();
            match edit.old {
                Some(old) if old == new => {}
                Some(old) => g.profile(edit.kind, Action::Rename { old, new }),
                None => g.profile(edit.kind, Action::Create(new)),
            }
        } else if close {
            self.edit = None;
        }
    }

    fn confirm(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        if let Some((kind, name)) = &self.restore {
            let answer = kit::confirm_dialog(
                ui,
                "goxlr-restore-profile",
                tr("Ripristinare il profilo?", "Restore the profile?"),
                &tr!(
                    "«{name}» torna com'era in origine e perde le tue modifiche.",
                    "“{name}” goes back to the original and loses your changes."
                ),
                tr("Ripristina", "Restore"),
            );
            if let Some(yes) = answer {
                if yes {
                    g.profile(*kind, Action::Restore(name.clone()));
                }
                self.restore = None;
            }
            return;
        }
        let Some((kind, name)) = &self.delete else {
            return;
        };
        let answer = kit::confirm_dialog(
            ui,
            "goxlr-delete-profile",
            tr("Eliminare il profilo?", "Delete the profile?"),
            &tr!(
                "«{name}» verrà eliminato da questa app.",
                "“{name}” will be deleted from this app."
            ),
            tr("Elimina", "Delete"),
        );
        if let Some(yes) = answer {
            if yes {
                g.profile(*kind, Action::Delete(name.clone()));
            }
            self.delete = None;
        }
    }
}

fn group(ui: &mut egui::Ui, name: &str) {
    ui.add_space(4.0);
    let ink = palette(ui).text_muted;
    ui.label(egui::RichText::new(name).size(12.0).color(ink));
}
