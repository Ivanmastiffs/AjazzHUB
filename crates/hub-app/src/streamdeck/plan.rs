//! Where the keys are on the picture of each model, and that picture: a
//! photo for the Mini, for the others a plain plate with the places of their
//! keys, which does not pretend to be one.

use crate::configurator::photo_view::{self, Cutout};
use crate::configurator::profile::{NormRect, PhotoAsset};
use eframe::egui::{self, Rect, Vec2, pos2, vec2};
use hub_device::streamdeck::{Dial, KINDS, Kind, Slot};
use image::{Rgba, RgbaImage};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

const PHOTO_PNG: &[u8] = include_bytes!("../../assets/streamdeck/streamdeck-mini-photo.png");

/// The middle of each key on the photo of the Mini, in its pixels.
const KEY_AT: [[f32; 2]; 6] = [
    [334.0, 266.0],
    [607.0, 266.0],
    [876.0, 267.0],
    [334.0, 515.0],
    [607.5, 515.0],
    [880.0, 518.0],
];
/// What a key shows, inside its glass: the photo is taken a little from
/// below, which makes it lower.
const KEY_SIZE: Vec2 = vec2(188.0, 173.0);

const PLATE: [u8; 3] = [38, 39, 43];
const HOLLOW: [u8; 3] = [14, 14, 16];

pub struct Plan {
    pub photo: PhotoAsset,
    /// The place of each slot, in the pixels of the photo.
    pub spots: Vec<Rect>,
}

impl Plan {
    pub fn size(&self) -> Vec2 {
        Vec2::from(self.photo.size.map(|v| v as f32))
    }
}

static PLANS: LazyLock<Vec<Plan>> = LazyLock::new(|| KINDS.iter().map(plan).collect());
/// The model there is, by its place in the list.
static NOW: AtomicUsize = AtomicUsize::new(0);

fn plan(kind: &'static Kind) -> Plan {
    let mini = kind.id == "mini";
    let (size, spots) = if mini {
        let spot = |[x, y]: [f32; 2]| Rect::from_center_size(pos2(x, y), KEY_SIZE);
        ([1208, 848], KEY_AT.map(spot).to_vec())
    } else {
        plain(kind)
    };
    let photo = PhotoAsset {
        id: kind.id,
        file_name: if mini {
            "streamdeck-mini-photo.png"
        } else {
            ""
        },
        bytes: if mini { PHOTO_PNG } else { &[] },
        size,
        body_radius: None,
        crop: NormRect {
            x0: 0.0,
            y0: 0.0,
            x1: 1.0,
            y1: 1.0,
        },
        colors: &[],
    };
    Plan { photo, spots }
}

fn plain(kind: &Kind) -> ([u32; 2], Vec<Rect>) {
    const EDGE: f32 = 48.0;
    const KEY: f32 = 124.0;
    const STEP: f32 = 150.0;
    let across = |n: usize| n as f32 * STEP - (STEP - KEY);
    let width = across(kind.columns) + 2.0 * EDGE;
    let below = EDGE + across(kind.rows);
    // The room of a dial: its press in the middle, its turns beside it.
    let cell = (width - EDGE) / kind.dials.max(1) as f32;
    let whole = cell.min(260.0);
    let spot = |slot: usize| match kind.slot(slot) {
        Slot::Key(column, row) => {
            let at = pos2(EDGE, EDGE) + vec2(column as f32, row as f32) * STEP;
            Rect::from_min_size(at, Vec2::splat(KEY))
        }
        Slot::Dial(dial, part) => {
            let middle = pos2(
                EDGE / 2.0 + cell * (dial as f32 + 0.5),
                below + 24.0 + whole * 0.2,
            );
            let (aside, side) = match part {
                Dial::Left => (-0.33, 0.24),
                Dial::Press => (0.0, 0.34),
                Dial::Right => (0.33, 0.24),
            };
            let at = middle + vec2(aside * whole, 0.0);
            Rect::from_center_size(at, Vec2::splat(side * whole))
        }
        Slot::Sensor(i) => {
            let x = if i == 0 {
                EDGE + 40.0
            } else {
                width - EDGE - 40.0
            };
            Rect::from_center_size(pos2(x, below + 60.0), Vec2::splat(72.0))
        }
    };
    let spots: Vec<Rect> = (0..kind.slots()).map(spot).collect();
    let bottom = spots.iter().map(|r| r.bottom()).fold(0.0, f32::max);
    ([width as u32, (bottom + EDGE) as u32], spots)
}

