//! Animated preview of the AK33 RGB's effects on the photo.
//!
//! The animations follow two webcam recordings of the keyboard (2026-12-25):
//! every effect at speed 3 with many colours, then with one colour, reversed,
//! and at speeds 0 and 5. Shapes, colour order, direction and pace come from
//! them. The effects that answer to key presses stay dark until a key is
//! pressed on the keyboard; here they are shown with simulated presses.
//!
//! HYPOTHESIS, not recorded: the paces at the speeds in between (only
//! [`Effect::Drift`] was recorded at all six), one colour at another speed or
//! reversed.
//!
//! Pure: colour of one key at one time, no UI state.

use crate::configurator::ak33_rgb::PROFILE;
use crate::effect_preview::{hash01, rainbow};
use crate::lighting::led_light;
use eframe::egui::Color32;
use hub_protocol::ak33::{Config, Direction, Effect, LEVEL_MAX};
use hub_protocol::ops::Rgb;
use std::collections::HashMap;
use std::f32::consts::TAU;

/// Width of the keyboard in keys, between the centres of the first and the
/// last column.
const KEYS_ACROSS: f32 = 14.0;
/// Seconds between two simulated key presses.
const PRESS_EVERY: f32 = 1.2;
/// Presses still visible: the last few.
const PRESS_MEMORY: u32 = 5;

/// Centre of a key.
#[derive(Debug, Clone, Copy)]
struct Place {
    /// 0 (left) to 1.
    x: f32,
    /// 0 (function keys) to 5.
    row: f32,
}

pub struct Preview {
    ids: HashMap<&'static str, usize>,
    keys: Vec<Place>,
}

