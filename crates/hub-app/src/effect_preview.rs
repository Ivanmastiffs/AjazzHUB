//! Animated preview of the on-board lighting effects, drawn on the photo by
//! the Luci page.
//!
//! The animations follow webcam recordings of the AK820 Pro at speed 3
//! (2026-12-18), with fixed and rainbow colours: shapes, colour order,
//! direction and pace. Speed 0–5 is read as slow to fast around that pace.
//! Reactive effects (they answer to key presses) stay dark until a key is
//! pressed on the keyboard; here they are shown with simulated presses.
//!
//! Pure: colour of one key at one time, no UI state.

use eframe::egui::Color32;
use eframe::egui::ecolor::Hsva;
use hub_protocol::ops::lighting::ColourMode;
use hub_protocol::ops::{Direction, LightingEffect, LightingMode};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// Centre of a key on the keyboard: 0..1 on both axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyPos {
    pub x: f32,
    pub y: f32,
}

/// Seconds between two simulated key presses (reactive effects).
const PRESS_EVERY: f32 = 0.5;
/// Presses still visible: the last few slots.
const PRESS_MEMORY: u32 = 5;

pub struct EffectPreview {
    ids: HashMap<&'static str, usize>,
    keys: Vec<KeyPos>,
    /// Keyboard width / height, so distances are round, not stretched.
    aspect: f32,
}