pub fn of(kind: &Kind) -> &'static Plan {
    let at = KINDS.iter().position(|k| k == kind);
    &PLANS[at.unwrap_or(0)]
}

/// This is the model there is.
pub fn set(kind: &Kind) {
    if let Some(at) = KINDS.iter().position(|k| k == kind) {
        NOW.store(at, Ordering::Relaxed);
    }
}

pub fn now() -> &'static Kind {
    &KINDS[NOW.load(Ordering::Relaxed)]
}

/// The picture of a model, with nothing on its keys.
pub fn picture(ctx: &egui::Context, kind: &'static Kind) -> Option<Cutout> {
    if kind.id == "mini" {
        return photo_view::transparent_texture(ctx, "streamdeck-mini", PHOTO_PNG);
    }
    let id = egui::Id::unique(("deck-plate", kind.id));
    if let Some(kept) = ctx.data(|d| d.get_temp::<Cutout>(id)) {
        return Some(kept);
    }
    let made = Cutout {
        texture: photo_view::mipmapped(ctx, kind.id, &plate(kind)),
        origin: [0, 0],
    };
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    Some(made)
}

fn plate(kind: &Kind) -> RgbaImage {
    let plan = of(kind);
    let [w, h] = plan.photo.size;
    let mut out = RgbaImage::new(w, h);
    let whole = Rect::from_min_size(pos2(0.0, 0.0), plan.size());
    fill(&mut out, whole, 40.0, PLATE);
    if kind.bar.is_some() {
        let [left, right] = [0, 1].map(|i| plan.spots[kind.keys() + i]);
        let bar = Rect::from_min_max(left.right_top(), right.left_bottom());
        fill(&mut out, bar.shrink2(vec2(24.0, 0.0)), 14.0, HOLLOW);
    }
    for (slot, spot) in plan.spots.iter().enumerate() {
        let part = match kind.slot(slot) {
            Slot::Dial(_, Dial::Press) => 0.5,
            _ => 0.15,
        };
        fill(&mut out, *spot, spot.width() * part, HOLLOW);
    }
    out
}

/// A rectangle with round corners.
fn fill(out: &mut RgbaImage, rect: Rect, radius: f32, [r, g, b]: [u8; 3]) {
    let inner = rect.shrink(radius);
    for y in rect.top() as u32..(rect.bottom().ceil() as u32).min(out.height()) {
        for x in rect.left() as u32..(rect.right().ceil() as u32).min(out.width()) {
            let at = pos2(x as f32 + 0.5, y as f32 + 0.5);
            let far = (at - inner.clamp(at)).length() - radius;
            let cover = (0.5 - far).clamp(0.0, 1.0);
            let old = out.get_pixel_mut(x, y);
            if old[3] == 0 {
                *old = Rgba([r, g, b, (cover * 255.0) as u8]);
            } else {
                for (old, new) in old.0.iter_mut().zip([r, g, b]) {
                    *old = (f32::from(*old) * (1.0 - cover) + f32::from(new) * cover) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slot_has_a_place_of_its_own() {
        for kind in &KINDS {
            let plan = of(kind);
            let whole = Rect::from_min_size(pos2(0.0, 0.0), plan.size());
            assert_eq!(plan.spots.len(), kind.slots(), "{}", kind.name);
            for (a, one) in plan.spots.iter().enumerate() {
                assert!(whole.contains_rect(*one), "{} {a}", kind.name);
                for two in &plan.spots[a + 1..] {
                    assert!(!one.intersects(*two), "{} {a}", kind.name);
                }
            }
            // The icons lie flat on it: it must not swell under them.
            assert_eq!(plan.photo.body(), crate::tilt::Body::Slab);
        }
    }

    #[test]
    fn a_plate_is_solid_with_round_corners() {
        let xl = Kind::with_id("xl").unwrap();
        let image = plate(xl);
        assert_eq!(image.get_pixel(0, 0)[3], 0);
        assert_eq!(image.get_pixel(20, 300).0, [38, 39, 43, 255]);
        let key = of(xl).spots[31].center();
        let on_key = image.get_pixel(key.x as u32, key.y as u32);
        assert_eq!(on_key.0, [14, 14, 16, 255]);
    }
}
