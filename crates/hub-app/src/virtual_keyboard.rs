//! A full-size virtual keyboard, always under the photo of
//! the key page, to pick a target key the device has no physical key for
//! (F13–F24, numpad, Stamp…). It only picks a HID keyboard usage and
//! modifiers: the same `KeyAction::Key` the capture box produces.

use crate::theme::palette;
use eframe::egui::{self, Pos2, Rect, Sense, Vec2};
use hub_protocol::ops::keymap::modifier;

/// One key: HID usage, name, position and size in key units.
struct VKey {
    usage: u8,
    name: &'static str,
    /// Shorter text drawn on the key, when the name is too long.
    cap: &'static str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

const fn key(usage: u8, name: &'static str, x: f32, y: f32, w: f32) -> VKey {
    VKey {
        usage,
        name,
        cap: name,
        x,
        y,
        w,
        h: 1.0,
    }
}

const fn short(usage: u8, name: &'static str, cap: &'static str, x: f32, y: f32, w: f32) -> VKey {
    VKey {
        usage,
        name,
        cap,
        x,
        y,
        w,
        h: 1.0,
    }
}

const fn tall(usage: u8, name: &'static str, cap: &'static str, x: f32, y: f32) -> VKey {
    VKey {
        usage,
        name,
        cap,
        x,
        y,
        w: 1.0,
        h: 2.0,
    }
}

/// English names and key caps of the keys whose Italian ones differ.
const EN: &[(&str, &str)] = &[
    ("Stamp", "Print Screen"),
    ("Bloc Scorr", "Scroll Lock"),
    ("BlSc", "ScrLk"),
    ("Pausa", "Pause"),
    ("Pag Su", "Page Up"),
    ("Pag↑", "PgUp"),
    ("Bloc Num", "Num Lock"),
    ("Canc", "Delete"),
    ("Fine", "End"),
    ("Pag Giù", "Page Down"),
    ("Pag↓", "PgDn"),
    ("Bloc Maiusc", "Caps Lock"),
    ("Invio", "Enter"),
    ("Num Invio", "Num Enter"),
    ("Shift sinistro", "Left Shift"),
    ("Shift destro", "Right Shift"),
    ("Freccia su", "Up arrow"),
    ("Freccia giù", "Down arrow"),
    ("Freccia sinistra", "Left arrow"),
    ("Freccia destra", "Right arrow"),
    ("Ctrl sinistro", "Left Ctrl"),
    ("Ctrl destro", "Right Ctrl"),
    ("Win sinistro", "Left Win"),
    ("Win destro", "Right Win"),
    ("Alt sinistro", "Left Alt"),
    ("Alt destro", "Right Alt"),
    ("Spazio", "Space"),
];

/// Width and height of the layout, in key units.
const WIDTH: f32 = 22.5;
const HEIGHT: f32 = 7.5;

// Rows (y): F13–F24, function row, numbers, Q, A, Z, bottom.
const R0: f32 = 0.0;
const R1: f32 = 1.25;
const R2: f32 = 2.5;
const R3: f32 = 3.5;
const R4: f32 = 4.5;
const R5: f32 = 5.5;
const R6: f32 = 6.5;
// Columns of the navigation block and the numpad.
const NAV: f32 = 15.25;
const PAD: f32 = 18.5;

#[rustfmt::skip]
const KEYS: &[VKey] = &[
    // F13–F24
    key(0x68, "F13", 2.0, R0, 1.0), key(0x69, "F14", 3.0, R0, 1.0),
    key(0x6A, "F15", 4.0, R0, 1.0), key(0x6B, "F16", 5.0, R0, 1.0),
    key(0x6C, "F17", 6.5, R0, 1.0), key(0x6D, "F18", 7.5, R0, 1.0),
    key(0x6E, "F19", 8.5, R0, 1.0), key(0x6F, "F20", 9.5, R0, 1.0),
    key(0x70, "F21", 11.0, R0, 1.0), key(0x71, "F22", 12.0, R0, 1.0),
    key(0x72, "F23", 13.0, R0, 1.0), key(0x73, "F24", 14.0, R0, 1.0),
    // Function row
    key(0x29, "Esc", 0.0, R1, 1.0),
    key(0x3A, "F1", 2.0, R1, 1.0), key(0x3B, "F2", 3.0, R1, 1.0),
    key(0x3C, "F3", 4.0, R1, 1.0), key(0x3D, "F4", 5.0, R1, 1.0),
    key(0x3E, "F5", 6.5, R1, 1.0), key(0x3F, "F6", 7.5, R1, 1.0),
    key(0x40, "F7", 8.5, R1, 1.0), key(0x41, "F8", 9.5, R1, 1.0),
    key(0x42, "F9", 11.0, R1, 1.0), key(0x43, "F10", 12.0, R1, 1.0),
    key(0x44, "F11", 13.0, R1, 1.0), key(0x45, "F12", 14.0, R1, 1.0),
    key(0x46, "Stamp", NAV, R1, 1.0),
    short(0x47, "Bloc Scorr", "BlSc", NAV + 1.0, R1, 1.0),
    key(0x48, "Pausa", NAV + 2.0, R1, 1.0),
    // Numbers
    key(0x35, "`", 0.0, R2, 1.0),
    key(0x1E, "1", 1.0, R2, 1.0), key(0x1F, "2", 2.0, R2, 1.0),
    key(0x20, "3", 3.0, R2, 1.0), key(0x21, "4", 4.0, R2, 1.0),
    key(0x22, "5", 5.0, R2, 1.0), key(0x23, "6", 6.0, R2, 1.0),
    key(0x24, "7", 7.0, R2, 1.0), key(0x25, "8", 8.0, R2, 1.0),
    key(0x26, "9", 9.0, R2, 1.0), key(0x27, "0", 10.0, R2, 1.0),
    key(0x2D, "-", 11.0, R2, 1.0), key(0x2E, "=", 12.0, R2, 1.0),
    key(0x2A, "Backspace", 13.0, R2, 2.0),
    key(0x49, "Ins", NAV, R2, 1.0),
    key(0x4A, "Home", NAV + 1.0, R2, 1.0),
    short(0x4B, "Pag Su", "Pag↑", NAV + 2.0, R2, 1.0),
    short(0x53, "Bloc Num", "Num", PAD, R2, 1.0),
    short(0x54, "Num /", "/", PAD + 1.0, R2, 1.0),
    short(0x55, "Num *", "*", PAD + 2.0, R2, 1.0),
    short(0x56, "Num -", "-", PAD + 3.0, R2, 1.0),
    // Q row
    key(0x2B, "Tab", 0.0, R3, 1.5),
    key(0x14, "Q", 1.5, R3, 1.0), key(0x1A, "W", 2.5, R3, 1.0),
    key(0x08, "E", 3.5, R3, 1.0), key(0x15, "R", 4.5, R3, 1.0),
    key(0x17, "T", 5.5, R3, 1.0), key(0x1C, "Y", 6.5, R3, 1.0),
    key(0x18, "U", 7.5, R3, 1.0), key(0x0C, "I", 8.5, R3, 1.0),
    key(0x12, "O", 9.5, R3, 1.0), key(0x13, "P", 10.5, R3, 1.0),
    key(0x2F, "[", 11.5, R3, 1.0), key(0x30, "]", 12.5, R3, 1.0),
    key(0x31, "\\", 13.5, R3, 1.5),
    key(0x4C, "Canc", NAV, R3, 1.0),
    key(0x4D, "Fine", NAV + 1.0, R3, 1.0),
    short(0x4E, "Pag Giù", "Pag↓", NAV + 2.0, R3, 1.0),
    short(0x5F, "Num 7", "7", PAD, R3, 1.0),
    short(0x60, "Num 8", "8", PAD + 1.0, R3, 1.0),
    short(0x61, "Num 9", "9", PAD + 2.0, R3, 1.0),
    tall(0x57, "Num +", "+", PAD + 3.0, R3),
    // A row
    short(0x39, "Bloc Maiusc", "Caps", 0.0, R4, 1.75),
    key(0x04, "A", 1.75, R4, 1.0), key(0x16, "S", 2.75, R4, 1.0),
    key(0x07, "D", 3.75, R4, 1.0), key(0x09, "F", 4.75, R4, 1.0),
    key(0x0A, "G", 5.75, R4, 1.0), key(0x0B, "H", 6.75, R4, 1.0),
    key(0x0D, "J", 7.75, R4, 1.0), key(0x0E, "K", 8.75, R4, 1.0),
    key(0x0F, "L", 9.75, R4, 1.0), key(0x33, ";", 10.75, R4, 1.0),
    key(0x34, "'", 11.75, R4, 1.0),
    key(0x28, "Invio", 12.75, R4, 2.25),
    short(0x5C, "Num 4", "4", PAD, R4, 1.0),
    short(0x5D, "Num 5", "5", PAD + 1.0, R4, 1.0),
    short(0x5E, "Num 6", "6", PAD + 2.0, R4, 1.0),
    // Z row
    short(0xE1, "Shift sinistro", "Shift", 0.0, R5, 2.25),
    key(0x1D, "Z", 2.25, R5, 1.0), key(0x1B, "X", 3.25, R5, 1.0),
    key(0x06, "C", 4.25, R5, 1.0), key(0x19, "V", 5.25, R5, 1.0),
    key(0x05, "B", 6.25, R5, 1.0), key(0x11, "N", 7.25, R5, 1.0),
    key(0x10, "M", 8.25, R5, 1.0), key(0x36, ",", 9.25, R5, 1.0),
    key(0x37, ".", 10.25, R5, 1.0), key(0x38, "/", 11.25, R5, 1.0),
    short(0xE5, "Shift destro", "Shift", 12.25, R5, 2.75),
    short(0x52, "Freccia su", "↑", NAV + 1.0, R5, 1.0),
    short(0x59, "Num 1", "1", PAD, R5, 1.0),
    short(0x5A, "Num 2", "2", PAD + 1.0, R5, 1.0),
    short(0x5B, "Num 3", "3", PAD + 2.0, R5, 1.0),
    tall(0x58, "Num Invio", "Invio", PAD + 3.0, R5),
    // Bottom row
    short(0xE0, "Ctrl sinistro", "Ctrl", 0.0, R6, 1.25),
    short(0xE3, "Win sinistro", "Win", 1.25, R6, 1.25),
    short(0xE2, "Alt sinistro", "Alt", 2.5, R6, 1.25),
    key(0x2C, "Spazio", 3.75, R6, 6.25),
    short(0xE6, "Alt destro", "AltGr", 10.0, R6, 1.25),
    short(0xE7, "Win destro", "Win", 11.25, R6, 1.25),
    key(0x65, "Menu", 12.5, R6, 1.25),
    short(0xE4, "Ctrl destro", "Ctrl", 13.75, R6, 1.25),
    short(0x50, "Freccia sinistra", "←", NAV, R6, 1.0),
    short(0x51, "Freccia giù", "↓", NAV + 1.0, R6, 1.0),
    short(0x4F, "Freccia destra", "→", NAV + 2.0, R6, 1.0),
    short(0x62, "Num 0", "0", PAD, R6, 2.0),
    short(0x63, "Num .", ".", PAD + 2.0, R6, 1.0),
];

const MODIFIERS: [(u8, &str); 4] = [
    (modifier::CTRL, "Ctrl"),
    (modifier::SHIFT, "Shift"),
    (modifier::ALT, "Alt"),
    (modifier::WIN, "Win"),
];

/// Most modifiers a target can hold (the device sends at most 3 usages).
const MAX_MODIFIERS: u32 = (hub_protocol::ops::keymap::MAX_COMBO_KEYS - 1) as u32;

/// Height of the modifier bar above the keys.
const BAR: f32 = 30.0;
const GAP: f32 = 8.0;

/// Name of a usage the keyboard has, for usages the device layout lacks.
pub fn name(usage: u8) -> Option<&'static str> {
    KEYS.iter()
        .find(|k| k.usage == usage)
        .map(|k| hub_i18n::lookup(k.name, EN))
}