impl EffectPreview {
    pub fn new(keys: impl IntoIterator<Item = (&'static str, KeyPos)>, aspect: f32) -> Self {
        let mut ids = HashMap::new();
        let mut positions = Vec::new();
        for (id, pos) in keys {
            ids.insert(id, positions.len());
            positions.push(pos);
        }
        Self {
            ids,
            keys: positions,
            aspect,
        }
    }

    /// Whether the effect changes over time (the page then keeps repainting).
    pub fn animated(mode: LightingMode) -> bool {
        mode.has_speed()
    }

    /// Light of key `id` at `t` seconds, at full brightness: the colour with
    /// its alpha as intensity. `None` when the key is dark.
    pub fn light(&self, effect: &LightingEffect, id: &str, t: f32) -> Option<Color32> {
        let (intensity, hue) = self.key_sample(effect, id, t)?;
        let intensity = intensity.clamp(0.0, 1.0);
        if intensity < 0.02 {
            return None;
        }
        let color = match (effect.mode, effect.colour_mode) {
            // Multicolore and Spettro are many colours by definition.
            (LightingMode::Colourful | LightingMode::Spectrum, _) | (_, ColourMode::Rainbow) => {
                rainbow(hue)
            }
            (_, ColourMode::Fixed) => {
                let [r, g, b] = effect.color;
                Color32::from_rgb(r, g, b)
            }
        };
        Some(color.gamma_multiply(intensity))
    }

    /// Centre of key `id`.
    pub fn position(&self, id: &str) -> Option<KeyPos> {
        self.ids.get(id).map(|i| self.keys[*i])
    }

    /// (intensity, hue position) of key `id` at `t` seconds.
    pub fn key_sample(&self, effect: &LightingEffect, id: &str, t: f32) -> Option<(f32, f32)> {
        self.sample(effect, *self.ids.get(id)?, t)
    }

    /// (intensity, hue position) of key `i`; the hue is only used by the
    /// rainbow colour modes.
    fn sample(&self, e: &LightingEffect, i: usize, t: f32) -> Option<(f32, f32)> {
        use LightingMode as M;
        let k = self.keys[i];
        let rate = 0.35 + 0.25 * f32::from(e.speed.min(5));
        let tt = t * rate;
        let along = along(k, e.direction);
        let fixed = e.colour_mode == ColourMode::Fixed;
        // A moving wave: on a fixed colour it shows as brightness, on a
        // rainbow as moving colours at full brightness.
        let wave = |phase: f32| {
            let w = 0.5 + 0.5 * (TAU * phase).cos();
            if fixed { 0.12 + 0.88 * w } else { 1.0 }
        };
        // Every key fades up and down on its own, with a new colour at each
        // fade: the keyboard's glitter-like effects, `pace` fades a second.
        let twinkle = |pace: f32| {
            let cycle = tt * pace + hash01(i as u32 ^ 0x9E37);
            let fade = (PI * cycle.rem_euclid(1.0)).sin();
            let hue = hash01(i as u32 ^ (cycle.floor() as u32).wrapping_mul(0x51ED));
            (0.3 + 0.7 * fade, hue)
        };
        Some(match e.mode {
            M::Off => return None,
            // Rainbow: blue in the middle, then cyan, green, yellow, red
            // towards the left and right ends.
            M::Static => {
                let r = ((k.x - 0.5).hypot((k.y - 0.6) * 0.4) / 0.5).min(1.0);
                (1.0, 0.667 * (1.0 - r))
            }
            M::Breath => {
                let phase = tt * 0.5;
                ((PI * phase).sin().powi(2), phase.floor() * 0.17)
            }
            // One colour on every key, the hue going down: red, magenta,
            // blue, cyan... (about 6 s a turn).
            M::Spectrum => (1.0, -tt * 0.15),
            M::Scrolling => {
                let phase = along * 0.85 - tt * 0.3;
                (wave(phase), phase)
            }
            // A trail of lit keys that runs along each row in turn, rows
            // from the top down (about 1.7 s for the whole keyboard).
            M::Flowing => {
                let row = (k.y * 5.0).round();
                let x = if e.direction == Direction::Left {
                    1.0 - k.x
                } else {
                    k.x
                };
                let p = (row + x) / 6.0;
                const TRAIL: f32 = 0.22;
                let head = (tt * 0.52).rem_euclid(1.0) * (1.0 + TRAIL);
                let behind = head - p;
                let lit = if (0.0..TRAIL).contains(&behind) {
                    1.0 - 0.6 * behind / TRAIL
                } else {
                    0.0
                };
                (lit, hash01(i as u32 ^ 0x2F1A))
            }
            // Near-vertical bands moving the chosen way; the hue goes
            // down in the direction of movement.
            M::Rolling => {
                let d = along - 0.08 * k.y;
                let phase = tt * 0.5 - d * 0.6;
                (wave(phase), phase)
            }
            // A colour wheel turning anticlockwise: the hue at a key goes up.
            M::Rotating => {
                let a = ((k.y - 0.5).atan2((k.x - 0.5) * self.aspect) / TAU).rem_euclid(1.0);
                (wave(a + tt * 0.5), a + tt * 0.5)
            }
            // Rainbow rings (as wide as the keyboard) growing from the
            // centre, the hue going down outwards; one colour only ripples
            // a little.
            M::Outward => {
                let r = (k.x - 0.5).hypot(k.y - 0.5) / std::f32::consts::FRAC_1_SQRT_2;
                let phase = tt * 0.5 - r * 0.8;
                let ripple = if fixed {
                    0.8 + 0.2 * (TAU * phase).cos()
                } else {
                    1.0
                };
                (ripple, phase)
            }
            M::Pulsating | M::Falling => twinkle(2.7),
            M::Tilt => twinkle(1.4),
            M::Glittering => twinkle(0.35),
            // One colour: a dark band crossing from right to left again and
            // again. Rainbow: the colours sliding to the left.
            M::Shuttle => {
                if fixed {
                    let head = 1.0 - (tt * 1.2).rem_euclid(1.0) * 1.3 + 0.15;
                    (1.0 - 0.9 * ring(k.x, head, 0.15), 0.0)
                } else {
                    (1.0, -k.x * 0.8 - tt * 0.4)
                }
            }
            M::Colourful => (1.0, hash01(i as u32 ^ 0x51ED) + tt * 0.1),
            M::SingleOn => {
                let (glow, hue) = self.own_presses(i, t, rate);
                (glow, hue)
            }
            M::SingleOff => {
                let (glow, _) = self.own_presses(i, t, rate);
                (1.0 - glow, hash01(i as u32 ^ 0x7A11))
            }
            // The light spreads from the pressed key along its row only, to
            // both ends, then fades (checked by the user, 2026-12-18).
            M::Explode => {
                let row = (k.y * 5.0).round();
                let mut best = (0.0f32, 0.0f32);
                for (press, age, hue) in self.presses(t) {
                    let p = self.keys[press];
                    if (p.y * 5.0).round() != row {
                        continue;
                    }
                    let dx = ((k.x - p.x) * self.aspect).abs();
                    let front = age * rate * 2.0;
                    let edge = (1.0 - (dx - front) / 0.15).clamp(0.0, 1.0);
                    let fade = (1.0 - age * rate / 1.6).max(0.0);
                    let v = edge * fade;
                    if v > best.0 {
                        best = (v, hue);
                    }
                }
                best
            }
            // One ring growing from the pressed key across the whole
            // keyboard (checked by the user, 2026-12-18).
            M::Ripples => {
                let mut best = (0.0f32, 0.0f32);
                for (press, age, hue) in self.presses(t) {
                    let r = self.distance(k, self.keys[press]);
                    let age = age * rate;
                    let fade = (1.0 - age / 2.4).max(0.0);
                    let v = ring(r, age * 2.0, 0.4) * (0.4 + 0.6 * fade);
                    if v > best.0 {
                        best = (v, hue);
                    }
                }
                best
            }
            // The pressed key's column fills up and down from it, then splits in
            // two columns running left and right off the keyboard (checked
            // by the user, 2026-12-18).
            M::Launch => {
                const FILL: f32 = 0.25;
                const HALF: f32 = 0.1;
                let mut best = (0.0f32, 0.0f32);
                for (press, age, hue) in self.presses(t) {
                    let p = self.keys[press];
                    let dx = ((k.x - p.x) * self.aspect).abs();
                    let age = age * rate;
                    let v = if age < FILL {
                        let reach = age / FILL;
                        let dy = (k.y - p.y).abs();
                        if dx < HALF && dy <= reach { 1.0 } else { 0.0 }
                    } else {
                        let off = (age - FILL) * 2.5;
                        ring(dx, off, HALF * 1.5)
                    };
                    if v > best.0 {
                        best = (v, hue);
                    }
                }
                best
            }
        })
    }

    /// Light left on key `i` by its own simulated presses: (intensity, hue).
    /// On the keyboard a key stays lit while held and goes out about half a
    /// second after release (webcam, Singolo acceso, 2026-12-18); a
    /// simulated press is held for 0.3 s.
    fn own_presses(&self, i: usize, t: f32, rate: f32) -> (f32, f32) {
        const HELD: f32 = 0.3;
        self.presses(t)
            .filter(|(press, _, _)| *press == i)
            .map(|(_, age, hue)| {
                let glow = if age < HELD {
                    1.0
                } else {
                    (1.0 - (age - HELD) * rate / 0.6).max(0.0)
                };
                (glow, hue)
            })
            .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
    }

    /// Recent simulated presses: (key index, age in seconds, hue).
    fn presses(&self, t: f32) -> impl Iterator<Item = (usize, f32, f32)> + '_ {
        let n = self.keys.len().max(1);
        let slot = (t / PRESS_EVERY).floor().max(0.0) as u32;
        (0..PRESS_MEMORY).filter_map(move |back| {
            let s = slot.checked_sub(back)?;
            let key = (hash(s.wrapping_mul(2_654_435_761)) as usize) % n;
            let age = t - s as f32 * PRESS_EVERY;
            Some((key, age, hash01(s ^ 0xA5A5)))
        })
    }

