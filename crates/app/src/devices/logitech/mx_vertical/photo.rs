//! The two pictures of the mouse, from above and from the thumb's side, and
//! where its buttons are, measured on them in pixels.

use super::model::Button;
use crate::configurator::photo_view::{self, Cutout};
use crate::configurator::profile::{NormRect, PhotoAsset};
use eframe::egui::{self, Pos2, Rect, Vec2, vec2};
use i18n::tr;

const WHOLE: NormRect = NormRect {
    x0: 0.0,
    y0: 0.0,
    x1: 1.0,
    y1: 1.0,
};

/// Logitech's pictures (see NOTICE), already without a background.
pub static PHOTO: PhotoAsset = PhotoAsset {
    id: "mx-vertical",
    file_name: "front.png",
    bytes: include_bytes!("../../../../assets/logitech/mx-vertical/front.png"),
    size: [675, 960],
    body_radius: None,
    crop: WHOLE,
    colors: &[],
};

static THUMB: PhotoAsset = PhotoAsset {
    id: "mx-vertical-side",
    file_name: "side.png",
    bytes: include_bytes!("../../../../assets/logitech/mx-vertical/side.png"),
    size: [600, 400],
    body_radius: None,
    crop: WHOLE,
    colors: &[],
};

pub fn picture(ctx: &egui::Context) -> Option<Cutout> {
    Side::Above.picture(ctx)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    #[default]
    Above,
    Thumb,
}

/// A button on a picture: a line as thick as twice `r`, with round ends.
pub struct Spot {
    pub button: Button,
    from: [f32; 2],
    to: [f32; 2],
    r: f32,
    /// Where its label is: the middle of the side of the label nearest to
    /// the button, and whether that is its left one.
    pub label: ([f32; 2], bool),
}

const ABOVE: [Spot; 2] = [
    Spot {
        button: Button::Middle,
        from: [487.0, 130.0],
        to: [490.0, 230.0],
        r: 29.0,
        label: ([706.0, 180.0], true),
    },
    Spot {
        button: Button::Top,
        from: [293.0, 468.0],
        to: [293.0, 532.0],
        r: 34.0,
        label: ([-31.0, 500.0], false),
    },
];

const SIDE: [Spot; 2] = [
    Spot {
        button: Button::Forward,
        from: [324.0, 117.0],
        to: [340.0, 109.0],
        r: 13.0,
        label: ([170.0, 60.0], false),
    },
    Spot {
        button: Button::Back,
        from: [355.0, 100.0],
        to: [366.0, 92.0],
        r: 13.0,
        label: ([430.0, 60.0], true),
    },
];

impl Side {
    pub fn of(button: Button) -> Self {
        match button {
            Button::Middle | Button::Top => Self::Above,
            Button::Back | Button::Forward => Self::Thumb,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Above => tr("Dall'alto", "From above"),
            Self::Thumb => tr("Lato pollice", "Thumb side"),
        }
    }

    pub fn spots(self) -> &'static [Spot] {
        match self {
            Self::Above => &ABOVE,
            Self::Thumb => &SIDE,
        }
    }

    fn photo(self) -> &'static PhotoAsset {
        match self {
            Self::Above => &PHOTO,
            Self::Thumb => &THUMB,
        }
    }

    pub fn picture(self, ctx: &egui::Context) -> Option<Cutout> {
        let photo = self.photo();
        photo_view::transparent_texture(ctx, photo.id, photo.bytes)
    }

    /// The picture as large as it fits, with room beside it for the labels.
    pub fn fit(self, area: Rect) -> Rect {
        let [w, h] = self.photo().size.map(|v| v as f32);
        let share = match self {
            Self::Above => 0.44,
            Self::Thumb => 0.8,
        };
        let scale = (area.width() * share / w).min(area.height() * 0.94 / h);
        Rect::from_center_size(area.center(), vec2(w, h) * scale)
    }

    /// A point of the picture drawn in `rect`.
    pub fn point(self, rect: Rect, [x, y]: [f32; 2]) -> Pos2 {
        rect.min + vec2(x, y) * (rect.width() / self.photo().size[0] as f32)
    }
}

impl Spot {
    fn ends(&self, side: Side, rect: Rect) -> (Pos2, Pos2, f32) {
        let scale = rect.width() / side.photo().size[0] as f32;
        let (a, b) = (side.point(rect, self.from), side.point(rect, self.to));
        (a, b, self.r * scale)
    }

    pub fn hit(&self, side: Side, rect: Rect, at: Pos2) -> bool {
        let (a, b, r) = self.ends(side, rect);
        let along = b - a;
        let t = ((at - a).dot(along) / along.length_sq().max(1e-3)).clamp(0.0, 1.0);
        at.distance(a + along * t) <= r + 3.0
    }

    pub fn middle(&self, side: Side, rect: Rect) -> Pos2 {
        let (a, b, _) = self.ends(side, rect);
        a + (b - a) / 2.0
    }

    /// Its outline.
    pub fn outline(&self, side: Side, rect: Rect) -> Vec<Pos2> {
        let (a, b, r) = self.ends(side, rect);
        let start = (b - a).angle() + std::f32::consts::FRAC_PI_2;
        const HALF: usize = 16;
        let round = |centre: Pos2, from: f32| {
            (0..=HALF).map(move |i| {
                let turn = from + std::f32::consts::PI * i as f32 / HALF as f32;
                centre + Vec2::angled(turn) * r
            })
        };
        round(a, start)
            .chain(round(b, start + std::f32::consts::PI))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn every_button_is_on_its_picture_once() {
        for button in Button::ALL {
            let side = Side::of(button);
            let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(300.0, 400.0));
            let spots: Vec<_> = side.spots().iter().filter(|s| s.button == button).collect();
            assert_eq!(spots.len(), 1);
            let middle = spots[0].middle(side, rect);
            assert!(rect.contains(middle) && spots[0].hit(side, rect, middle));
            for other in side.spots().iter().filter(|s| s.button != button) {
                assert!(!other.hit(side, rect, middle));
            }
        }
    }

    #[test]
    fn the_pictures_are_as_large_as_told() {
        for photo in [&PHOTO, &THUMB] {
            let image = image::load_from_memory(photo.bytes).unwrap();
            assert_eq!([image.width(), image.height()], photo.size);
        }
    }
}
