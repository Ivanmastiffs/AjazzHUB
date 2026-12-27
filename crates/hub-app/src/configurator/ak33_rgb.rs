//! AJAZZ AK33 RGB (82 keys, ANSI), on a picture of it in each colour, on white.
//!
//! The picture in the original "AJAZZ AK33 RGB Keyboard Driver"
//! (`main_normal.jpg`, kept for reference) shows a version with a double-width
//! Esc and Delete, no Fn and other legends. The black one is a product photo
//! with its lights taken out and the legends drawn again; the white one is a
//! drawing. Both follow a photo of a
//! real 82-key one: Esc and Del one and a half keys wide with F1 to Fn between
//! them (F1 above Q), and the legends printed on its keys.
//!
//! The other key rectangles are those of the original's `Main.ini`, in the
//! pixels of its window; [`px`] moves them onto the picture here.

use super::profile::{
    ColorVariant, DeviceProfile, Element, ElementKind, NormRect, PhotoAsset, Shape,
};
use hub_device::Model;
use std::sync::LazyLock;

const SIZE: [u32; 2] = [1620, 660];

/// `(key id, name, x, y, width)` in the original's window. Ids are those of
/// `hub_protocol::ak33::KEYS`.
type KeySpec = (&'static str, &'static str, f32, f32, f32);

const KEY_HEIGHT: f32 = 45.0;

#[rustfmt::skip]
const KEYS: [KeySpec; 82] = [
    // Function row
    ("Esc", "Esc", 100.0, 150.0, 69.0),
    ("F1", "F1", 172.0, 150.0, 45.0),
    ("F2", "F2", 220.0, 150.0, 45.0),
    ("F3", "F3", 268.0, 150.0, 45.0),
    ("F4", "F4", 316.0, 150.0, 45.0),
    ("F5", "F5", 363.0, 150.0, 45.0),
    ("F6", "F6", 411.0, 150.0, 45.0),
    ("F7", "F7", 459.0, 150.0, 45.0),
    ("F8", "F8", 507.0, 150.0, 45.0),
    ("F9", "F9", 554.0, 150.0, 45.0),
    ("F10", "F10", 602.0, 150.0, 45.0),
    ("F11", "F11", 650.0, 150.0, 45.0),
    ("F12", "F12", 698.0, 150.0, 45.0),
    ("Fn", "Fn", 745.0, 150.0, 45.0),
    ("Delete", "Delete", 793.0, 150.0, 69.0),
    // Number row
    ("Backquote", "` ~", 100.0, 198.0, 45.0),
    ("1", "1 !", 148.0, 198.0, 45.0),
    ("2", "2 @", 196.0, 198.0, 45.0),
    ("3", "3 #", 244.0, 198.0, 45.0),
    ("4", "4 $", 292.0, 198.0, 45.0),
    ("5", "5 %", 339.0, 198.0, 45.0),
    ("6", "6 ^", 387.0, 198.0, 45.0),
    ("7", "7 &", 435.0, 198.0, 45.0),
    ("8", "8 *", 483.0, 198.0, 45.0),
    ("9", "9 (", 530.0, 198.0, 45.0),
    ("0", "0 )", 578.0, 198.0, 45.0),
    ("Minus", "- _", 626.0, 198.0, 45.0),
    ("Equal", "= +", 674.0, 198.0, 45.0),
    ("Backspace", "Backspace", 721.0, 198.0, 93.0),
    ("Home", "Home", 817.0, 198.0, 45.0),
    // Top letter row
    ("Tab", "Tab", 100.0, 246.0, 69.0),
    ("Q", "Q", 172.0, 246.0, 45.0),
    ("W", "W", 220.0, 246.0, 45.0),
    ("E", "E", 268.0, 246.0, 45.0),
    ("R", "R", 316.0, 246.0, 45.0),
    ("T", "T", 363.0, 246.0, 45.0),
    ("Y", "Y", 411.0, 246.0, 45.0),
    ("U", "U", 459.0, 246.0, 45.0),
    ("I", "I", 507.0, 246.0, 45.0),
    ("O", "O", 554.0, 246.0, 45.0),
    ("P", "P", 602.0, 246.0, 45.0),
    ("BracketLeft", "[ {", 650.0, 246.0, 45.0),
    ("BracketRight", "] }", 698.0, 246.0, 45.0),
    ("Backslash", "\\ |", 745.0, 246.0, 69.0),
    ("PageUp", "PgUp", 817.0, 246.0, 45.0),
    // Home row
    ("CapsLock", "Caps Lock", 100.0, 293.0, 81.0),
    ("A", "A", 184.0, 293.0, 45.0),
    ("S", "S", 232.0, 293.0, 45.0),
    ("D", "D", 280.0, 293.0, 45.0),
    ("F", "F", 328.0, 293.0, 45.0),
    ("G", "G", 375.0, 293.0, 45.0),
    ("H", "H", 423.0, 293.0, 45.0),
    ("J", "J", 471.0, 293.0, 45.0),
    ("K", "K", 518.0, 293.0, 45.0),
    ("L", "L", 566.0, 293.0, 45.0),
    ("Semicolon", "; :", 614.0, 293.0, 45.0),
    ("Quote", "' \"", 662.0, 293.0, 45.0),
    ("Enter", "Enter", 709.0, 293.0, 105.0),
    ("PageDown", "PgDn", 817.0, 293.0, 45.0),
    // Bottom letter row
    ("ShiftLeft", "Shift sinistro", 100.0, 341.0, 105.0),
    ("Z", "Z", 208.0, 341.0, 45.0),
    ("X", "X", 256.0, 341.0, 45.0),
    ("C", "C", 304.0, 341.0, 45.0),
    ("V", "V", 352.0, 341.0, 45.0),
    ("B", "B", 399.0, 341.0, 45.0),
    ("N", "N", 447.0, 341.0, 45.0),
    ("M", "M", 495.0, 341.0, 45.0),
    ("Comma", ", <", 542.0, 341.0, 45.0),
    ("Period", ". >", 590.0, 341.0, 45.0),
    ("Slash", "/ ?", 638.0, 341.0, 45.0),
    ("ShiftRight", "Shift destro", 686.0, 341.0, 56.0),
    ("ArrowUp", "Freccia su", 745.0, 341.0, 57.0),
    ("End", "Fine", 805.0, 341.0, 57.0),
    // Space row
    ("ControlLeft", "Ctrl sinistro", 100.0, 389.0, 58.0),
    ("MetaLeft", "Win", 160.0, 389.0, 57.0),
    ("AltLeft", "Alt sinistro", 220.0, 389.0, 57.0),
    ("Space", "Barra spaziatrice", 280.0, 389.0, 295.0),
    ("AltRight", "Alt destro", 578.0, 389.0, 57.0),
    ("ControlRight", "Ctrl destro", 638.0, 389.0, 45.0),
    ("ArrowLeft", "Freccia sinistra", 685.0, 389.0, 57.0),
    ("ArrowDown", "Freccia giù", 745.0, 389.0, 57.0),
    ("ArrowRight", "Freccia destra", 805.0, 389.0, 57.0),
];