    /// Distance in keyboard heights (the x axis scaled by the aspect).
    fn distance(&self, a: KeyPos, b: KeyPos) -> f32 {
        ((a.x - b.x) * self.aspect).hypot(a.y - b.y)
    }
}

/// Fully lit colour at hue position `h`.
pub fn rainbow(h: f32) -> Color32 {
    Hsva::new(h.rem_euclid(1.0), 0.85, 1.0, 1.0).into()
}

/// Position along the direction of movement, 0 where the light starts.
fn along(k: KeyPos, d: Direction) -> f32 {
    match d {
        Direction::Right => k.x,
        Direction::Left => 1.0 - k.x,
        Direction::Down => k.y,
        Direction::Up => 1.0 - k.y,
    }
}

/// Soft ring of `width` at `radius`: 1 on the ring, 0 away from it.
pub fn ring(r: f32, radius: f32, width: f32) -> f32 {
    (1.0 - (r - radius).abs() / width).max(0.0)
}

fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

pub fn hash01(x: u32) -> f32 {
    (hash(x) >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> EffectPreview {
        const IDS: [&str; 12] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
        EffectPreview::new(
            IDS.iter().enumerate().map(|(n, id)| {
                (
                    *id,
                    KeyPos {
                        x: (n % 4) as f32 / 3.0,
                        y: (n / 4) as f32 / 2.0,
                    },
                )
            }),
            2.4,
        )
    }

    fn effect(mode: LightingMode) -> LightingEffect {
        LightingEffect {
            mode,
            ..LightingEffect::default()
        }
    }

    #[test]
    fn off_is_dark_and_static_is_fully_lit() {
        let p = grid();
        for id in ["a", "f", "l"] {
            assert!(p.light(&effect(LightingMode::Off), id, 1.0).is_none());
            let lit = p.light(&effect(LightingMode::Static), id, 1.0).unwrap();
            assert_eq!(lit.a(), 255);
        }
    }

    #[test]
    fn every_effect_lights_something_and_animated_ones_change() {
        let p = grid();
        let ids = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
        for mode in LightingMode::ALL {
            if mode == LightingMode::Off {
                continue;
            }
            let e = effect(mode);
            let frame = |t: f32| -> Vec<Option<Color32>> {
                ids.iter().map(|id| p.light(&e, id, t)).collect()
            };
            let frames: Vec<_> = (0..40).map(|n| frame(n as f32 * 0.25)).collect();
            assert!(
                frames.iter().flatten().any(Option::is_some),
                "{} never lights a key",
                mode.name()
            );
            if EffectPreview::animated(mode) {
                assert!(
                    frames.windows(2).any(|w| w[0] != w[1]),
                    "{} does not move",
                    mode.name()
                );
            }
        }
    }

    #[test]
    fn unknown_keys_stay_dark() {
        assert!(
            grid()
                .light(&effect(LightingMode::Static), "missing", 0.0)
                .is_none()
        );
    }
}
