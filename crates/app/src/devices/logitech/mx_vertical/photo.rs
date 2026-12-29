//! The two pictures of the mouse, from above and from the thumb's side, and
//! where its buttons are, traced on them enlarged (2026-12-29). Coordinates
//! are pixels of the pictures.

use super::model::Button;
use crate::configurator::profile::{
    DeviceProfile, Element, ElementKind, NormRect, PhotoAsset, Shape, norm_points,
};
use device::Model;
use std::sync::LazyLock;

const SIZE: [u32; 2] = [675, 960];
const SIDE_SIZE: [u32; 2] = [600, 400];

/// The wheel in its slot.
#[rustfmt::skip]
const MIDDLE: [[f32; 2]; 22] = norm_points(SIZE, [
    [472.0, 94.0], [482.0, 100.0], [489.0, 110.0], [494.0, 125.0],
    [502.0, 145.0], [508.0, 160.0], [510.0, 180.0], [509.0, 200.0],
    [505.0, 220.0], [502.0, 240.0], [499.0, 255.0], [493.0, 264.0],
    [484.0, 267.0], [476.0, 261.0], [468.0, 248.0], [463.0, 230.0],
    [461.0, 200.0], [459.0, 160.0], [457.0, 130.0], [457.0, 112.0],
    [461.0, 100.0], [466.0, 95.0],
]);

/// On the metal, under the wheel.
#[rustfmt::skip]
const TOP: [[f32; 2]; 50] = norm_points(SIZE, [
    [261.6, 469.0], [262.2, 465.7], [263.0, 460.9], [264.4, 456.4],
    [266.4, 452.5], [268.8, 448.7], [271.6, 445.4], [274.7, 442.6],
    [278.2, 440.3], [282.0, 438.4], [286.2, 437.1], [290.6, 436.2],
    [295.0, 435.8], [299.1, 435.9], [303.2, 436.4], [307.0, 437.4],
    [310.6, 439.0], [314.1, 441.2], [317.0, 443.6], [319.4, 446.3],
    [321.3, 449.4], [322.8, 452.6], [323.8, 456.3], [324.4, 460.3],
    [324.8, 463.0], [324.8, 533.0], [324.3, 535.6], [323.4, 539.4],
    [322.2, 543.0], [320.5, 546.1], [318.5, 549.2], [316.0, 552.0],
    [313.0, 554.7], [309.6, 557.3], [306.0, 559.4], [302.1, 561.1],
    [298.0, 562.4], [294.0, 563.2], [290.2, 563.5], [286.6, 563.2],
    [283.0, 562.4], [279.4, 561.0], [275.9, 559.0], [272.6, 556.6],
    [269.6, 553.8], [266.8, 550.7], [264.6, 547.4], [263.1, 543.6],
    [262.2, 539.7], [261.6, 537.0],
]);

/// Towards the wheel.
#[rustfmt::skip]
const FORWARD: [[f32; 2]; 26] = norm_points(SIDE_SIZE, [
    [345.9, 95.1], [347.0, 102.2], [348.3, 108.3], [349.2, 112.7],
    [322.2, 127.1], [321.5, 126.9], [320.4, 126.5], [319.4, 125.9],
    [318.7, 125.0], [318.0, 123.9], [317.4, 122.8], [317.0, 121.6],
    [316.7, 120.3], [316.4, 118.9], [316.3, 117.4], [316.2, 115.9],
    [316.2, 114.4], [316.4, 113.2], [316.6, 112.1], [317.0, 111.1],
    [317.5, 110.2], [318.2, 109.3], [318.9, 108.6], [319.9, 107.9],
    [320.9, 107.4], [321.7, 107.0],
]);

/// Behind it.
#[rustfmt::skip]
const BACK: [[f32; 2]; 26] = norm_points(SIDE_SIZE, [
    [349.9, 93.3], [372.2, 80.7], [373.2, 80.7], [374.5, 80.9],
    [375.8, 81.3], [376.8, 82.2], [377.6, 83.3], [378.3, 84.4],
    [378.9, 85.7], [379.3, 87.0], [379.6, 88.3], [379.6, 89.8],
    [379.6, 91.3], [379.3, 92.8], [379.0, 94.1], [378.4, 95.3],
    [377.8, 96.4], [377.0, 97.4], [376.2, 98.4], [375.2, 99.2],
    [374.0, 100.2], [372.6, 101.0], [371.7, 101.7], [352.6, 111.6],
    [351.4, 104.4], [350.6, 98.9],
]);