impl Default for Preview {
    fn default() -> Self {
        let centres: Vec<_> = PROFILE
            .elements
            .iter()
            .map(|e| {
                let b = e.shape.bounds(PROFILE.photo.aspect());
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
        Self {
            ids: centres
                .iter()
                .enumerate()
                .map(|(i, (id, ..))| (*id, i))
                .collect(),
            keys: centres
                .iter()
                .map(|(_, x, y)| Place {
                    x: (x - x0) / width,
                    row: ((y - y0) / height * 5.0).round(),
                })
                .collect(),
        }
    }
}

impl Preview {
    /// Whether the effect moves (the page then keeps repainting).
    pub fn animated(e: Effect) -> bool {
        !matches!(
            e,
            Effect::Static | Effect::Unity | Effect::Off | Effect::PerKey
        )
    }

    /// Light of key `id` at `t` seconds, at full brightness. `None` when the
    /// key is dark or the effect stands still.
    pub fn light(&self, c: &Config, id: &str, t: f32) -> Option<Color32> {
        let effect = c.effect()?;
        let fixed = effect.has_colour() && !(effect.has_multicolour() && c.multicolour());
        let reversed = effect.has_direction() && c.direction() == Direction::Second;
        let delay = f32::from(LEVEL_MAX - c.speed());
        let i = *self.ids.get(id)?;
        let (intensity, hue) = self.sample(effect, i, t, delay, reversed, fixed)?;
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

    /// (intensity, hue) of key `i`. `delay` is the keyboard's own measure of
    /// the speed: 0 is the fastest, 5 the slowest.
    fn sample(
        &self,
        e: Effect,
        i: usize,
        t: f32,
        delay: f32,
        reversed: bool,
        fixed: bool,
    ) -> Option<(f32, f32)> {
        let Place { x, row } = self.keys[i];
        let time = if reversed { -t } else { t };
        // One colour shows a moving rainbow as moving brightness.
        let wave = |turns: f32| {
            if fixed {
                0.55 + 0.45 * (TAU * turns).cos()
            } else {
                1.0
            }
        };
        // A colour of its own for this key, another one at every `n`.
        let own = |n: i32| hash01(i as u32 ^ (n as u32).wrapping_mul(0x51ED));
        Some(match e {
            // A rainbow sliding to the left.
            Effect::Drift => {
                let hue = 0.7 * x + 1.08 * time / (1.0 + delay);
                (wave(hue - 0.4), hue)
            }
            // The same with wider, slower colours. One colour: bright fronts
            // crossing to the left, each fading behind itself.
            Effect::Clouds if fixed => {
                let from_start = if reversed { x } else { 1.0 - x };
                let behind = t / (0.29 * (1.0 + delay)) - 0.65 * from_start;
                (1.0 - 0.95 * behind.rem_euclid(1.0), 0.0)
            }
            Effect::Clouds => (1.0, 0.16 * x + time / (2.7 + 1.13 * delay)),
            // A colour wheel turning clockwise. One colour: a bright bar
            // turning about the centre.
            Effect::Winding => {
                let angle = (row / 5.0 - 0.5).atan2(x - 0.5) / TAU;
                let hue = 1.08 * time / (1.0 + delay) - angle;
                (wave(2.0 * hue), hue)
            }
            // The whole keyboard slowly changing colour.
            Effect::Judgement => (1.0, 0.046 * t / (1.0 + 0.6 * delay)),
            // A still rainbow, fading in and out.
            Effect::Breathing => {
                let turn = (t / (2.1 * (1.0 + delay))).rem_euclid(1.0);
                (1.0 - (2.0 * turn - 1.0).abs(), 0.7 * x)
            }
            // The pressed key only, going out slowly.
            Effect::Footprints => {
                self.pressed(t, i, |p, _| (p == i).then_some((0.0, 1.7 + 0.65 * delay)))
            }
            // From the pressed key over the whole keyboard.
            Effect::Ripples => {
                let step = 0.007 + 0.0165 * delay;
                self.pressed(t, i, |_, p| {
                    let far = ((x - p.x) * KEYS_ACROSS).hypot(row - p.row);
                    Some((far * step, 0.6))
                })
            }
            // From the pressed key along its row.
            Effect::Rush => {
                let step = 0.007 + 0.0165 * delay;
                self.pressed(t, i, |_, p| {
                    (p.row == row).then(|| ((x - p.x).abs() * KEYS_ACROSS * step, 0.6))
                })
            }
            // Every key lit, taking a new colour now and then.
            Effect::Snow => {
                let turn = t / (0.5 * (1.0 + delay)) + own(-1);
                let fade_in = (turn.rem_euclid(1.0) / 0.3).min(1.0);
                (0.6 + 0.4 * fade_in, own(turn.floor() as i32))
            }
            // A colour for each key, all changing at the same pace.
            Effect::Blossom => (1.0, own(0) + 0.31 * t / (1.0 + delay)),
            // A rainbow of rows, moving up.
            Effect::Meteors => (1.0, 0.17 * row + 0.36 * time / (1.0 + delay)),
            Effect::Wings => {
                // One wave widens upwards from the middle of the last row,
                // the next downwards from the first row, and so on.
                let half = (0.58 + 0.25 * delay) / 2.0;
                let side = (x - 0.55).abs() * KEYS_ACROSS;
                let arrival = |n: i32| {
                    let up = if n.rem_euclid(2) == 0 { 5.0 - row } else { row };
                    n as f32 * half + (side + up) * half * 0.15
                };
                // The last wave that has reached this key.
                let last = (t / half).floor() as i32;
                let n = (last - 3..=last).rev().find(|n| arrival(*n) <= t)?;
                (1.0 - 0.45 * (t - arrival(n)) / half, own(n))
            }
            Effect::BuildUp => {
                let turn = t / (2.95 + 0.9 * delay);
                // Seconds as at speed 3, where a turn lasts 4.75.
                let s = turn.rem_euclid(1.0) * 4.75;
                (build_up(x, row, s), own((s / 0.4) as i32))
            }
            // Falling lights, a row at a time, half of the keys lit.
            Effect::Digital => {
                let column = (x * KEYS_ACROSS).round() as u32;
                let n = (t / (0.06 + 0.03 * delay)).floor() as i32 - row as i32;
                let drop = |n: i32| hash01((n as u32).wrapping_mul(0x51ED) ^ (column << 8));
                let v = [1.0, 0.35]
                    .into_iter()
                    .zip([n, n - 1])
                    .find(|(_, n)| drop(*n) < 0.45)
                    .map(|(v, n)| (v, drop(n ^ 0x2F1A)));
                v.unwrap_or((0.0, 0.0))
            }
            // A slanted bar crossing to the right and back, fading behind.
            Effect::SideToSide => {
                const BACK: f32 = 2.63;
                const END: f32 = 1.27;
                let at = x + 0.055 * row;
                let s = t.rem_euclid(2.0 * BACK);
                let behind = if s < BACK {
                    0.62 * s - at
                } else {
                    at - (END - 0.62 * (s - BACK))
                };
                let lit = (0.0..0.36).contains(&behind);
                (if lit { 1.0 - behind / 0.4 } else { 0.0 }, own(0))
            }
            // Rainbow rings closing on the centre.
            Effect::Passion => {
                let far = ((x - 0.5) * 3.0).hypot(row / 5.0 - 0.5);
                (1.0, 0.5 * far + 0.25 * time)
            }
            Effect::Static | Effect::Unity | Effect::Off | Effect::PerKey => return None,
        })
    }

    /// Light left on key `i` by the simulated presses. `reach` gives, for a
    /// pressed key, the seconds its light takes to arrive and to go out.
    fn pressed(
        &self,
        t: f32,
        i: usize,
        reach: impl Fn(usize, Place) -> Option<(f32, f32)>,
    ) -> (f32, f32) {
        let last = (t / PRESS_EVERY).floor().max(0.0) as u32;
        (last.saturating_sub(PRESS_MEMORY - 1)..=last)
            .filter_map(|n| {
                let key = (hash01(n.wrapping_mul(0x9E37)) * self.keys.len() as f32) as usize;
                let (arrival, fade) = reach(key, self.keys[key])?;
                let age = t - n as f32 * PRESS_EVERY - arrival;
                let hue = hash01(i as u32 ^ n.wrapping_mul(0xA5A5));
                (age >= 0.0).then(|| ((1.0 - age / fade).max(0.0), hue))
            })
            .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
    }
}

/// Two streams enter from opposite corners and gather in the middle, which
/// flickers, shrinks and goes out; then it bursts over the whole keyboard.
/// `s`: seconds from the start.
fn build_up(x: f32, row: f32, s: f32) -> f32 {
    const BURST: f32 = 3.35;
    let glow = |age: f32, fade: f32| {
        if age < 0.0 {
            0.0
        } else {
            (1.0 - age / fade).max(0.0)
        }
    };
    let (dx, dy) = ((x - 0.53) * KEYS_ACROSS, row - 2.5);
    if s >= BURST {
        return glow(s - BURST - dx.hypot(dy) / 18.0, 0.6);
    }
    // From the first key on the upper rows, from the last on the lower ones.
    let (along, line) = if row < 2.5 {
        (x, row)
    } else {
        (1.0 - x, 5.0 - row)
    };
    let stream = if along <= 0.55 {
        glow(s - 0.08 - 0.8 * along - 0.07 * line, 0.5)
    } else {
        0.0
    };
    let size = 3.2 * ((3.2 - s) / 0.8).clamp(0.0, 1.0);
    let gathered = if s > 0.55 && dx.hypot(dy * 1.4) < size {
        0.75 + 0.25 * (TAU * (s / 0.8 + dx.hypot(dy) / 6.0)).cos()
    } else {
        0.0
    };
    stream.max(gathered)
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

    fn moving() -> impl Iterator<Item = Effect> {
        Effect::ALL.into_iter().filter(|e| Preview::animated(*e))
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
        for e in moving() {
            for multicolour in [false, true] {
                for speed in [0, 3, 5] {
                    let mut c = config(e);
                    c.set_multicolour(multicolour);
                    c.set_colour([0, 0xFF, 0]);
                    c.set_speed(speed);
                    let f = frames(&p, &c);
                    assert!(f.iter().flatten().any(Option::is_some), "{e:?} is dark");
                    assert!(f.windows(2).any(|w| w[0] != w[1]), "{e:?} stands still");
                }
            }
        }
    }

    #[test]
    fn the_controls_change_the_effects_that_have_them() {
        let p = Preview::default();
        for e in moving() {
            let first = config(e);
            let mut second = first;
            second.set_direction(Direction::Second);
            let mut slow = first;
            slow.set_speed(0);
            let mut one = first;
            one.set_multicolour(false);
            for (changed, has) in [
                (second, e.has_direction()),
                (slow, e.has_speed()),
                (one, e.has_multicolour()),
            ] {
                assert_eq!(frames(&p, &first) != frames(&p, &changed), has, "{e:?}");
            }
        }
    }

    /// As recorded: a key press lights one key, a row or everything.
    #[test]
    fn a_press_reaches_as_far_as_on_the_keyboard() {
        let p = Preview::default();
        // After the first press only.
        let rows = |e| {
            let mut lit = [0; 6];
            for n in 0..11 {
                for k in &PROFILE.elements {
                    if p.light(&config(e), k.id, n as f32 * 0.1).is_some() {
                        lit[p.keys[p.ids[k.id]].row as usize] += 1;
                    }
                }
            }
            lit.iter().filter(|n| **n > 0).count()
        };
        let keys = |e| {
            PROFILE
                .elements
                .iter()
                .filter(|k| (0..11).any(|n| p.light(&config(e), k.id, n as f32 * 0.1).is_some()))
                .count()
        };
        assert_eq!(keys(Effect::Footprints), 1);
        assert_eq!(rows(Effect::Rush), 1);
        assert!(keys(Effect::Rush) > 1);
        assert_eq!(keys(Effect::Ripples), PROFILE.elements.len());
    }

    #[test]
    fn the_keys_are_on_six_rows() {
        let mut rows = [0; 6];
        for k in &Preview::default().keys {
            rows[k.row as usize] += 1;
        }
        assert_eq!(rows, [15, 15, 15, 14, 14, 9]);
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
