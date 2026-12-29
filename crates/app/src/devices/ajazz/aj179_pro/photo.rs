//! AJAZZ AJ179 PRO (white) on the official top-down photograph `white.jpg` of
//! the AJ179 series page (1600×1600).
//!
//! Measured on that file on 2026-12-20 by scanning pixel rows and columns:
//! the seam between the buttons and the shell is at y ≈ 720, the wheel's
//! black rubber spans x 758..841, y 353..528, the DPI button sits under it
//! (y 530..625), the side buttons are the dark strips on the left edge
//! (y 546..699 and 712..872). Coordinates are photo pixels.

use crate::configurator::profile::{
    ColorVariant, DeviceProfile, Element, ElementKind, NormRect, PhotoAsset, Shape, norm_points,
};
use device::Model;
use std::sync::LazyLock;

const SIZE: [u32; 2] = [1600, 1600];

/// Element id of the DPI button: it only switches DPI levels.
pub const DPI_BUTTON: &str = "Dpi";

/// Left button: from the wheel channel's rim (x 758.6), round the U of
/// the slot under the DPI button (bottom y 630) and down the centre seam
/// (x 800), out to the seam along the side (x 555..614, a grey line inside
/// the shell's edge), down to the curved seam (y 684..731). Seams found
/// as pixels 8 levels darker than both neighbours, every 10 rows.
#[rustfmt::skip]
const LEFT: [[f32; 2]; 44] = norm_points(SIZE, [
    [758.6, 267.0], [758.6, 600.0], [759.4, 605.9], [761.8, 611.5],
    [765.6, 616.7], [770.7, 621.2], [777.0, 624.9], [784.2, 627.7],
    [791.9, 629.4], [800.0, 630.0], [800.0, 731.0], [760.0, 731.0],
    [740.0, 730.0], [720.0, 728.0], [700.0, 727.0], [680.0, 725.0],
    [660.0, 722.0], [640.0, 719.0], [620.0, 715.0], [603.0, 710.0],
    [589.0, 700.0], [580.0, 690.0], [574.0, 680.0], [569.0, 670.0],
    [565.0, 660.0], [562.0, 640.0], [560.0, 615.0], [558.0, 590.0],
    [556.0, 560.0], [555.0, 500.0], [556.0, 440.0], [557.0, 410.0],
    [559.0, 390.0], [561.0, 370.0], [566.0, 350.0], [572.0, 340.0],
    [579.0, 330.0], [588.0, 320.0], [600.0, 310.0], [614.0, 300.0],
    [636.0, 290.0], [662.0, 280.0], [706.0, 270.0], [730.0, 267.0],
]);

/// Right button, the same on the other side (side seam x 1000..1042).
#[rustfmt::skip]
const RIGHT: [[f32; 2]; 43] = norm_points(SIZE, [
    [841.4, 267.0], [870.0, 268.0], [908.0, 280.0], [939.0, 290.0],
    [966.0, 300.0], [985.0, 310.0], [1000.0, 320.0], [1011.0, 330.0],
    [1020.0, 340.0], [1032.0, 360.0], [1036.0, 380.0], [1038.0, 400.0],
    [1040.0, 420.0], [1042.0, 460.0], [1042.0, 540.0], [1040.0, 580.0],
    [1039.0, 610.0], [1037.0, 635.0], [1035.0, 650.0], [1033.0, 660.0],
    [1030.0, 670.0], [1026.0, 680.0], [1019.0, 690.0], [1011.0, 700.0],
    [996.0, 710.0], [980.0, 715.0], [960.0, 719.0], [940.0, 722.0],
    [920.0, 724.0], [900.0, 726.0], [880.0, 728.0], [860.0, 730.0],
    [840.0, 731.0], [800.0, 731.0], [800.0, 630.0], [808.1, 629.4],
    [815.8, 627.7], [823.0, 624.9], [829.3, 621.2], [834.4, 616.7],
    [838.2, 611.5], [840.6, 605.9], [841.4, 600.0],
]);

/// DPI button: top edge curving under the wheel (y 519 on the left, 531
/// on the right, where the wheel's rim comes down to y 540), straight
/// sides (x 762..838), round foot down to y 626.5. Measured on the photo
/// at 3.5× on 2026-12-21.
#[rustfmt::skip]
const DPI: [[f32; 2]; 22] = norm_points(SIZE, [
    [763.0, 519.0], [775.0, 524.0], [790.0, 527.5], [805.0, 529.5],
    [820.0, 530.5], [833.0, 531.0], [838.0, 540.0], [838.0, 600.0],
    [836.7, 606.9], [832.9, 613.2], [826.9, 618.7], [819.0, 622.9],
    [809.8, 625.6], [800.0, 626.5], [790.2, 625.6], [781.0, 622.9],
    [773.1, 618.7], [767.1, 613.2], [763.3, 606.9], [762.0, 600.0],
    [762.0, 600.0], [762.0, 530.0],
]);

