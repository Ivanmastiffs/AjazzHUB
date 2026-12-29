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
const TOP: [[f32; 2]; 18] = norm_points(SIZE, [
    [261.0, 465.5], [263.4, 453.4], [270.2, 443.2], [280.4, 436.4],
    [292.5, 434.0], [304.6, 436.4], [314.8, 443.2], [321.6, 453.4],
    [324.0, 465.5], [324.0, 533.0], [321.6, 545.1], [314.8, 555.3],
    [304.6, 562.1], [292.5, 564.5], [280.4, 562.1], [270.2, 555.3],
    [263.4, 545.1], [261.0, 533.0],
]);

/// Towards the wheel.
#[rustfmt::skip]
const FORWARD: [[f32; 2]; 12] = norm_points(SIDE_SIZE, [
    [318.0, 108.5], [325.0, 105.5], [335.0, 100.0], [345.0, 94.5],
    [346.0, 100.0], [348.0, 112.0], [340.0, 117.0], [330.0, 122.0],
    [320.0, 127.5], [317.5, 123.0], [316.0, 117.0], [316.0, 112.0],
]);

/// Behind it.
#[rustfmt::skip]
const BACK: [[f32; 2]; 11] = norm_points(SIDE_SIZE, [
    [350.0, 91.5], [360.0, 86.5], [372.0, 80.0], [376.0, 81.0],
    [379.0, 86.0], [379.0, 93.0], [376.0, 98.0], [370.0, 101.5],
    [360.0, 106.5], [352.0, 110.5], [350.5, 100.0],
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
