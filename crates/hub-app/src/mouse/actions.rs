//! What a mouse button does: names, and the editor in the configurator panel.

use crate::keymaps::{key_capture, usage_name};
use crate::ui_kit as kit;
use eframe::egui;
use hub_i18n::tr;
use hub_protocol::mouse::{Action, Button, Function, MacroMode, MouseFn};
use hub_protocol::ops::MacroSet;

pub fn button_name(b: Button) -> &'static str {
    match b {
        Button::Left => tr("Pulsante sinistro", "Left button"),
        Button::Right => tr("Pulsante destro", "Right button"),
        Button::WheelUp => tr("Rotella su", "Wheel up"),
        Button::WheelDown => tr("Rotella giù", "Wheel down"),
        Button::Middle => tr("Clic rotella", "Wheel click"),
        Button::Forward => tr("Avanti", "Forward"),
        Button::Back => tr("Indietro", "Back"),
    }
}

fn mouse_name(m: MouseFn) -> &'static str {
    match m {
        MouseFn::Left => tr("Clic sinistro", "Left click"),
        MouseFn::Right => tr("Clic destro", "Right click"),
        MouseFn::Middle => tr("Clic rotella", "Wheel click"),
        MouseFn::WheelUp => tr("Rotella su", "Wheel up"),
        MouseFn::WheelDown => tr("Rotella giù", "Wheel down"),
        MouseFn::Forward => tr("Avanti", "Forward"),
        MouseFn::Back => tr("Indietro", "Back"),
    }
}

fn function_name(f: Function) -> &'static str {
    match f {
        Function::Fn => "Fn",
        Function::PreviousTrack => tr("Brano precedente", "Previous track"),
        Function::NextTrack => tr("Brano successivo", "Next track"),
        Function::Stop => tr("Stop", "Stop"),
        Function::Mute => tr("Muto", "Mute"),
        Function::VolumeUp => tr("Volume su", "Volume up"),
        Function::VolumeDown => tr("Volume giù", "Volume down"),
        Function::MediaPlayer => tr("Lettore multimediale", "Media player"),
        Function::Calculator => tr("Calcolatrice", "Calculator"),
        Function::Email => tr("Posta", "Email"),
        Function::MyComputer => tr("Computer", "My computer"),
        Function::Search => tr("Cerca", "Search"),
        Function::Home => tr("Pagina iniziale", "Home"),
        Function::BrightnessUp => tr("Luminosità su", "Brightness up"),
        Function::BrightnessDown => tr("Luminosità giù", "Brightness down"),
        Function::Refresh => tr("Aggiorna", "Refresh"),
        Function::ZoomIn => tr("Zoom avanti", "Zoom in"),
        Function::ZoomOut => tr("Zoom indietro", "Zoom out"),
        Function::DpiUp => "DPI +",
        Function::DpiDown => "DPI −",
        Function::DpiCycle => tr("DPI a ciclo", "DPI cycle"),
        Function::ProfileUp => tr("Profilo +", "Profile +"),
        Function::ProfileDown => tr("Profilo −", "Profile −"),
        Function::ProfileCycle => tr("Profilo a ciclo", "Profile cycle"),
    }
}

fn mode_name(m: MacroMode) -> &'static str {
    match m {
        MacroMode::Repeat => tr("Ripeti", "Repeat"),
        MacroMode::Toggle => tr("Avvia / ferma", "Start / stop"),
        MacroMode::Hold => tr("Finché premuto", "While held"),
    }
}

/// A key or mouse button code (`F0`…`F4` are the mouse buttons).
fn code_name(code: u8) -> String {
    match code {
        0xF0 => mouse_name(MouseFn::Left).into(),
        0xF1 => mouse_name(MouseFn::Right).into(),
        0xF2 => mouse_name(MouseFn::Middle).into(),
        0xF3 => mouse_name(MouseFn::Back).into(),
        0xF4 => mouse_name(MouseFn::Forward).into(),
        u => usage_name(u),
    }
}