/// Height the keyboard takes at width `width` within `max_height`, and the
/// key unit; `None` when it does not fit legibly.
pub fn size(width: f32, max_height: f32) -> Option<(f32, f32)> {
    let unit = (width / WIDTH)
        .min((max_height - BAR - GAP) / HEIGHT)
        .min(34.0);
    (unit >= 16.0).then_some((unit, BAR + GAP + unit * HEIGHT))
}

/// Draws the keyboard centred in `rect` with key unit `unit`. `target` is
/// the selected key's current target (modifiers, usage), if it sends a key;
/// `enabled` is false when no remappable key is selected. Returns the new
/// target when the user picks one. Without `combos` there are no modifiers
/// to add.
pub fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    unit: f32,
    target: Option<(u8, u8)>,
    enabled: bool,
    combos: bool,
) -> Option<(u8, u8)> {
    let p = palette(ui);
    let (mut modifiers, usage) = target.unwrap_or((0, 0));
    let mut picked = None;
    let width = unit * WIDTH;
    let left = rect.center().x - width / 2.0;
    let id = ui.make_persistent_id("virtual-keyboard");
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    if !enabled {
        ui.disable();
    }

    // Modifiers for a combination, above the keys.
    let bar = Rect::from_min_size(Pos2::new(left, rect.min.y), Vec2::new(width, BAR));
    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let held = modifiers.count_ones();
    for (mask, label) in MODIFIERS.into_iter().filter(|_| combos) {
        let on = modifiers & mask != 0;
        let can = target.is_some() && (on || held < MAX_MODIFIERS);
        if bar_ui
            .add_enabled(can, egui::Button::selectable(on, label))
            .clicked()
        {
            modifiers ^= mask;
            picked = Some((modifiers, usage));
        }
    }

    // Keys.
    let top = rect.min.y + BAR + GAP;
    let pad = (unit * 0.08).max(1.5);
    let painter = ui.painter_at(rect.expand(2.0));
    let dim = if enabled { 1.0 } else { 0.45 };
    for (i, k) in KEYS.iter().enumerate() {
        let r = Rect::from_min_size(
            Pos2::new(left + k.x * unit, top + k.y * unit),
            Vec2::new(k.w * unit, k.h * unit),
        )
        .shrink(pad / 2.0);
        let mut resp = ui.interact(r, id.with(i), Sense::click());
        if enabled {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if k.cap != k.name {
                resp = resp.on_hover_text(hub_i18n::lookup(k.name, EN));
            }
        }
        if resp.clicked() {
            picked = Some((modifiers, k.usage));
        }
        let current = target.is_some_and(|(_, u)| u == k.usage);
        let hovered = enabled && resp.hovered();
        let fill = if current {
            p.accent
        } else if hovered {
            p.surface.gamma_multiply(1.6)
        } else {
            p.surface
        };
        let stroke = if hovered {
            egui::Stroke::new(1.0, p.text_muted)
        } else {
            egui::Stroke::new(1.0, p.border)
        };
        painter.rect(
            r,
            unit * 0.14,
            fill.gamma_multiply(dim),
            stroke,
            egui::StrokeKind::Inside,
        );
        let cap = hub_i18n::lookup(k.cap, EN);
        let size = match cap.chars().count() {
            0..=3 => unit * 0.38,
            4..=5 => unit * 0.30,
            _ => unit * 0.26,
        };
        let color = if current {
            egui::Color32::WHITE
        } else {
            p.text
        };
        painter.text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            cap,
            egui::FontId::proportional(size.max(8.0)),
            color.gamma_multiply(dim),
        );
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_usage_appears_once() {
        for (i, a) in KEYS.iter().enumerate() {
            assert!(
                KEYS[i + 1..].iter().all(|b| b.usage != a.usage),
                "{} twice",
                a.name
            );
        }
    }

    #[test]
    fn keys_stay_inside_the_layout() {
        for k in KEYS {
            assert!(k.x + k.w <= WIDTH && k.y + k.h <= HEIGHT, "{}", k.name);
        }
    }

    #[test]
    fn caps_use_only_glyphs_segoe_ui_has() {
        // ⏎ and ⟵ are not in Segoe UI and showed as empty boxes.
        for k in KEYS {
            assert!(
                k.cap.chars().all(|c| c.is_ascii() || "←↑→↓ùÙ".contains(c)),
                "{}",
                k.name
            );
        }
    }
}
