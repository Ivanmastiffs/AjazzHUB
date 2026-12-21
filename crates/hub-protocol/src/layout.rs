//! AK820 Pro ANSI layout: 81 keys.
//!
//! `led` is the firmware `light_index` (one-based, with gaps) used both by the
//! RGB bank and by the keymap bank. Indices from ak820pro-modder
//! `legacy_rgb::ANSI_LED_SLOTS` (MIT, © 2026 wsclx), verified there on a
//! wired ANSI keyboard (W=39, A=56, S=57, D=58).
//! On 2026-12-08 every index was found equal to `light_index` in the official
//! app's `rgb-keyboard.xml` (V1.0.0.5) and checked row by row on the user's
//! keyboard (0C45:8009, FW 1.14). `usage` is the standard HID
//! keyboard usage (0 for Fn, which has none). `x`/`w` are in key units for drawing.

/// Number of 4-byte slots in the RGB and keymap banks.
pub const BANK_SLOTS: usize = 144;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyDef {
    /// Stable name (also used in profile files).
    pub id: &'static str,
    /// Text drawn on the key.
    pub label: &'static str,
    pub led: u8,
    pub usage: u8,
    pub row: u8,
    pub x: f32,
    pub w: f32,
}

const fn k(
    id: &'static str,
    label: &'static str,
    led: u8,
    usage: u8,
    row: u8,
    x: f32,
    w: f32,
) -> KeyDef {
    KeyDef {
        id,
        label,
        led,
        usage,
        row,
        x,
        w,
    }
}

pub const ANSI: [KeyDef; 81] = [
    // Row 0
    k("Esc", "Esc", 1, 0x29, 0, 0.0, 1.0),
    k("F1", "F1", 2, 0x3A, 0, 1.0, 1.0),
    k("F2", "F2", 3, 0x3B, 0, 2.0, 1.0),
    k("F3", "F3", 4, 0x3C, 0, 3.0, 1.0),
    k("F4", "F4", 5, 0x3D, 0, 4.0, 1.0),
    k("F5", "F5", 6, 0x3E, 0, 5.0, 1.0),
    k("F6", "F6", 7, 0x3F, 0, 6.0, 1.0),
    k("F7", "F7", 8, 0x40, 0, 7.0, 1.0),
    k("F8", "F8", 9, 0x41, 0, 8.0, 1.0),
    k("F9", "F9", 10, 0x42, 0, 9.0, 1.0),
    k("F10", "F10", 11, 0x43, 0, 10.0, 1.0),
    k("F11", "F11", 12, 0x44, 0, 11.0, 1.0),
    k("F12", "F12", 13, 0x45, 0, 12.0, 1.0),
    k("Delete", "Del", 119, 0x4C, 0, 15.0, 1.0),
    // Row 1
    k("Backquote", "`", 19, 0x35, 1, 0.0, 1.0),
    k("1", "1", 20, 0x1E, 1, 1.0, 1.0),
    k("2", "2", 21, 0x1F, 1, 2.0, 1.0),
    k("3", "3", 22, 0x20, 1, 3.0, 1.0),
    k("4", "4", 23, 0x21, 1, 4.0, 1.0),
    k("5", "5", 24, 0x22, 1, 5.0, 1.0),
    k("6", "6", 25, 0x23, 1, 6.0, 1.0),
    k("7", "7", 26, 0x24, 1, 7.0, 1.0),
    k("8", "8", 27, 0x25, 1, 8.0, 1.0),
    k("9", "9", 28, 0x26, 1, 9.0, 1.0),
    k("0", "0", 29, 0x27, 1, 10.0, 1.0),
    k("Minus", "-", 30, 0x2D, 1, 11.0, 1.0),
    k("Equal", "=", 31, 0x2E, 1, 12.0, 1.0),
    k("Backspace", "Backspace", 103, 0x2A, 1, 13.0, 2.0),
    k("Home", "Home", 117, 0x4A, 1, 15.0, 1.0),
    // Row 2
    k("Tab", "Tab", 37, 0x2B, 2, 0.0, 1.5),
    k("Q", "Q", 38, 0x14, 2, 1.5, 1.0),
    k("W", "W", 39, 0x1A, 2, 2.5, 1.0),
    k("E", "E", 40, 0x08, 2, 3.5, 1.0),
    k("R", "R", 41, 0x15, 2, 4.5, 1.0),
    k("T", "T", 42, 0x17, 2, 5.5, 1.0),
    k("Y", "Y", 43, 0x1C, 2, 6.5, 1.0),
    k("U", "U", 44, 0x18, 2, 7.5, 1.0),
    k("I", "I", 45, 0x0C, 2, 8.5, 1.0),
    k("O", "O", 46, 0x12, 2, 9.5, 1.0),
    k("P", "P", 47, 0x13, 2, 10.5, 1.0),
    k("BracketLeft", "[", 48, 0x2F, 2, 11.5, 1.0),
    k("BracketRight", "]", 49, 0x30, 2, 12.5, 1.0),
    k("Backslash", "\\", 67, 0x31, 2, 13.5, 1.5),
    k("PageUp", "PgUp", 118, 0x4B, 2, 15.0, 1.0),
    // Row 3
    k("CapsLock", "Caps", 55, 0x39, 3, 0.0, 1.75),
    k("A", "A", 56, 0x04, 3, 1.75, 1.0),
    k("S", "S", 57, 0x16, 3, 2.75, 1.0),
    k("D", "D", 58, 0x07, 3, 3.75, 1.0),
    k("F", "F", 59, 0x09, 3, 4.75, 1.0),
    k("G", "G", 60, 0x0A, 3, 5.75, 1.0),
    k("H", "H", 61, 0x0B, 3, 6.75, 1.0),
    k("J", "J", 62, 0x0D, 3, 7.75, 1.0),
    k("K", "K", 63, 0x0E, 3, 8.75, 1.0),
    k("L", "L", 64, 0x0F, 3, 9.75, 1.0),
    k("Semicolon", ";", 65, 0x33, 3, 10.75, 1.0),
    k("Quote", "'", 66, 0x34, 3, 11.75, 1.0),
    k("Enter", "Enter", 85, 0x28, 3, 12.75, 2.25),
    k("PageDown", "PgDn", 121, 0x4E, 3, 15.0, 1.0),
    // Row 4
    k("ShiftLeft", "Shift", 73, 0xE1, 4, 0.0, 2.25),
    k("Z", "Z", 74, 0x1D, 4, 2.25, 1.0),
    k("X", "X", 75, 0x1B, 4, 3.25, 1.0),
    k("C", "C", 76, 0x06, 4, 4.25, 1.0),
    k("V", "V", 77, 0x19, 4, 5.25, 1.0),
    k("B", "B", 78, 0x05, 4, 6.25, 1.0),
    k("N", "N", 79, 0x11, 4, 7.25, 1.0),
    k("M", "M", 80, 0x10, 4, 8.25, 1.0),
    k("Comma", ",", 81, 0x36, 4, 9.25, 1.0),
    k("Period", ".", 82, 0x37, 4, 10.25, 1.0),
    k("Slash", "/", 83, 0x38, 4, 11.25, 1.0),
    k("ShiftRight", "Shift", 84, 0xE5, 4, 12.25, 1.75),
    k("ArrowUp", "↑", 101, 0x52, 4, 14.0, 1.0),
    // Row 5
    k("ControlLeft", "Ctrl", 91, 0xE0, 5, 0.0, 1.25),
    k("MetaLeft", "Win", 92, 0xE3, 5, 1.25, 1.25),
    k("AltLeft", "Alt", 93, 0xE2, 5, 2.5, 1.25),
    k("Space", "", 94, 0x2C, 5, 3.75, 6.25),
    k("AltRight", "Alt", 95, 0xE6, 5, 10.0, 1.0),
    k("Fn", "Fn", 96, 0x00, 5, 11.0, 1.0),
    k("ControlRight", "Ctrl", 98, 0xE4, 5, 12.0, 1.0),
    k("ArrowLeft", "←", 99, 0x50, 5, 13.0, 1.0),
    k("ArrowDown", "↓", 100, 0x51, 5, 14.0, 1.0),
    k("ArrowRight", "→", 102, 0x4F, 5, 15.0, 1.0),
];