fn combo_name(keys: [u8; 3]) -> String {
    keys.iter()
        .filter(|k| **k != 0)
        .map(|k| usage_name(*k))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// Macro name by its mouse slot.
fn macro_name(slot: u8, macros: &MacroSet, slots: &[u8]) -> String {
    slots
        .iter()
        .position(|s| *s == slot)
        .and_then(|i| macros.macros.get(i))
        .map_or_else(|| tr!("Macro {}", "Macro {}", slot + 1), |m| m.name.clone())
}

pub fn describe(action: Action, macros: &MacroSet, slots: &[u8], repeat: u16) -> String {
    match action {
        Action::Disabled => tr("Disattivato", "Disabled").into(),
        Action::Mouse(m) => mouse_name(m).into(),
        Action::Combo(k) => combo_name(k),
        Action::Function(f) => function_name(f).into(),
        Action::RapidFire {
            key,
            interval,
            count,
        } => tr!(
            "Fuoco rapido · {} · {interval} ms × {count}",
            "Rapid fire · {} · {interval} ms × {count}",
            code_name(key)
        ),
        Action::Macro { mode, slot } => {
            let name = macro_name(slot, macros, slots);
            match mode {
                MacroMode::Repeat => format!("{name} · {} ×{repeat}", mode_name(mode)),
                m => format!("{name} · {}", mode_name(m)),
            }
        }
        Action::Other(b) => tr!(
            "Personalizzata ({:02X} {:02X} {:02X} {:02X})",
            "Custom ({:02X} {:02X} {:02X} {:02X})",
            b[0],
            b[1],
            b[2],
            b[3]
        ),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Mouse,
    Combo,
    Function,
    Macro,
    RapidFire,
    Disabled,
    Other,
}

impl Category {
    const CHOICES: [Self; 6] = [
        Self::Mouse,
        Self::Combo,
        Self::Function,
        Self::Macro,
        Self::RapidFire,
        Self::Disabled,
    ];

    fn of(a: Action) -> Self {
        match a {
            Action::Mouse(_) => Self::Mouse,
            Action::Combo(_) => Self::Combo,
            Action::Function(_) => Self::Function,
            Action::Macro { .. } => Self::Macro,
            Action::RapidFire { .. } => Self::RapidFire,
            Action::Disabled => Self::Disabled,
            Action::Other(_) => Self::Other,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Mouse => tr("Pulsante del mouse", "Mouse button"),
            Self::Combo => tr("Combinazione di tasti", "Key combination"),
            Self::Function => tr("Funzione", "Function"),
            Self::Macro => tr("Macro", "Macro"),
            Self::RapidFire => tr("Fuoco rapido", "Rapid fire"),
            Self::Disabled => tr("Disattivato", "Disabled"),
            Self::Other => tr("Personalizzata", "Custom"),
        }
    }
}

/// What the panel is editing for one button, before Applica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draft {
    pub action: Action,
    /// Plays of a macro in the Repeat mode.
    pub repeat: u16,
}

/// The editor: kind of action, then its details.
pub fn editor(
    ui: &mut egui::Ui,
    button: Button,
    draft: &mut Draft,
    macros: &MacroSet,
    slots: &[u8],
) {
    let salt = format!("{button:?}");
    let current = Category::of(draft.action);
    let mut category = current;
    egui::ComboBox::from_id_salt(("mouse-category", &salt))
        .width(ui.available_width())
        .selected_text(category.label())
        .show_ui(ui, |ui| {
            for c in Category::CHOICES {
                if kit::combo_item(ui, category == c, c.label()).clicked() {
                    category = c;
                }
            }
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if category != current {
        draft.action = match category {
            Category::Mouse => button.default_action(),
            Category::Combo => Action::Combo([0x04, 0, 0]),
            Category::Function => Action::Function(Function::VolumeUp),
            Category::Macro => Action::Macro {
                mode: MacroMode::Repeat,
                slot: slots.first().copied().unwrap_or(0),
            },
            Category::RapidFire => Action::RapidFire {
                key: 0xF0,
                interval: 50,
                count: 50,
            },
            Category::Disabled | Category::Other => Action::Disabled,
        };
    }
    ui.add_space(8.0);

    match &mut draft.action {
        Action::Mouse(m) => {
            let options: Vec<(MouseFn, &str)> =
                MouseFn::ALL.iter().map(|f| (*f, mouse_name(*f))).collect();
            wide_dropdown(ui, ("mouse-fn", &salt), m, &options);
        }
        Action::Function(f) => {
            let options: Vec<(Function, &str)> = Function::ALL
                .iter()
                .map(|x| (*x, function_name(*x)))
                .collect();
            wide_dropdown(ui, ("mouse-function", &salt), f, &options);
        }
        Action::Combo(keys) => {
            let before = split_combo(*keys);
            let (mut modifiers, mut usage) = before;
            key_capture(
                ui,
                &format!("mouse-combo-{salt}"),
                &mut modifiers,
                &mut usage,
                category != current,
                true,
            );
            if (modifiers, usage) != before {
                *keys = join_combo(modifiers, usage);
            }
        }
        Action::Macro { mode, slot } => {
            if macros.macros.is_empty() {
                kit::note(ui, tr("Nessuna macro.", "No macros."));
            } else {
                let options: Vec<(u8, &str)> = slots
                    .iter()
                    .zip(&macros.macros)
                    .map(|(s, m)| (*s, m.name.as_str()))
                    .collect();
                if !options.iter().any(|(s, _)| s == slot) {
                    *slot = options[0].0;
                }
                wide_dropdown(ui, ("mouse-macro", &salt), slot, &options);
                ui.add_space(6.0);
                let mut modes = vec![
                    (MacroMode::Repeat, mode_name(MacroMode::Repeat)),
                    (MacroMode::Toggle, mode_name(MacroMode::Toggle)),
                ];
                // The wheel has no "held".
                if button.is_wheel() {
                    if *mode == MacroMode::Hold {
                        *mode = MacroMode::Repeat;
                    }
                } else {
                    modes.push((MacroMode::Hold, mode_name(MacroMode::Hold)));
                }
                kit::segmented(ui, mode, &modes);
                if *mode == MacroMode::Repeat {
                    ui.add_space(6.0);
                    kit::setting_row(ui, tr("Ripetizioni", "Repeats"), "", |ui| {
                        ui.add(egui::DragValue::new(&mut draft.repeat).range(1..=65535));
                    });
                }
            }
        }
        Action::RapidFire {
            key,
            interval,
            count,
        } => {
            let mut options: Vec<(u8, String)> = [0xF0, 0xF1, 0xF2, 0xF4, 0xF3]
                .into_iter()
                .map(|c| (c, code_name(c)))
                .collect();
            let keyboard = *key < 0xF0;
            const KEYBOARD: u8 = 0;
            options.push((KEYBOARD, tr("Tasto", "Key").into()));
            let mut choice = if keyboard { KEYBOARD } else { *key };
            let labels: Vec<(u8, &str)> = options.iter().map(|(c, n)| (*c, n.as_str())).collect();
            kit::setting_row(ui, tr("Tasto", "Key"), "", |ui| {
                kit::dropdown(ui, &format!("mouse-rapid-{salt}"), &mut choice, &labels);
            });
            if choice == KEYBOARD {
                if !keyboard {
                    *key = 0x04;
                }
                let mut modifiers = 0;
                key_capture(
                    ui,
                    &format!("mouse-rapid-key-{salt}"),
                    &mut modifiers,
                    key,
                    false,
                    true,
                );
            } else {
                *key = choice;
            }
            ui.add_space(6.0);
            kit::setting_row(ui, tr("Intervallo", "Interval"), "", |ui| {
                kit::slider(ui, egui::Slider::new(interval, 1..=255).suffix(" ms"));
            });
            kit::setting_row(ui, tr("Ripetizioni", "Repeats"), "", |ui| {
                kit::slider(ui, egui::Slider::new(count, 1..=255));
            });
        }
        Action::Disabled | Action::Other(_) => {}
    }
}

fn wide_dropdown<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut T,
    options: &[(T, &str)],
) {
    let current = options
        .iter()
        .find(|(o, _)| o == value)
        .map_or("", |(_, l)| *l);
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (o, label) in options {
                if kit::combo_item(ui, o == value, label).clicked() {
                    *value = *o;
                }
            }
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// Combination keys as modifier bits (bit n = usage `E0 + n`) and one key.
fn split_combo(keys: [u8; 3]) -> (u8, u8) {
    let ks: Vec<u8> = keys.into_iter().filter(|k| *k != 0).collect();
    let Some((&usage, earlier)) = ks.split_last() else {
        return (0, 0);
    };
    let modifiers = earlier
        .iter()
        .filter(|k| (0xE0..=0xE7).contains(*k))
        .fold(0u8, |m, k| m | 1 << (k - 0xE0));
    (modifiers, usage)
}

/// Modifiers first, then the key; at most 3 (the mouse's limit).
fn join_combo(modifiers: u8, usage: u8) -> [u8; 3] {
    let mut keys: Vec<u8> = (0..8)
        .filter(|n| modifiers & (1 << n) != 0)
        .map(|n| 0xE0 + n)
        .filter(|u| *u != usage)
        .take(2)
        .collect();
    if usage != 0 {
        keys.push(usage);
    }
    let mut out = [0u8; 3];
    for (o, k) in out.iter_mut().zip(keys) {
        *o = k;
    }
    out
}

/// False for an action that cannot be written: a macro that is not in
/// the library, or a held macro on the wheel.
pub fn valid(button: Button, action: Action, slots: &[u8]) -> bool {
    match action {
        Action::Macro { mode, slot } => {
            slots.contains(&slot) && !(button.is_wheel() && mode == MacroMode::Hold)
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_round_trip() {
        // Ctrl + C
        assert_eq!(join_combo(0x01, 0x06), [0xE0, 0x06, 0]);
        assert_eq!(split_combo([0xE0, 0x06, 0]), (0x01, 0x06));
        // A alone
        assert_eq!(split_combo([0x04, 0, 0]), (0, 0x04));
        // Shift alone is its own key.
        assert_eq!(split_combo([0xE1, 0, 0]), (0, 0xE1));
        // Three modifiers and a key keep two modifiers.
        assert_eq!(join_combo(0x07, 0x04), [0xE0, 0xE1, 0x04]);
    }
}
