//! "Profili" page of the mouse: its onboard profiles, laid out like the
//! keyboard's Profili page (list on the left, the profile on the right).
//! A click makes a profile active on the mouse at once; the names are the
//! app's (kept in `mouse.json`), the mouse knows profiles by number only.

use super::link::State;
use super::share::{self, Import};
use super::{Event, Mouse};
use crate::share::{self as files, Picked, Share};
use crate::theme::palette;
use crate::ui_kit as kit;
use eframe::egui::{self, RichText};
use i18n::tr;
use protocol::mouse::{self as proto, Button};

/// The name shown for onboard profile `index`.
pub(super) fn name(mouse: &Mouse, index: u8) -> String {
    mouse
        .library
        .profile_names
        .get(usize::from(index))
        .map(|n| n.trim())
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| tr!("Profilo {}", "Profile {}", index + 1))
}

pub(super) fn set_name(mouse: &mut Mouse, index: u8, name: &str) {
    let names = &mut mouse.library.profile_names;
    let i = usize::from(index);
    if names.len() <= i {
        names.resize(i + 1, String::new());
    }
    // The default name is not stored.
    let default = tr!("Profilo {}", "Profile {}", index + 1);
    names[i] = if name.trim() == default {
        String::new()
    } else {
        name.trim().chars().take(64).collect()
    };
    while names.last().is_some_and(String::is_empty) {
        names.pop();
    }
}

/// Buttons of `keys` that do something else than out of the box.
fn changed(keys: &[[u8; 4]; 16]) -> usize {
    Button::ALL
        .iter()
        .filter(|b| proto::action_of(keys, **b) != b.default_action())
        .count()
}

/// Import and export of the active profile.
#[derive(Default)]
pub(super) struct Transfer {
    share: Share,
    /// Read from a file, waiting for the user's yes.
    import: Option<Import>,
}

impl Transfer {
    fn ui(&mut self, ui: &mut egui::Ui, mouse: &Mouse, state: &State) -> Option<Event> {
        let active = name(mouse, state.options.profile());
        let picked = files::section(ui, &mut self.share, !mouse.busy(), Some(&active));
        match picked? {
            Picked::Import(file) => self.read(&file),
            Picked::Export(file) => {
                let (content, left) = share::export(state, &mouse.library);
                Some(match files::write(&file, share::DEVICE, &active, content) {
                    Ok(()) => Event::Info(
                        files::exported(&active, &file)
                            + &files::left_out(left, tr("Pulsanti", "Buttons")),
                    ),
                    Err(e) => Event::Error(files::export_failed(e)),
                })
            }
        }
    }

    fn read(&mut self, file: &std::path::Path) -> Option<Event> {
        let read = files::read(file, share::DEVICE);
        match read.and_then(|(name, content)| share::read(name, &content)) {
            Ok(import) => {
                self.import = Some(import);
                None
            }
            Err(e) => Some(Event::Error(files::import_failed(e))),
        }
    }

    /// The question before the profile on the mouse is replaced.
    fn confirm(&mut self, ui: &egui::Ui, mouse: &mut Mouse, active: u8) -> Option<Event> {
        let import = self.import.as_ref()?;
        let answer = kit::confirm_dialog(
            ui,
            "import-mouse-profile",
            tr("Importare il profilo?", "Import the profile?"),
            &tr!(
                "«{}» prende il posto di «{}»: pulsanti e DPI verranno sostituiti.",
                "“{}” takes the place of “{}”: buttons and DPI will be replaced.",
                import.name,
                name(mouse, active)
            ),
            tr("Importa", "Import"),
        )?;
        let import = self.import.take().filter(|_| answer)?;
        match mouse.import(&import) {
            Ok(()) => None,
            Err(e) => Some(Event::Error(files::import_failed(e))),
        }
    }
}