/// Keycap corner radius, pixels.
const KEY_RADIUS: f32 = 8.0;

/// From the original's window to the picture: cut at (76, 127), doubled.
fn px(x0: f32, y0: f32, x1: f32, y1: f32) -> NormRect {
    let (x, y) = (|v: f32| (v - 76.0) * 2.0, |v: f32| (v - 127.0) * 2.0);
    NormRect::from_px(SIZE, x(x0), y(y0), x(x1), y(y1))
}

/// The case in both pictures, pixels.
const BODY: [u32; 4] = [28, 28, 1592, 632];

/// Both have the layout of a real one with a cable; some legends differ. Only
/// the black one was tested with this software.
static COLORS: [ColorVariant; 2] = [
    ColorVariant {
        id: "black",
        name: "Nero",
        swatch: [0x2A, 0x2A, 0x2C],
        file_name: "main_black.jpg",
        bytes: include_bytes!("../../assets/official/ak33-rgb/main_black.jpg"),
        body: BODY,
    },
    ColorVariant {
        id: "white",
        name: "Bianco",
        swatch: [0xF2, 0xF2, 0xF2],
        file_name: "main_white.jpg",
        bytes: include_bytes!("../../assets/official/ak33-rgb/main_white.jpg"),
        body: BODY,
    },
];

pub static PROFILE: LazyLock<DeviceProfile> = LazyLock::new(|| DeviceProfile {
    model: Model::Ak33Rgb,
    name: "AJAZZ AK33 RGB",
    variant: "ANSI",
    photo: PhotoAsset {
        id: "ak33-rgb-top",
        file_name: "main_black.jpg",
        bytes: include_bytes!("../../assets/official/ak33-rgb/main_black.jpg"),
        size: SIZE,
        body_radius: Some(22.0),
        crop: NormRect::from_px(SIZE, 24.0, 24.0, 1596.0, 636.0),
        colors: &COLORS,
    },
    elements: KEYS
        .iter()
        .map(|&(id, name, x, y, w)| Element {
            id,
            name,
            kind: ElementKind::Key,
            shape: Shape::Rounded {
                rect: px(x, y, x + w, y + KEY_HEIGHT),
                radius: KEY_RADIUS / SIZE[0] as f32,
            },
        })
        .collect(),
});

#[cfg(test)]
mod tests {
    use super::*;
    use hub_protocol::ak33;

    #[test]
    fn every_key_has_exactly_one_hotspot() {
        assert_eq!(PROFILE.elements.len(), ak33::KEYS.len());
        for k in &ak33::KEYS {
            assert!(PROFILE.element(k.id).is_some(), "{}", k.id);
        }
    }

    #[test]
    fn hotspots_are_on_the_keyboard_and_apart() {
        let aspect = PROFILE.photo.aspect();
        for (i, a) in PROFILE.elements.iter().enumerate() {
            let r = a.shape.bounds(aspect);
            assert!(PROFILE.photo.crop.contains(&r), "{}", a.id);
            for b in &PROFILE.elements[i + 1..] {
                assert!(
                    !r.overlaps(&b.shape.bounds(aspect)),
                    "{} overlaps {}",
                    a.id,
                    b.id
                );
            }
        }
    }

    /// The configurator and the home screen show the same part of the picture,
    /// in both colours.
    #[test]
    fn crop_matches_the_home_cutout() {
        let photo = &PROFILE.photo;
        let [pw, ph] = photo.size.map(|v| v as f32);
        let c = photo.crop;
        let edges = [c.x0 * pw, c.y0 * ph, c.x1 * pw, c.y1 * ph];
        for color in photo.colors {
            let mut full = image::load_from_memory(color.bytes).unwrap().to_rgba8();
            assert_eq!([full.width(), full.height()], photo.size);
            let (cut, [x, y]) =
                crate::configurator::photo_view::cutout(&mut full, photo.body_radius).unwrap();
            let want = [x, y, x + cut.width(), y + cut.height()].map(|v| v as f32);
            for (got, side) in edges.iter().zip(want) {
                assert!(
                    (got - side).abs() < 0.5,
                    "{}: crop {edges:?}, cutout {want:?}",
                    color.id
                );
            }
        }
    }
}