/// Side view: the official photos of the AJ179 PRO variants (white and
/// black, same render), on the "8K" dock. The side buttons are traced on
/// their black caps in the white photo (pixels darker than 70, one blob
/// each), 2 px wider.
const SIDE_SIZE: [u32; 2] = [1600, 1600];

/// Front side button (towards the wheel): Forward.
#[rustfmt::skip]
const FORWARD: [[f32; 2]; 24] = norm_points(SIDE_SIZE, [
    [498.0, 487.0], [488.0, 500.0], [491.0, 512.0], [494.0, 523.0],
    [498.0, 535.0], [505.0, 546.0], [523.0, 558.0], [544.0, 569.0],
    [564.0, 581.0], [581.0, 592.0], [597.0, 604.0], [609.0, 618.0],
    [618.0, 618.0], [627.0, 604.0], [633.0, 592.0], [638.0, 581.0],
    [636.0, 569.0], [629.0, 558.0], [612.0, 546.0], [596.0, 535.0],
    [575.0, 523.0], [555.0, 512.0], [530.0, 500.0], [502.0, 487.0],
]);

/// Rear side button: Back.
#[rustfmt::skip]
const BACK: [[f32; 2]; 24] = norm_points(SIDE_SIZE, [
    [655.0, 584.0], [640.0, 599.0], [632.0, 613.0], [628.0, 627.0],
    [638.0, 641.0], [653.0, 655.0], [664.0, 668.0], [677.0, 682.0],
    [688.0, 696.0], [698.0, 710.0], [707.0, 724.0], [732.0, 740.0],
    [764.0, 740.0], [773.0, 724.0], [771.0, 710.0], [761.0, 696.0],
    [752.0, 682.0], [741.0, 668.0], [730.0, 655.0], [719.0, 641.0],
    [706.0, 627.0], [693.0, 613.0], [678.0, 599.0], [659.0, 584.0],
]);

/// Both variants share the frame (bodies measured with the cutout).
static SIDE_COLORS: [ColorVariant; 2] = [
    ColorVariant {
        id: "white",
        name: "Bianco",
        swatch: [0xF2, 0xF2, 0xF2],
        file_name: "side-white.jpg",
        bytes: include_bytes!("../../../../assets/ajazz/aj179-pro/side-white.jpg"),
        body: [326, 201, 1308, 1244],
    },
    ColorVariant {
        id: "black",
        name: "Nero",
        swatch: [0x26, 0x26, 0x26],
        file_name: "side-black.jpg",
        bytes: include_bytes!("../../../../assets/ajazz/aj179-pro/side-black.jpg"),
        body: [326, 201, 1308, 1244],
    },
];

/// The mouse from the side, with the two side buttons.
pub static SIDE: LazyLock<DeviceProfile> = LazyLock::new(|| {
    let outline = |id, name, points: &'static [[f32; 2]]| Element {
        id,
        name,
        kind: ElementKind::Button,
        shape: Shape::Polygon(points),
    };
    DeviceProfile {
        model: Model::Aj179Pro,
        name: "AJAZZ AJ179 PRO",
        variant: "",
        photo: PhotoAsset {
            id: "aj179-pro-side",
            file_name: "side-white.jpg",
            bytes: include_bytes!("../../../../assets/ajazz/aj179-pro/side-white.jpg"),
            size: SIDE_SIZE,
            body_radius: None,
            crop: NormRect::from_px(SIDE_SIZE, 326.0, 201.0, 1308.0, 1244.0),
            colors: &SIDE_COLORS,
        },
        elements: vec![
            outline("Forward", "Avanti", &FORWARD),
            outline("Back", "Indietro", &BACK),
        ],
    }
});

/// Both views: from above, then from the side.
pub fn views() -> [&'static DeviceProfile; 2] {
    [&PROFILE, &SIDE]
}

/// The element `id` and the view it is on.
pub fn element(id: &str) -> Option<(&'static DeviceProfile, &'static Element)> {
    views()
        .into_iter()
        .find_map(|v| v.element(id).map(|e| (v, e)))
}

/// The wheel's rubber (x 760..838, y 356..518, where the DPI button starts) in three parts.
#[rustfmt::skip]
const WHEEL: [(&str, &str, f32, f32, f32, f32, f32); 3] = [
    ("WheelUp", "Rotella su", 760.0, 356.0, 838.0, 408.0, 14.0),
    ("Middle", "Clic rotella", 760.0, 412.0, 838.0, 470.0, 6.0),
    ("WheelDown", "Rotella giù", 760.0, 474.0, 838.0, 518.0, 14.0),
];

