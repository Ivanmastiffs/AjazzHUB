//! AJAZZ AK820 Pro (ANSI) on the official top-down photograph
//! `IMG_0253_…jpg` (1600×1600, purple/white variant confirmed by the user;
//! source and provenance in docs/OFFICIAL_PHOTO_INVENTORY.md).
//!
//! Every rectangle below was measured on that file on 2026-12-08 by scanning
//! pixel rows and columns for the dark gaps between keycaps: a rectangle is
//! the keycap footprint from gap to gap. Coordinates are photo pixels and are
//! normalised when the profile is built, so they never depend on the window.

use super::profile::{
    ColorVariant, DeviceProfile, Element, ElementKind, NormRect, PhotoAsset, Shape,
};
use hub_device::Model;
use std::sync::LazyLock;

const SIZE: [u32; 2] = [1600, 1600];

/// Vertical extent of the six key rows, in pixels.
const R0: (f32, f32) = (531.0, 614.0);
const R1: (f32, f32) = (636.0, 719.0);
const R2: (f32, f32) = (722.0, 804.0);
const R3: (f32, f32) = (807.0, 889.0);
const R4: (f32, f32) = (893.0, 974.0);
const R5: (f32, f32) = (979.0, 1059.0);

/// `(key id, name, x0, x1, (y0, y1))`. Ids are those of `hub_protocol::layout::ANSI`.
type KeySpec = (&'static str, &'static str, f32, f32, (f32, f32));

#[rustfmt::skip]
const KEYS: [KeySpec; 81] = [
    // Function row
    ("Esc", "Esc", 99.0, 181.0, R0),
    ("F1", "F1", 206.0, 288.0, R0),
    ("F2", "F2", 291.0, 373.0, R0),
    ("F3", "F3", 377.0, 458.0, R0),
    ("F4", "F4", 461.0, 542.0, R0),
    ("F5", "F5", 568.0, 649.0, R0),
    ("F6", "F6", 653.0, 733.0, R0),
    ("F7", "F7", 738.0, 818.0, R0),
    ("F8", "F8", 823.0, 902.0, R0),
    ("F9", "F9", 927.0, 1008.0, R0),
    ("F10", "F10", 1012.0, 1093.0, R0),
    ("F11", "F11", 1098.0, 1179.0, R0),
    ("F12", "F12", 1182.0, 1264.0, R0),
    ("Delete", "Delete", 1289.0, 1371.0, R0),
    // Number row
    ("Backquote", "` ~", 99.0, 180.0, R1),
    ("1", "1 !", 185.0, 266.0, R1),
    ("2", "2 @", 270.0, 351.0, R1),
    ("3", "3 #", 355.0, 436.0, R1),
    ("4", "4 $", 440.0, 521.0, R1),
    ("5", "5 %", 525.0, 606.0, R1),
    ("6", "6 ^", 609.0, 690.0, R1),
    ("7", "7 &", 694.0, 775.0, R1),
    ("8", "8 *", 779.0, 860.0, R1),
    ("9", "9 (", 864.0, 945.0, R1),
    ("0", "0 )", 949.0, 1030.0, R1),
    ("Minus", "- _", 1033.0, 1114.0, R1),
    ("Equal", "= +", 1118.0, 1199.0, R1),
    ("Backspace", "Backspace", 1203.0, 1370.0, R1),
    ("Home", "Home", 1413.0, 1495.0, (637.0, 713.0)),
    // Top letter row
    ("Tab", "Tab", 99.0, 224.0, R2),
    ("Q", "Q", 227.0, 308.0, R2),
    ("W", "W", 312.0, 393.0, R2),
    ("E", "E", 397.0, 478.0, R2),
    ("R", "R", 482.0, 563.0, R2),
    ("T", "T", 567.0, 648.0, R2),
    ("Y", "Y", 652.0, 733.0, R2),
    ("U", "U", 736.0, 818.0, R2),
    ("I", "I", 821.0, 902.0, R2),
    ("O", "O", 906.0, 987.0, R2),
    ("P", "P", 991.0, 1072.0, R2),
    ("BracketLeft", "[ {", 1076.0, 1157.0, R2),
    ("BracketRight", "] }", 1160.0, 1242.0, R2),
    ("Backslash", "\\ |", 1246.0, 1371.0, R2),
    ("PageUp", "PgUp", 1413.0, 1494.0, (722.0, 800.0)),
    // Home row
    ("CapsLock", "Caps Lock", 99.0, 246.0, R3),
    ("A", "A", 249.0, 330.0, R3),
    ("S", "S", 333.0, 415.0, R3),
    ("D", "D", 419.0, 500.0, R3),
    ("F", "F", 503.0, 584.0, R3),
    ("G", "G", 588.0, 669.0, R3),
    ("H", "H", 673.0, 754.0, R3),
    ("J", "J", 757.0, 839.0, R3),
    ("K", "K", 842.0, 924.0, R3),
    ("L", "L", 927.0, 1008.0, R3),
    ("Semicolon", "; :", 1012.0, 1094.0, R3),
    ("Quote", "' \"", 1097.0, 1178.0, R3),
    ("Enter", "Enter", 1182.0, 1371.0, R3),
    ("PageDown", "PgDn", 1413.0, 1495.0, (808.0, 889.0)),
    // Bottom letter row
    ("ShiftLeft", "Shift sinistro", 99.0, 288.0, R4),
    ("Z", "Z", 291.0, 372.0, R4),
    ("X", "X", 376.0, 457.0, R4),
    ("C", "C", 461.0, 542.0, R4),
    ("V", "V", 545.0, 626.0, R4),
    ("B", "B", 630.0, 711.0, R4),
    ("N", "N", 715.0, 796.0, R4),
    ("M", "M", 800.0, 881.0, R4),
    ("Comma", ", <", 884.0, 966.0, R4),
    ("Period", ". >", 969.0, 1050.0, R4),
    ("Slash", "/ ?", 1054.0, 1135.0, R4),
    ("ShiftRight", "Shift destro", 1139.0, 1285.0, R4),
    ("ArrowUp", "Freccia su", 1308.0, 1389.0, (912.0, 991.0)),
    // Space row
    ("ControlLeft", "Ctrl sinistro", 99.0, 201.0, R5),
    ("MetaLeft", "Win", 207.0, 308.0, R5),
    ("AltLeft", "Alt sinistro", 314.0, 414.0, R5),
    ("Space", "Barra spaziatrice", 419.0, 945.0, R5),
    ("AltRight", "Alt destro", 950.0, 1031.0, R5),
    ("Fn", "Fn", 1037.0, 1117.0, R5),
    ("ControlRight", "Ctrl destro", 1123.0, 1199.0, R5),
    ("ArrowLeft", "Freccia sinistra", 1223.0, 1304.0, (998.0, 1078.0)),
    ("ArrowDown", "Freccia giù", 1310.0, 1390.0, (998.0, 1078.0)),
    ("ArrowRight", "Freccia destra", 1394.0, 1474.0, (998.0, 1078.0)),
];

