//! "Profili" page of the mouse: its onboard profiles, laid out like the
//! keyboard's Profili page (list on the left, the profile on the right).
//! A click makes a profile active on the mouse at once; the names are the
//! app's (kept in `mouse.json`), the mouse knows profiles by number only.

use super::Mouse;
use crate::theme::palette;
use crate::ui_kit as kit;
use eframe::egui::{self, RichText};
use hub_i18n::tr;
use hub_protocol::mouse::{self as proto, Button};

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

fn set_name(mouse: &mut Mouse, index: u8, name: &str) {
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

/// The page. `edit` holds the name being typed, with its profile.
pub(super) fn ui(ui: &mut egui::Ui, mouse: &mut Mouse, edit: &mut Option<(u8, String)>) {
    kit::page_header(ui, tr("Profili", "Profiles"), None);
    let Some(state) = mouse.state.clone() else {
        *edit = None;
        return;
    };
    let active = state.options.profile();
    let busy = mouse.busy();
    let list_width = 280.0_f32.min(ui.available_width() * 0.4);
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
                        if kit::list_row(ui, &name(mouse, i), &detail, tag, i == active).clicked() {
                            clicked = Some(i);
                        }
                    }
                    if let Some(i) = clicked
                        && !busy
                    {
                        mouse.switch_profile(i);
                    }
                });
            });
        });
        ui.add_space(16.0);
        ui.vertical(|ui| {
            ui.set_max_width(640.0);
            detail(ui, mouse, &state, active, edit);
        });
    });
}

fn detail(
    ui: &mut egui::Ui,
    mouse: &mut Mouse,
    state: &super::link::State,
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