fn px(x0: f32, y0: f32, x1: f32, y1: f32) -> NormRect {
    NormRect::from_px(SIZE, x0, y0, x1, y1)
}

/// The button an element stands for (none for the DPI button).
pub fn button(id: &str) -> Option<protocol::mouse::Button> {
    use protocol::mouse::Button;
    Some(match id {
        "Left" => Button::Left,
        "Right" => Button::Right,
        "WheelUp" => Button::WheelUp,
        "Middle" => Button::Middle,
        "WheelDown" => Button::WheelDown,
        "Forward" => Button::Forward,
        "Back" => Button::Back,
        _ => return None,
    })
}

/// The AJ179 PRO comes in white and black only (blue and orange are the
/// APEX), framed alike (bodies measured with the cutout).
static COLORS: [ColorVariant; 2] = [
    ColorVariant {
        id: "white",
        name: "Bianco",
        swatch: [0xF2, 0xF2, 0xF2],
        file_name: "white.jpg",
        bytes: include_bytes!("../../../../assets/ajazz/aj179-pro/white.jpg"),
        body: [517, 260, 1086, 1280],
    },
    ColorVariant {
        id: "black",
        name: "Nero",
        swatch: [0x26, 0x26, 0x26],
        file_name: "black.jpg",
        bytes: include_bytes!("../../../../assets/ajazz/aj179-pro/black.jpg"),
        body: [517, 260, 1086, 1280],
    },
];

pub static PROFILE: LazyLock<DeviceProfile> = LazyLock::new(build);

fn build() -> DeviceProfile {
    let outline = |id, name, points: &'static [[f32; 2]]| Element {
        id,
        name,
        kind: ElementKind::Button,
        shape: Shape::Polygon(points),
    };
    let mut elements = vec![
        outline("Left", "Pulsante sinistro", &LEFT),
        outline("Right", "Pulsante destro", &RIGHT),
    ];
    elements.extend(WHEEL.iter().map(|&(id, name, x0, y0, x1, y1, r)| Element {
        id,
        name,
        kind: ElementKind::Button,
        shape: Shape::Rounded {
            rect: px(x0, y0, x1, y1),
            radius: r / SIZE[0] as f32,
        },
    }));
    elements.push(outline(DPI_BUTTON, "Pulsante DPI", &DPI));
    DeviceProfile {
        model: Model::Aj179Pro,
        name: "AJAZZ AJ179 PRO",
        variant: "",
        photo: PhotoAsset {
            id: "aj179-pro-white",
            file_name: "white.jpg",
            bytes: include_bytes!("../../../../assets/ajazz/aj179-pro/white.jpg"),
            size: SIZE,
            body_radius: None,
            // The mouse as the cutout finds it (x 517..1086, y 260..1280).
            crop: px(517.0, 260.0, 1086.0, 1280.0),
            colors: &COLORS,
        },
        elements,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_has_one_hotspot() {
        for b in protocol::mouse::Button::ALL {
            let n = views()
                .iter()
                .flat_map(|v| &v.elements)
                .filter(|e| button(e.id) == Some(b))
                .count();
            assert_eq!(n, 1, "{b:?}");
        }
        assert!(element(DPI_BUTTON).is_some());
    }

    #[test]
    fn crop_matches_the_home_cutout() {
        for p in views() {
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
    }

    #[test]
    fn hotspots_are_inside_the_crop_and_apart() {
        for p in views() {
            let aspect = p.photo.aspect();
            for (i, a) in p.elements.iter().enumerate() {
                let ba = a.shape.bounds(aspect);
                assert!(p.photo.crop.contains(&ba), "{} outside the crop", a.id);
                let _ = i;
            }
            let hit = |e: &Element, x: f32, y: f32| match e.shape {
                Shape::Rounded { rect, .. } => {
                    x >= rect.x0 && x <= rect.x1 && y >= rect.y0 && y <= rect.y1
                }
                Shape::Polygon(points) => {
                    let corners: Vec<eframe::egui::Pos2> = points
                        .iter()
                        .map(|[px, py]| eframe::egui::pos2(*px, *py))
                        .collect();
                    crate::configurator::photo_view::inside(&corners, eframe::egui::pos2(x, y))
                }
                Shape::Circle { .. } => unreachable!(),
            };
            for gy in 0..400 {
                for gx in 0..400 {
                    let (x, y) = (gx as f32 / 400.0, gy as f32 / 400.0);
                    let n = p.elements.iter().filter(|e| hit(e, x, y)).count();
                    assert!(n <= 1, "{n} hotspots at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn embedded_photo_has_the_declared_size() {
        for p in views() {
            let img = image::load_from_memory(p.photo.bytes).unwrap();
            assert_eq!([img.width(), img.height()], p.photo.size);
        }
    }
}