/// Logitech's pictures (see NOTICE), already without a background.
pub static PHOTO: PhotoAsset = PhotoAsset {
    id: "mx-vertical",
    file_name: "front.png",
    bytes: include_bytes!("../../../../assets/logitech/mx-vertical/front.png"),
    size: SIZE,
    body_radius: None,
    crop: NormRect {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
    },
    colors: &[],
};

fn button_at(button: Button, name: &'static str, points: &'static [[f32; 2]]) -> Element {
    Element {
        id: button.id(),
        name,
        kind: ElementKind::Button,
        shape: Shape::Polygon(points),
    }
}

static ABOVE: LazyLock<DeviceProfile> = LazyLock::new(|| DeviceProfile {
    model: Model::MxVertical,
    name: Model::MxVertical.name(),
    variant: "",
    photo: PHOTO,
    elements: vec![
        button_at(Button::Middle, "Rotella", &MIDDLE),
        button_at(Button::Top, "Pulsante superiore", &TOP),
    ],
});

static SIDE: LazyLock<DeviceProfile> = LazyLock::new(|| DeviceProfile {
    model: Model::MxVertical,
    name: Model::MxVertical.name(),
    variant: "",
    photo: PhotoAsset {
        id: "mx-vertical-side",
        file_name: "side.png",
        bytes: include_bytes!("../../../../assets/logitech/mx-vertical/side.png"),
        size: SIDE_SIZE,
        body_radius: None,
        crop: NormRect::from_px(SIDE_SIZE, 43.0, 0.0, 557.0, 400.0),
        colors: &[],
    },
    elements: vec![
        button_at(Button::Forward, "Avanti", &FORWARD),
        button_at(Button::Back, "Indietro", &BACK),
    ],
});

/// Both views: from above, then from the thumb's side.
pub fn views() -> [&'static DeviceProfile; 2] {
    [&ABOVE, &SIDE]
}

/// Where a button is: the view it is on, and its place there.
pub fn element(button: Button) -> Option<(&'static DeviceProfile, &'static Element)> {
    views()
        .into_iter()
        .find_map(|v| v.element(button.id()).map(|e| (v, e)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::configurator::photo_view::inside;
    use eframe::egui::pos2;

    #[test]
    fn every_button_is_on_one_view() {
        for button in Button::ALL {
            let all = views().into_iter().flat_map(|v| &v.elements);
            assert_eq!(all.filter(|e| e.id == button.id()).count(), 1);
            assert!(element(button).is_some());
        }
    }

    #[test]
    fn the_buttons_are_on_the_mouse_and_apart() {
        for view in views() {
            let corners = |e: &Element| match e.shape {
                Shape::Polygon(points) => points.iter().map(|[x, y]| pos2(*x, *y)).collect(),
                _ => Vec::new(),
            };
            for e in &view.elements {
                let bounds = e.shape.bounds(view.photo.aspect());
                assert!(view.photo.crop.contains(&bounds), "{}", e.id);
            }
            for i in 0..160_000 {
                let at = pos2((i % 400) as f32 / 400.0, (i / 400) as f32 / 400.0);
                let hit = view.elements.iter().filter(|e| inside(&corners(e), at));
                assert!(hit.count() <= 1);
            }
        }
    }

    /// The pictures are as large as told, and the crop holds all the mouse.
    #[test]
    fn the_crop_is_the_mouse() {
        for view in views() {
            let photo = &view.photo;
            let image = image::load_from_memory(photo.bytes).unwrap().to_rgba8();
            assert_eq!([image.width(), image.height()], photo.size);
            let [w, h] = photo.size.map(|v| v as f32);
            let c = photo.crop;
            let mut found = [f32::MAX, f32::MAX, 0.0, 0.0];
            for (x, y, p) in image.enumerate_pixels() {
                if p[3] > 0 {
                    let (x, y) = (x as f32, y as f32);
                    found[0] = found[0].min(x);
                    found[1] = found[1].min(y);
                    found[2] = found[2].max(x + 1.0);
                    found[3] = found[3].max(y + 1.0);
                }
            }
            let want = [c.x0 * w, c.y0 * h, c.x1 * w, c.y1 * h];
            for (found, want) in found.iter().zip(want) {
                assert!((found - want).abs() < 0.5, "{found} {want}");
            }
        }
    }
}