/// Keycap corner radius, pixels.
const KEY_RADIUS: f32 = 7.0;

/// The colours still sold; the black one is framed smaller and is scaled
/// onto the purple one's case (bodies measured with the cutout).
static COLORS: [ColorVariant; 2] = [
    ColorVariant {
        id: "purple",
        name: "Viola",
        swatch: [0xA8, 0x8F, 0xD8],
        file_name: "IMG_0253_f4467983-6003-4537-a45e-3abec82f2a3b.jpg",
        bytes: include_bytes!(
            "../../assets/official/ak820-pro/IMG_0253_f4467983-6003-4537-a45e-3abec82f2a3b.jpg"
        ),
        body: [66, 496, 1529, 1110],
    },
    ColorVariant {
        id: "black-grey",
        name: "Nero e grigio",
        swatch: [0x55, 0x55, 0x55],
        file_name: "203A9818.jpg",
        bytes: include_bytes!("../../assets/official/ak820-pro/203A9818.jpg"),
        body: [95, 507, 1482, 1086],
    },
];

pub static PROFILE: LazyLock<DeviceProfile> = LazyLock::new(build);

fn build() -> DeviceProfile {
    let px = |x0, y0, x1, y1| NormRect::from_px(SIZE, x0, y0, x1, y1);
    let mut elements: Vec<Element> = KEYS
        .iter()
        .map(|&(id, name, x0, x1, (y0, y1))| Element {
            id,
            name,
            kind: ElementKind::Key,
            shape: Shape::Rounded {
                rect: px(x0, y0, x1, y1),
                radius: KEY_RADIUS / SIZE[0] as f32,
            },
        })
        .collect();
    elements.push(Element {
        id: "display",
        name: "Display LCD",
        kind: ElementKind::Display,
        shape: Shape::Rounded {
            rect: px(1410.0, 903.0, 1497.0, 985.0),
            radius: 5.0 / SIZE[0] as f32,
        },
    });
    elements.push(Element {
        id: "knob",
        name: "Manopola",
        kind: ElementKind::Knob,
        // Measured: x 1413..1503, y 526..616.
        shape: Shape::Circle {
            cx: 1458.0 / SIZE[0] as f32,
            cy: 571.0 / SIZE[1] as f32,
            r: 46.0 / SIZE[0] as f32,
        },
    });

    DeviceProfile {
        model: Model::Ak820Pro,
        name: "AJAZZ AK820 Pro",
        variant: "ANSI",
        photo: PhotoAsset {
            id: "ak820-pro-top",
            file_name: "IMG_0253_f4467983-6003-4537-a45e-3abec82f2a3b.jpg",
            bytes: include_bytes!(
                "../../assets/official/ak820-pro/IMG_0253_f4467983-6003-4537-a45e-3abec82f2a3b.jpg"
            ),
            size: SIZE,
            // Case corners, measured on the photo: about 5 px.
            body_radius: Some(5.0),
            // The case, as the home screen's cutout finds it (x 70..1524,
            // y 500..1105), with the same 4 px margin: both pages frame the
            // keyboard alike.
            crop: px(66.0, 496.0, 1529.0, 1110.0),
            colors: &COLORS,
        },
        elements,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_protocol::layout::ANSI;

    #[test]
    fn every_ansi_key_has_exactly_one_hotspot() {
        let p = &*PROFILE;
        for key in &ANSI {
            let n = p.elements.iter().filter(|e| e.id == key.id).count();
            assert_eq!(n, 1, "{}", key.id);
        }
        let keys = p
            .elements
            .iter()
            .filter(|e| e.kind == ElementKind::Key)
            .count();
        assert_eq!(keys, ANSI.len());
        for e in p.elements.iter().filter(|e| e.kind == ElementKind::Key) {
            assert!(hub_protocol::layout::key(e.id).is_some(), "{}", e.id);
        }
    }

    #[test]
    fn display_and_knob_are_present() {
        let p = &*PROFILE;
        assert_eq!(
            p.elements
                .iter()
                .filter(|e| e.kind == ElementKind::Display)
                .count(),
            1
        );
        assert_eq!(
            p.elements
                .iter()
                .filter(|e| e.kind == ElementKind::Knob)
                .count(),
            1
        );
    }

    /// The configurator and the home screen show the same part of the photo.
    #[test]
    fn crop_matches_the_home_cutout() {
        let p = &*PROFILE;
        let mut full = image::load_from_memory(p.photo.bytes).unwrap().to_rgba8();
        let (cut, [x, y]) =
            crate::configurator::photo_view::cutout(&mut full, p.photo.body_radius).unwrap();
        let (w, h) = cut.dimensions();
        let [pw, ph] = p.photo.size.map(|v| v as f32);
        let c = p.photo.crop;
        let edges = [c.x0 * pw, c.y0 * ph, c.x1 * pw, c.y1 * ph];
        let want = [x, y, x + w, y + h].map(|v| v as f32);
        for (got, want) in edges.iter().zip(want) {
            assert!((got - want).abs() < 0.5, "crop {edges:?}, cutout {want:?}");
        }
    }

    /// Every colour has its case where the main photo has it, and nothing of
    /// the white background on its outline.
    #[test]
    fn every_colour_lines_up_with_the_hotspots() {
        use crate::configurator::photo_view::cutout;
        for c in &COLORS {
            let mut full = image::load_from_memory(c.bytes).unwrap().to_rgba8();
            let (cut, [x, y]) = cutout(&mut full, Some(5.0)).unwrap();
            let found = [x, y, x + cut.width(), y + cut.height()];
            for (got, want) in found.iter().zip(c.body) {
                assert!(got.abs_diff(want) <= 1, "{}: {found:?}", c.id);
            }
        }
    }

    #[test]
    fn hotspots_are_inside_the_shown_crop() {
        let p = &*PROFILE;
        for e in &p.elements {
            let b = e.shape.bounds(p.photo.aspect());
            assert!(b.width() > 0.0 && b.height() > 0.0, "{}", e.id);
            assert!(p.photo.crop.contains(&b), "{} outside the crop", e.id);
        }
    }

    #[test]
    fn hotspots_do_not_overlap() {
        let p = &*PROFILE;
        let aspect = p.photo.aspect();
        for (i, a) in p.elements.iter().enumerate() {
            for b in &p.elements[i + 1..] {
                assert!(
                    !a.shape.bounds(aspect).overlaps(&b.shape.bounds(aspect)),
                    "{} overlaps {}",
                    a.id,
                    b.id
                );
            }
        }
    }

    #[test]
    fn hotspot_geometry_follows_the_key_widths() {
        // A 1u key and the 6.25u space bar must keep their real proportion.
        let p = &*PROFILE;
        let w = |id| p.element(id).unwrap().shape.bounds(1.0).width();
        let ratio = w("Space") / w("Q");
        assert!((ratio - 6.4).abs() < 0.3, "space/Q = {ratio}");
        // Neighbouring keys keep a constant pitch (85 px ≈ 1u).
        let x = |id| p.element(id).unwrap().shape.bounds(1.0).x0 * 1600.0;
        assert!(((x("W") - x("Q")) - 85.0).abs() < 2.0);
    }

    #[test]
    fn embedded_photo_has_the_declared_size() {
        let p = &*PROFILE;
        let img = image::load_from_memory(p.photo.bytes).unwrap();
        assert_eq!([img.width(), img.height()], p.photo.size);
    }
}
