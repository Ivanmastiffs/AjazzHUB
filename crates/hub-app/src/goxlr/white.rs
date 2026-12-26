//! The drawing of the board in white. There is only a black one: this gives
//! its parts the colours of TC-Helicon's photo of the white model. There the
//! buttons have a light face with a dark symbol, instead of a lit symbol on
//! black.

use super::picture::{BUTTONS, LOGO, METER_LIGHTS, SIZE, SLOTS, meter_light};
use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use image::{Rgba, RgbaImage};

type Rgb = [f32; 3];

const FRAME: Rgb = [240.0, 236.0, 230.0];
/// The plate, at its top and at its foot.
const PLATE: [Rgb; 2] = [[226.0, 226.0, 234.0], [202.0, 202.0, 213.0]];
/// The lines between the parts, and the sides in the shade.
const SHADE: Rgb = [166.0, 163.0, 160.0];
const SLOT: Rgb = [18.0, 18.0, 20.0];
const LOGO_INK: Rgb = [133.0, 135.0, 143.0];
/// Around each light, or a white one would not show.
const RIM: Rgb = [160.0, 161.0, 171.0];
const FACE: Rgb = [243.0, 244.0, 248.0];
const SYMBOL: Rgb = [24.0, 26.0, 40.0];
/// How much of the light the face of a button takes.
const GLOW: f32 = 0.38;
/// Grey of the plate and of the frame in the black drawing.
const BLACK_PLATE: f32 = 29.0;
const BLACK_FRAME: f32 = 34.0;

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// How far `p` is outside `r`, whose corners are rounded; negative inside.
fn outside(r: Rect, round: f32, p: Pos2) -> f32 {
    let d = (p - r.center()).abs() - r.size() / 2.0 + Vec2::splat(round);
    d.max(Vec2::ZERO).length() + d.x.max(d.y).min(0.0) - round
}

/// Inside the plate: a rectangle with its corners cut.
fn on_plate(p: Pos2) -> bool {
    let [left, top] = [p.x - 45.0, p.y - 39.0];
    let [right, bottom] = [937.0 - p.x, 1196.0 - p.y];
    left > 0.0
        && top > 0.0
        && right > 0.0
        && bottom > 0.0
        && left + top > 17.0
        && right + top > 21.0
        && left + bottom > 108.0
        && right + bottom > 108.0
}

/// The parts of the black drawing, made white in place.
pub fn paint([board, lights, fader]: &mut [RgbaImage; 3]) {
    let buttons = BUTTONS.map(|r| r.shrink(4.0));
    let meters: Vec<Rect> = (0..4)
        .flat_map(|i| [0, 1].map(|side| (i, side)))
        .flat_map(|(i, side)| (0..METER_LIGHTS).map(move |n| meter_light(i, side, n)))
        .collect();
    let meters_in = meters.iter().fold(Rect::NOTHING, |all, r| all | *r);
    for (x, y, pixel) in board.enumerate_pixels_mut() {
        let p = pos2(x as f32 + 0.5, y as f32 + 0.5);
        let grey = f32::from(pixel[0]);
        let light = lights.get_pixel_mut(x, y);
        let strength = f32::from(light[3]) / 255.0;
        let plate = mix(PLATE[0], PLATE[1], p.y / SIZE.y);
        let mut colour = if let Some(r) = buttons.iter().find(|r| r.expand(4.0).contains(p)) {
            let face = r.shrink(7.0);
            if face.contains(p) {
                light[3] = ((1.0 - strength) * GLOW * 255.0) as u8;
                light.0[..3].fill(255);
                mix(FACE, SYMBOL, strength)
            } else {
                mix(RIM, plate, outside(*r, 7.0, p) - 2.0)
            }
        } else if strength > 0.0 {
            plate
        } else if SLOTS.iter().any(|r| r.contains(p)) {
            mix(SLOT, plate, (grey - 9.0) / (BLACK_PLATE - 9.0))
        } else if LOGO.contains(p) || grey > 45.0 {
            mix(plate, LOGO_INK, (grey - 32.0) / 190.0)
        } else if on_plate(p) {
            mix(SHADE, plate, grey / BLACK_PLATE)
        } else {
            mix(SHADE, FRAME, grey / BLACK_FRAME)
        };
        if meters_in.expand(2.0).contains(p) {
            let near = meters.iter().map(|r| outside(*r, 1.0, p));
            let away = near.fold(f32::MAX, f32::min);
            colour = mix(RIM, colour, away - 0.8);
        }
        let [red, green, blue] = colour.map(|c| c.round() as u8);
        *pixel = Rgba([red, green, blue, pixel[3]]);
    }

    let size = vec2(fader.width() as f32, fader.height() as f32);
    let body = Rect::from_min_size(Pos2::ZERO, size).shrink(1.0);
    for (x, y, pixel) in fader.enumerate_pixels_mut() {
        // What is left of the plate at its corners goes away.
        let away = outside(body, 6.0, pos2(x as f32 + 0.5, y as f32 + 0.5));
        let alpha = (0.5 - away).clamp(0.0, 1.0);
        // Silver, as on the photo.
        let grey = (62.0 + f32::from(pixel[0]) * 1.02).min(255.0) as u8;
        *pixel = Rgba([grey, grey, grey.saturating_add(3), (alpha * 255.0) as u8]);
    }
}