/// The page. `edit` holds the name being typed, with its profile.
pub(super) fn ui(
    ui: &mut egui::Ui,
    mouse: &mut Mouse,
    edit: &mut Option<(u8, String)>,
    transfer: &mut Transfer,
    snapshot: Option<&device::Snapshot>,
) -> Option<Event> {
    let title = tr("Profili", "Profiles");
    crate::configurator::layout::model_bar(ui, title, device::Model::Aj179Pro, snapshot);
    let Some(state) = mouse.state.clone() else {
        *edit = None;
        transfer.import = None;
        return None;
    };
    let mut event = None;
    if let Some(file) = files::dropped(ui).first()
        && !mouse.busy()
    {
        event = transfer.read(file);
    }
    let active = state.options.profile();
    let busy = mouse.busy();
    let list_width = 280.0_f32.min(ui.available_width() * 0.4);
    kit::page_scroll(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(list_width);
                kit::panel(ui, |ui| {
                    kit::section(ui, tr("Sulla periferica", "On the device"), |ui| {
                        let mut clicked = None;
                        for i in 0..proto::PROFILES {
                            let n = changed(&state.profiles[usize::from(i)]);
                            let detail = if n == 0 {
                                tr("Pulsanti predefiniti", "Default buttons").to_owned()
                            } else {
                                tr!("{n} pulsanti modificati", "{n} buttons changed")
                            };
                            let tag = (i == active).then_some("attivo");
                            if kit::list_row(ui, &name(mouse, i), &detail, tag, i == active)
                                .clicked()
                            {
                                clicked = Some(i);
                            }
                        }
                        if let Some(i) = clicked
                            && !busy
                        {
                            mouse.switch_profile(i);
                        }
                    });
                    if let Some(e) = transfer.ui(ui, mouse, &state) {
                        event = Some(e);
                    }
                });
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_max_width(640.0);
                detail(ui, mouse, &state, active, edit);
            });
        })
    });
    // The one active now: it may have changed while the file was chosen.
    if let Some(now) = mouse.state.as_ref().map(|s| s.options.profile())
        && transfer.import.is_some()
    {
        if let Some(e) = transfer.confirm(ui, mouse, now) {
            event = Some(e);
        }
        // Its name may be the imported one's.
        *edit = None;
    }
    event
}

fn detail(
    ui: &mut egui::Ui,
    mouse: &mut Mouse,
    state: &State,
    active: u8,
    edit: &mut Option<(u8, String)>,
) {
    let p = palette(ui);
    if edit.as_ref().is_none_or(|(i, _)| *i != active) {
        *edit = Some((active, name(mouse, active)));
    }
    kit::card(ui, |ui| {
        // Name: kept on Enter or when leaving the field.
        if let Some((_, text)) = edit.as_mut() {
            let response = ui.add(
                egui::TextEdit::singleline(text)
                    .font(crate::theme::semibold(16.0))
                    .desired_width(ui.available_width())
                    .char_limit(64),
            );
            if response.lost_focus() {
                let typed = text.clone();
                set_name(mouse, active, &typed);
                *text = name(mouse, active);
            }
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            kit::dot(ui, p.success);
            ui.label(
                RichText::new(tr("Attivo sulla periferica", "Active on the device"))
                    .small()
                    .color(p.text_secondary),
            );
        });
        kit::divider(ui);
        kit::section_title(ui, tr("Contenuto", "Contents"));
        let levels: Vec<String> = state
            .dpi
            .levels
            .iter()
            .filter(|l| l.enabled())
            .map(|l| l.x.to_string())
            .collect();
        kit::row(ui, "DPI", levels.join(" · "));
        if let Some(l) = state.dpi.levels.get(usize::from(state.dpi.current)) {
            kit::row(ui, tr("DPI attivo", "Active DPI"), l.x.to_string());
        }
        if let Some(r) = state.options.report_rate() {
            kit::row(
                ui,
                tr("Frequenza di polling", "Polling rate"),
                format!("{} Hz", r.hz()),
            );
        }
        let n = changed(state.keys());
        kit::row(
            ui,
            tr("Pulsanti modificati", "Changed buttons"),
            n.to_string(),
        );
    });
}