pub fn key(id: &str) -> Option<&'static KeyDef> {
    ANSI.iter().find(|k| k.id == id)
}

/// Keys the Fn layer cannot remap: `fnlayer_disable="1"` in the official
/// app's `rgb-keyboard.xml` (V1.0.0.5). The firmware keeps its own Fn
/// combinations on them, and the app highlights them on the Fn layer.
pub const FN_LAYER_LOCKED: [&str; 6] = ["Esc", "Backspace", "Home", "Backslash", "MetaLeft", "Fn"];

/// Whether `id` keeps its firmware function on the Fn layer.
pub fn fn_layer_locked(id: &str) -> bool {
    FN_LAYER_LOCKED.contains(&id)
}

pub const ROWS: u8 = 6;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verified_reference_indices() {
        assert_eq!(key("W").unwrap().led, 39);
        assert_eq!(key("A").unwrap().led, 56);
        assert_eq!(key("S").unwrap().led, 57);
        assert_eq!(key("D").unwrap().led, 58);
        assert_eq!(key("Enter").unwrap().led, 85);
        assert_eq!(key("Space").unwrap().led, 94);
        assert_eq!(key("Backspace").unwrap().led, 103);
    }

    #[test]
    fn leds_and_ids_unique_and_in_bank() {
        for (i, a) in ANSI.iter().enumerate() {
            assert!(
                (a.led as usize) < BANK_SLOTS - 1,
                "{} uses the trailer slot",
                a.id
            );
            for b in &ANSI[i + 1..] {
                assert_ne!(a.led, b.led, "{} / {}", a.id, b.id);
                assert_ne!(a.id, b.id);
            }
        }
    }

    #[test]
    fn rows_do_not_overlap() {
        for a in &ANSI {
            for b in ANSI.iter().filter(|b| b.row == a.row && b.id != a.id) {
                let overlap = a.x < b.x + b.w && b.x < a.x + a.w;
                assert!(!overlap, "{} overlaps {}", a.id, b.id);
            }
            assert!(a.x + a.w <= 16.0);
        }
    }
}
