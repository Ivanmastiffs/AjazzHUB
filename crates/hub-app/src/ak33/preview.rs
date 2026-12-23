//! Animated preview of the AK33 RGB's effects on the photo.
//!
//! HYPOTHESIS, all of it: the movements are drawn from the names of the
//! effects and the controls the original gives them. They were not compared
//! with the keyboard, and the original has no animation to copy. The colours,
//! the brightness and which controls count are the keyboard's own.
//!
//! Pure: colour of one key at one time, no UI state.

use crate::configurator::ak33_rgb::PROFILE;
use crate::effect_preview::{EffectPreview, KeyPos, hash01, rainbow, ring};
use crate::lighting::led_light;
use eframe::egui::Color32;
use hub_protocol::ak33::{Config, Direction, Effect};
use hub_protocol::ops::lighting::ColourMode;
use hub_protocol::ops::{self, LightingEffect, LightingMode, Rgb};

/// Speed of the effects that have no speed control.
const FIXED_SPEED: u8 = 3;

pub struct Preview {
    keys: EffectPreview,
}

impl Default for Preview {
    /// Key centres from the first row and column (0) to the last (1), so the
    /// six rows are a fifth apart, as the effects that follow rows expect.
    fn default() -> Self {
        let photo = &PROFILE.photo;
        let centres: Vec<_> = PROFILE
            .elements
            .iter()
            .map(|e| {
                let b = e.shape.bounds(photo.aspect());
                (e.id, (b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
            })
            .collect();
        let range = |v: fn(&(&str, f32, f32)) -> f32| {
            let (min, max) = centres
                .iter()
                .map(v)
                .fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
            (min, max - min)
        };
        let (x0, width) = range(|c| c.1);
        let (y0, height) = range(|c| c.2);
        let keys = centres.iter().map(|(id, x, y)| {
            let pos = KeyPos {
                x: (x - x0) / width,
                y: (y - y0) / height,
            };
            (*id, pos)
        });
        Self {
            keys: EffectPreview::new(keys, photo.crop_aspect()),
        }
    }
}

/// How an effect is drawn.
enum Motion {
    /// As this effect of the other keyboard.
    Like(LightingMode),
    /// With a drawing of its own, below.
    Own,
}

/// `None` for the effects that stand still.
fn motion(e: Effect) -> Option<Motion> {
    use LightingMode as M;
    use Motion::{Like, Own};
    Some(match e {
        Effect::Drift | Effect::Passion => Like(M::Rolling),
        Effect::Breathing => Like(M::Breath),
        Effect::Footprints => Like(M::SingleOn),
        Effect::Ripples => Like(M::Ripples),
        Effect::Rush => Like(M::Explode),
        Effect::Snow => Like(M::Glittering),
        Effect::Blossom => Like(M::Pulsating),
        Effect::Wings => Like(M::Outward),
        Effect::Clouds
        | Effect::Winding
        | Effect::Judgement
        | Effect::Meteors
        | Effect::BuildUp
        | Effect::Digital
        | Effect::SideToSide => Own,
        Effect::Static | Effect::Unity | Effect::Off | Effect::PerKey => return None,
    })
}

impl Preview {
    /// Whether the effect moves (the page then keeps repainting).
    pub fn animated(e: Effect) -> bool {
        motion(e).is_some()
    }

    /// Light of key `id` at `t` seconds, at full brightness. `None` when the
    /// key is dark or the effect stands still.
    pub fn light(&self, c: &Config, id: &str, t: f32) -> Option<Color32> {
        let effect = c.effect()?;
        let fixed = effect.has_colour() && !(effect.has_multicolour() && c.multicolour());
        let speed = if effect.has_speed() {
            c.speed()
        } else {
            FIXED_SPEED
        };
        let reversed = effect.has_direction() && c.direction() == Direction::Second;
        let (intensity, hue) = match motion(effect)? {
            Motion::Like(mode) => {
                let like = LightingEffect {
                    mode,
                    color: c.colour(),
                    colour_mode: if fixed {
                        ColourMode::Fixed
                    } else {
                        ColourMode::Rainbow
                    },
                    brightness: c.brightness(),
                    speed,
                    direction: if reversed {
                        ops::Direction::Left
                    } else {
                        ops::Direction::Right
                    },
                };
                self.keys.key_sample(&like, id, t)?
            }
            Motion::Own => {
                // The same pace as the other keyboard's effects.
                let tt = t * (0.35 + 0.25 * f32::from(speed));
                let k = self.keys.position(id)?;
                own(effect, k.x, k.y, tt, reversed, fixed)?
            }
        };
        let intensity = intensity.clamp(0.0, 1.0);
        if intensity < 0.02 {
            return None;
        }
        let colour = if fixed {
            let [r, g, b] = c.colour();
            led_light(Rgb(r, g, b))?
        } else {
            rainbow(hue)
        };
        Some(colour.gamma_multiply(intensity))
    }
}

/// (intensity, hue position) of the key at `x`, `y` (0..1).
fn own(e: Effect, x: f32, y: f32, tt: f32, reversed: bool, fixed: bool) -> Option<(f32, f32)> {
    let row = (y * 5.0).round();
    let along = if reversed { 1.0 - x } else { x };
    // There and back between 0 and 1.
    let swing = |phase: f32| 1.0 - (2.0 * phase.rem_euclid(1.0) - 1.0).abs();
    // Lit at `behind` 0, dark `length` further back.
    let trail = |behind: f32, length: f32| {
        if (0.0..length).contains(&behind) {
            1.0 - behind / length
        } else {
            0.0
        }
    };
    Some(match e {
        // Soft patches drifting across.
        Effect::Clouds => {
            let a = (std::f32::consts::TAU * (along * 0.9 - tt * 0.25)).sin();
            let b = (std::f32::consts::TAU * (y * 0.7 + x * 0.4 + tt * 0.13)).sin();
            let v = (a + b) / 4.0 + 0.5;
            (if fixed { 0.15 + 0.85 * v } else { 1.0 }, v * 0.8)
        }
        // A trail that winds along the rows, back and forth, from the top.
        Effect::Winding => {
            const TRAIL: f32 = 0.3;
            let across = if row as i32 % 2 == 0 { x } else { 1.0 - x };
            let p = (row + across) / 6.0;
            let p = if reversed { 1.0 - p } else { p };
            let head = (tt * 0.3).rem_euclid(1.0) * (1.0 + TRAIL);
            (trail(head - p, TRAIL), p)
        }
        // A beam sweeping from one side to the other.
        Effect::Judgement => (ring(x, swing(tt * 0.3), 0.25), tt * 0.15),
        // Slanted streaks falling, each time from another place.
        Effect::Meteors => {
            const COUNT: u32 = 5;
            let slant = if reversed { -0.3 } else { 0.3 };
            (0..COUNT)
                .map(|n| {
                    let phase = tt * 0.6 + n as f32 / COUNT as f32;
                    let seed = (phase.floor() as u32).wrapping_mul(0x51ED) ^ n;
                    let centre = hash01(seed) + slant * (y - 0.5);
                    let width = (1.6 - (x - centre).abs() / 0.05).clamp(0.0, 1.0);
                    let head = phase.rem_euclid(1.0) * 1.6;
                    (width * trail(head - y, 0.6), hash01(seed ^ 0xA5A5))
                })
                .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
        }
        // Columns that light up one after the other and stay lit, then all
        // go out together.
        Effect::BuildUp => {
            let phase = (tt * 0.25).rem_euclid(1.0);
            let filled = ((phase * 1.4 - x) / 0.08).clamp(0.0, 1.0);
            let out = ((1.0 - phase) / 0.1).min(1.0);
            (filled * out, x * 0.8)
        }
        // Falling drops, each column at its own pace.
        Effect::Digital => {
            let column = (x * 15.0).round() as u32;
            let pace = 0.5 + 0.6 * hash01(column ^ 0x9E37);
            let head = (tt * pace + hash01(column ^ 0x2F1A)).rem_euclid(1.0) * 1.7;
            (trail(head - y, 0.7), hash01(column ^ 0x7A11))
        }
        // Two lights that meet in the middle and part again.
        Effect::SideToSide => (ring((x - 0.5).abs() * 2.0, swing(tt * 0.4), 0.35), 0.0),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_protocol::ak33::CONFIG_LEN;

    fn config(e: Effect) -> Config {
        let mut c = Config::from_bytes(&[0; CONFIG_LEN]).unwrap();
        c.reset_lighting();
        c.set_effect(e);
        c
    }

    fn frames(p: &Preview, c: &Config) -> Vec<Vec<Option<Color32>>> {
        (0..60)
            .map(|n| {
                PROFILE
                    .elements
                    .iter()
                    .map(|e| p.light(c, e.id, n as f32 * 0.1))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn every_moving_effect_lights_keys_and_moves() {
        let p = Preview::default();
        for e in Effect::ALL.into_iter().filter(|e| Preview::animated(*e)) {
            for multicolour in [false, true] {
                let mut c = config(e);
                c.set_multicolour(multicolour);
                c.set_colour([0, 0xFF, 0]);
                let f = frames(&p, &c);
                assert!(f.iter().flatten().any(Option::is_some), "{e:?} is dark");
                assert!(f.windows(2).any(|w| w[0] != w[1]), "{e:?} stands still");
            }
        }
    }

    #[test]
    fn the_direction_changes_the_effects_that_have_it() {
        let p = Preview::default();
        for e in Effect::ALL.into_iter().filter(|e| Preview::animated(*e)) {
            let first = config(e);
            let mut second = first;
            second.set_direction(Direction::Second);
            assert_eq!(
                frames(&p, &first) != frames(&p, &second),
                e.has_direction(),
                "{e:?}"
            );
        }
    }

    #[test]
    fn the_keys_are_on_six_rows() {
        let p = Preview::default();
        let mut rows = [0; 6];
        for e in &PROFILE.elements {
            let y = p.keys.position(e.id).unwrap().y * 5.0;
            assert!((y - y.round()).abs() < 0.2, "{} at {y}", e.id);
            rows[y.round() as usize] += 1;
        }
        assert!(rows.iter().all(|n| *n >= 8), "{rows:?}");
    }

    #[test]
    fn still_effects_have_no_movement() {
        let p = Preview::default();
        for e in [Effect::Static, Effect::Unity, Effect::Off, Effect::PerKey] {
            assert!(!Preview::animated(e));
            assert!(frames(&p, &config(e)).iter().flatten().all(Option::is_none));
        }
    }
}
