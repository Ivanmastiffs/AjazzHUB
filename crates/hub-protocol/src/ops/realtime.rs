//! The effects of the original app's "Real-time Lighting" page, rebuilt
//! from the capture of 2026-12-19: every effect with all keys selected, at
//! Lighting Speed 15, 8 and 1, Colorful on and off (red).
//!
//! Every effect moves in ticks; Lighting Speed only changes how long a tick
//! lasts. Measured: 16 ms at speed 15, 112 ms at 8, 240 ms at 1 (Starlight,
//! Dynamic Breathing, Fountain, Currents, Peak Revolving agree within 2 %).
//! Rainbow Wave never ticks faster than 112 ms: it is the same at 8 and 15.
//! [hypothesis] In between, the tick is 16 ms times a step count falling
//! linearly from 15 (speed 1) to 7 (speed 8) to 1 (speed 15).
//!
//! What each effect does, in ticks (fits of the capture, mean error about
//! one level in 255):
//! - **Starlight:** each key fades its colour by one level a tick, 254 to
//!   0, stays dark one tick, then takes a new colour: a random one of the
//!   100 below when Colorful, otherwise the colour chosen. Keys start at
//!   random points of the 256-tick cycle.
//! - **Fluttering:** each key steps through one of four lists of 25 colours
//!   (the same 100), one colour every 7 ticks, from a random place in a
//!   random list. No Colorful setting; the colour chosen does not show.
//! - **Dynamic Breathing:** the whole keyboard breathes over 128 ticks
//!   along [`LEVELS`]; Colorful gives each column its own colour, fixed.
//! - **Colorful Fountain**, **Following Currents**, **Peak Revolving**:
//!   each key's brightness runs up and down the top 48 [`LEVELS`] (96
//!   ticks) from its own phase, so the light moves across the keys; when
//!   Colorful, its hue also turns one step a tick on a 192-step wheel. The
//!   phases are the measured ones, per key.
//! - **Rainbow Wave:** the same with one phase per row.
//! - **Turn Off Lighting:** every key off.
//!
//! The colour chosen is drawn at the effect's brightness (`level / 254`),
//! as the captured red `FE 00 00`.

use super::effects::BANDS;

/// Lighting Speed of the page, 1..=15; the page opens at 15.
pub const SPEED_MIN: u8 = 1;
pub const SPEED_MAX: u8 = 15;

/// Brightness levels the effects step through, dark to full.
#[rustfmt::skip]
const LEVELS: [u8; 63] = [
    0, 1, 2, 3, 4, 5, 6, 7, 9, 11, 13, 15, 17, 19, 21, 23, 25, 28, 31, 34, 37, 40, 43, 46, 49, 52,
    56, 60, 64, 68, 72, 76, 80, 84, 88, 93, 98, 103, 108, 113, 118, 123, 128, 133, 139, 145, 151,
    157, 163, 169, 175, 181, 187, 194, 201, 208, 215, 222, 229, 236, 243, 250, 254,
];

/// The rising component of the colour wheel over one sixth of a turn.
#[rustfmt::skip]
const WHEEL_RISE: [u8; 31] = [
    0, 1, 3, 5, 9, 12, 17, 21, 27, 32, 38, 45, 52, 60, 68, 77, 85, 95, 105, 115, 125, 137, 148, 160,
    172, 185, 198, 211, 225, 239, 254,
];

/// Starlight and Fluttering colours, in Fluttering's four lists.
#[rustfmt::skip]
const PALETTE: [[u8; 3]; 100] = [
    [0x00, 0x00, 0xFE], [0xF9, 0x7F, 0x71], [0x00, 0x00, 0xFE], [0x98, 0x32, 0xF9], [0xAF, 0x16, 0x1E],
    [0x9F, 0x51, 0x2C], [0x00, 0xFE, 0x7E], [0x9B, 0x65, 0x1E], [0xBB, 0x8E, 0x8E], [0xBC, 0xFB, 0xC8],
    [0xDB, 0xDB, 0xDB], [0x86, 0x32, 0x23], [0x00, 0xC8, 0x56], [0xFE, 0xEA, 0xCC], [0xF4, 0xDD, 0xB2],
    [0x3F, 0xDF, 0xCF], [0xFE, 0xFE, 0xFE], [0xFE, 0x60, 0x00], [0x00, 0xFE, 0xFE], [0xBF, 0xBF, 0xBF],
    [0xFE, 0xE2, 0x83], [0xAF, 0xDF, 0xE5], [0xFE, 0x7F, 0x00], [0xFE, 0xFE, 0x00], [0x02, 0xA7, 0x9D],
    [0x00, 0x00, 0x00], [0x86, 0x25, 0x56], [0xD1, 0xB3, 0x8B], [0x9F, 0x65, 0xD2], [0xB1, 0x21, 0x21],
    [0x5D, 0x25, 0x11], [0x2D, 0x8A, 0x56], [0xFE, 0x00, 0x00], [0xEF, 0xE5, 0x8B], [0x31, 0xCC, 0x31],
    [0xFE, 0xF9, 0xEF], [0x89, 0x35, 0x0E], [0x3C, 0x90, 0x3F], [0xF4, 0xF4, 0xF4], [0xFE, 0x7F, 0x00],
    [0x7E, 0xFE, 0xD3], [0x7F, 0x7F, 0x68], [0xE2, 0xA7, 0x68], [0x86, 0xCD, 0xEA], [0x28, 0x23, 0x20],
    [0xEA, 0x8D, 0x54], [0x00, 0xC6, 0x8B], [0x00, 0xFE, 0xFE], [0xFE, 0x00, 0xFE], [0x0A, 0x16, 0x45],
    [0x07, 0x2D, 0x53], [0x6F, 0x7F, 0x68], [0xD9, 0xA4, 0x68], [0x69, 0x59, 0xCC], [0xFE, 0x00, 0x7F],
    [0xFE, 0x98, 0x11], [0x32, 0xA0, 0xC8], [0xFE, 0xFE, 0xFE], [0xFE, 0x44, 0x00], [0x1D, 0x8F, 0xFE],
    [0xDC, 0x9F, 0xDC], [0xFE, 0xBF, 0xCA], [0xF3, 0xA3, 0x5F], [0x89, 0x2A, 0xE1], [0xFE, 0x7E, 0x4F],
    [0x72, 0x49, 0x11], [0x2F, 0x7F, 0x13], [0xFE, 0xF9, 0xF9], [0xFE, 0x7C, 0x3F], [0x7B, 0xFB, 0x00],
    [0xFB, 0xE5, 0xC8], [0xA2, 0x93, 0x7F], [0x7E, 0xFE, 0x00], [0xEF, 0xFE, 0xFE], [0xEC, 0x90, 0x20],
    [0x00, 0xFE, 0x00], [0xF9, 0xEA, 0xD6], [0xFE, 0x60, 0x02], [0x37, 0x5D, 0x0E], [0x6F, 0x89, 0x86],
    [0xFE, 0xD6, 0x00], [0x40, 0x68, 0xE0], [0xFE, 0xFE, 0x00], [0xE2, 0xCE, 0x56], [0x18, 0x18, 0x6F],
    [0x00, 0xFE, 0x00], [0xFE, 0x62, 0x46], [0x3C, 0x58, 0xAA], [0xD9, 0x6F, 0xD5], [0xAF, 0x2F, 0x5F],
    [0x8A, 0x44, 0x12], [0x9F, 0x1F, 0xEF], [0xE2, 0x16, 0x0C], [0xC6, 0x60, 0x13], [0x6A, 0x8D, 0x22],
    [0xFE, 0x00, 0x00], [0xD1, 0x68, 0x1D], [0x21, 0x8A, 0x21], [0xFE, 0xF7, 0xDB], [0x7F, 0x29, 0x29],
];
/// Dynamic Breathing with Colorful: the colour of each `row_col` column
/// at full breath.
#[rustfmt::skip]
const BREATH_COLUMNS: [[u8; 3]; 18] = [
    [0x00, 0x9D, 0x7D], [0x00, 0xBD, 0x5D], [0x00, 0xDD, 0x2C], [0x00, 0xFE, 0x00], [0x1D, 0xDD, 0x00], [0x3D, 0xBD, 0x00],
    [0x5D, 0x9D, 0x00], [0x7D, 0x7D, 0x00], [0x9D, 0x5D, 0x00], [0xBD, 0x3D, 0x00], [0xDD, 0x1D, 0x00], [0xFE, 0x00, 0x00],
    [0xDD, 0x00, 0x1D], [0xBD, 0x00, 0x3D], [0x9D, 0x00, 0x5D], [0x7D, 0x00, 0x7D], [0x5D, 0x00, 0x9D], [0x3D, 0x00, 0xBD],
];

/// Colorful Fountain: (LED, brightness phase in ticks 0..96, hue 0..192) at the
/// start of the capture; hue moves down.
#[rustfmt::skip]
const FOUNTAIN: [(u8, u8, u8); 81] = [
    (1, 70, 65), (2, 54, 96), (3, 46, 112), (4, 38, 128), (5, 30, 144), (6, 14, 177), (7, 6, 1), (8, 94, 17),
    (9, 94, 17), (10, 6, 1), (11, 14, 177), (12, 22, 160), (13, 22, 160), (19, 62, 80), (20, 54, 96), (21, 46, 112),
    (22, 38, 128), (23, 30, 144), (24, 22, 160), (25, 14, 177), (26, 6, 1), (27, 94, 17), (28, 86, 33), (29, 86, 33),
    (30, 94, 17), (31, 6, 1), (37, 54, 96), (38, 46, 112), (39, 38, 128), (40, 30, 144), (41, 22, 160), (42, 14, 177),
    (43, 6, 1), (44, 94, 17), (45, 86, 33), (46, 78, 49), (47, 86, 33), (48, 94, 17), (49, 6, 1), (55, 54, 96),
    (56, 46, 112), (57, 38, 128), (58, 30, 144), (59, 22, 160), (60, 14, 177), (61, 6, 1), (62, 94, 17), (63, 86, 33),
    (64, 86, 33), (65, 94, 17), (66, 6, 1), (67, 14, 177), (73, 62, 80), (74, 46, 112), (75, 38, 128), (76, 30, 144),
    (77, 22, 160), (78, 14, 177), (79, 6, 1), (80, 94, 17), (81, 94, 17), (82, 94, 17), (83, 6, 1), (84, 14, 177),
    (85, 14, 177), (91, 62, 80), (92, 62, 80), (93, 46, 112), (94, 22, 160), (95, 6, 1), (96, 14, 177), (98, 22, 160),
    (99, 30, 144), (100, 38, 128), (101, 30, 144), (102, 46, 112), (103, 14, 177), (117, 30, 144), (118, 38, 128), (119, 22, 160),
    (121, 38, 128),
];

/// Following Currents: (LED, brightness phase in ticks 0..96, hue 0..192) at the
/// start of the capture; hue moves up.
#[rustfmt::skip]
const CURRENTS: [(u8, u8, u8); 81] = [
    (1, 45, 172), (2, 41, 163), (3, 36, 154), (4, 32, 145), (5, 23, 128), (6, 18, 118), (7, 14, 109), (8, 9, 100),
    (9, 5, 91), (10, 0, 82), (11, 92, 73), (12, 87, 65), (13, 83, 57), (19, 45, 172), (20, 41, 163), (21, 36, 154),
    (22, 32, 145), (23, 27, 136), (24, 23, 128), (25, 18, 118), (26, 14, 109), (27, 9, 100), (28, 5, 91), (29, 0, 82),
    (30, 92, 73), (31, 87, 65), (37, 45, 172), (38, 41, 163), (39, 36, 154), (40, 32, 145), (41, 27, 136), (42, 23, 128),
    (43, 18, 118), (44, 14, 109), (45, 9, 100), (46, 5, 91), (47, 0, 82), (48, 92, 73), (49, 87, 65), (55, 45, 172),
    (56, 36, 154), (57, 32, 145), (58, 27, 136), (59, 23, 128), (60, 18, 118), (61, 14, 109), (62, 9, 100), (63, 5, 91),
    (64, 0, 82), (65, 92, 73), (66, 87, 65), (67, 78, 49), (73, 45, 172), (74, 36, 154), (75, 32, 145), (76, 27, 136),
    (77, 23, 128), (78, 18, 118), (79, 14, 109), (80, 9, 100), (81, 5, 91), (82, 0, 82), (83, 92, 73), (84, 78, 49),
    (85, 78, 49), (91, 45, 172), (92, 41, 163), (93, 32, 145), (94, 18, 118), (95, 0, 82), (96, 87, 65), (98, 78, 49),
    (99, 74, 41), (100, 69, 33), (101, 69, 33), (102, 65, 24), (103, 78, 49), (117, 74, 41), (118, 74, 41), (119, 78, 49),
    (121, 74, 41),
];

/// Peak Revolving: (LED, brightness phase in ticks 0..96, hue 0..192) at the
/// start of the capture; hue moves down.
#[rustfmt::skip]
const PEAK: [(u8, u8, u8); 81] = [
    (1, 51, 76), (2, 51, 76), (3, 50, 80), (4, 48, 84), (5, 47, 87), (6, 44, 93), (7, 42, 97), (8, 41, 101),
    (9, 39, 105), (10, 37, 109), (11, 34, 113), (12, 32, 117), (13, 30, 121), (19, 55, 72), (20, 55, 72), (21, 55, 72),
    (22, 50, 80), (23, 48, 84), (24, 47, 87), (25, 46, 90), (26, 44, 93), (27, 42, 97), (28, 41, 101), (29, 39, 105),
    (30, 37, 109), (31, 34, 113), (37, 57, 67), (38, 57, 67), (39, 57, 67), (40, 50, 80), (41, 48, 84), (42, 47, 87),
    (43, 46, 90), (44, 44, 93), (45, 42, 97), (46, 41, 101), (47, 39, 105), (48, 37, 109), (49, 34, 113), (55, 59, 63),
    (56, 59, 63), (57, 66, 49), (58, 68, 45), (59, 71, 40), (60, 73, 36), (61, 75, 31), (62, 77, 27), (63, 80, 23),
    (64, 82, 18), (65, 84, 13), (66, 85, 9), (67, 32, 117), (73, 62, 58), (74, 62, 58), (75, 66, 49), (76, 68, 45),
    (77, 71, 40), (78, 73, 36), (79, 75, 31), (80, 77, 27), (81, 80, 23), (82, 82, 18), (83, 84, 13), (84, 88, 4),
    (85, 90, 0), (91, 64, 54), (92, 66, 49), (93, 64, 54), (94, 73, 36), (95, 80, 23), (96, 82, 18), (98, 88, 4),
    (99, 94, 183), (100, 1, 178), (101, 1, 178), (102, 3, 174), (103, 32, 117), (117, 25, 129), (118, 23, 133), (119, 28, 125),
    (121, 23, 133),
];

/// Rainbow Wave: (brightness phase, hue) of each row, top first.
const RAINBOW_ROWS: [(u8, u8); 6] = [(71, 7), (55, 166), (39, 134), (23, 102), (7, 70), (95, 39)];

/// How the effect is drawn, besides the effect itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    /// The colour chosen, as sent at full brightness.
    pub colour: [u8; 3],
    pub colourful: bool,
}

/// One tick of the effect at `speed`, in milliseconds.
pub fn tick_ms(rainbow: bool, speed: u8) -> f64 {
    let s = f64::from(speed.clamp(SPEED_MIN, SPEED_MAX));
    // Steps of 16 ms: 15 at speed 1, 7 at speed 8, 1 at speed 15.
    let steps = if s <= 8.0 {
        15.0 - (s - 1.0) * 8.0 / 7.0
    } else {
        7.0 - (s - 8.0) * 6.0 / 7.0
    };
    let steps = if rainbow { steps.max(7.0) } else { steps };
    16.0 * steps
}

/// A key's colour at `tick`. `index` is the key's place in the layout,
/// `led`, `row` and `col` its LED and `row_col` cell.
pub(crate) fn colour(
    effect: Effect,
    style: Style,
    seed: u32,
    tick: u64,
    (index, led, row, col): (usize, u8, usize, usize),
) -> [u8; 3] {
    let k = index as u32;
    match effect {
        Effect::Starlight => {
            let shifted = tick + u64::from(hash(seed, k, 0) % 256);
            let cycle = (shifted / 256) as u32;
            let age = (shifted % 256) as u32;
            let level = 254u32.saturating_sub(age) as u8;
            let level = if age > 254 { 0 } else { level };
            let c = if style.colourful {
                PALETTE[(hash(seed, k, cycle.wrapping_add(1)) % 100) as usize]
            } else {
                style.colour
            };
            dim(c, level)
        }
        Effect::Fluttering => {
            let list = (hash(seed, k, 1) % 4) as usize;
            let start = u64::from(hash(seed, k, 2) % 25);
            let phase = u64::from(hash(seed, k, 3) % 7);
            let step = ((start + (tick + phase) / 7) % 25) as usize;
            PALETTE[list * 25 + step]
        }
        Effect::Breathing => {
            let level = breath_level(tick);
            let c = if style.colourful {
                BREATH_COLUMNS[col.min(BANDS - 1)]
            } else {
                style.colour
            };
            dim(c, level)
        }
        Effect::Fountain | Effect::Currents | Effect::Peak => {
            let (table, turn) = match effect {
                Effect::Fountain => (&FOUNTAIN, -1),
                Effect::Currents => (&CURRENTS, 1),
                _ => (&PEAK, -1),
            };
            let (_, phase, hue) = table
                .iter()
                .copied()
                .find(|(l, _, _)| *l == led)
                .unwrap_or((led, 0, 0));
            wave(style, tick, phase, hue, turn)
        }
        Effect::Rainbow => {
            let (phase, hue) = RAINBOW_ROWS[row.min(RAINBOW_ROWS.len() - 1)];
            wave(style, tick, phase, hue, 1)
        }
    }
}

/// The animated effects of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Effect {
    Starlight,
    Fluttering,
    Breathing,
    Fountain,
    Rainbow,
    Currents,
    Peak,
}

/// Brightness `phase` ticks into the wave, hue turning by `turn` a tick.
fn wave(style: Style, tick: u64, phase: u8, hue: u8, turn: i64) -> [u8; 3] {
    let p = ((tick + u64::from(phase)) % 96) as usize;
    let level = LEVELS[15 + if p < 48 { p } else { 95 - p }];
    let c = if style.colourful {
        let h = (i64::from(hue) + turn * (tick % 192) as i64).rem_euclid(192);
        wheel(h as usize)
    } else {
        style.colour
    };
    dim(c, level)
}

/// Dynamic Breathing over its 128 ticks: up the levels, a tick at full,
/// down, four ticks dark.
fn breath_level(tick: u64) -> u8 {
    match (tick % 128) as usize {
        s @ 0..=61 => LEVELS[s + 1],
        62 => 254,
        s @ 63..=123 => LEVELS[124 - s],
        _ => 0,
    }
}

/// The colour wheel, 192 steps from red through yellow, green, cyan, blue
/// and magenta, at full scale.
fn wheel(h: usize) -> [u8; 3] {
    let (sixth, k) = (h % 192 / 32, h % 32);
    let up = WHEEL_RISE[k.min(30)];
    let down = WHEEL_RISE[30usize.saturating_sub(k)];
    match sixth {
        0 => [254, up, 0],
        1 => [down, 254, 0],
        2 => [0, 254, up],
        3 => [0, down, 254],
        4 => [up, 0, 254],
        _ => [254, 0, down],
    }
}

/// `c` at brightness `level` (254 = as it is).
fn dim(c: [u8; 3], level: u8) -> [u8; 3] {
    c.map(|v| (u32::from(v) * u32::from(level) / 254) as u8)
}

/// A fixed pseudo-random number for key `k`, round `n`.
fn hash(seed: u32, k: u32, n: u32) -> u32 {
    let mut x = seed ^ k.wrapping_mul(0x9E37_79B9) ^ n.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_match_the_three_captured_speeds() {
        assert_eq!(tick_ms(false, 15), 16.0);
        assert_eq!(tick_ms(false, 8), 112.0);
        assert_eq!(tick_ms(false, 1), 240.0);
        assert_eq!(tick_ms(true, 15), 112.0);
        assert_eq!(tick_ms(true, 1), 240.0);
    }

    #[test]
    fn breath_goes_up_to_full_and_rests_dark() {
        assert_eq!(breath_level(0), 1);
        assert_eq!(breath_level(61), 254);
        assert_eq!(breath_level(62), 254);
        assert_eq!(breath_level(63), 250);
        assert_eq!(breath_level(123), 1);
        assert!((124..128).all(|t| breath_level(t) == 0));
        assert_eq!(breath_level(128), 1);
    }

    #[test]
    fn wheel_passes_the_primaries_and_secondaries() {
        assert_eq!(wheel(0), [254, 0, 0]);
        assert_eq!(wheel(31), [254, 254, 0]);
        assert_eq!(wheel(64), [0, 254, 0]);
        assert_eq!(wheel(96), [0, 254, 254]);
        assert_eq!(wheel(128), [0, 0, 254]);
        assert_eq!(wheel(160), [254, 0, 254]);
    }

    /// Capture: the red chosen is FE 00 00 at full breath.
    #[test]
    fn breathing_in_one_colour_reaches_the_colour() {
        let style = Style {
            colour: [0xFE, 0, 0],
            colourful: false,
        };
        let c = colour(Effect::Breathing, style, 1, 62, (0, 1, 0, 0));
        assert_eq!(c, [0xFE, 0, 0]);
        let colourful = Style {
            colourful: true,
            ..style
        };
        assert_eq!(
            colour(Effect::Breathing, colourful, 1, 62, (0, 1, 0, 3)),
            [0, 0xFE, 0]
        );
    }

    #[test]
    fn starlight_fades_one_level_a_tick() {
        let style = Style {
            colour: [0xFE, 0xFE, 0xFE],
            colourful: false,
        };
        let key = (5, 6, 0, 6);
        let a = colour(Effect::Starlight, style, 7, 100, key)[0];
        let b = colour(Effect::Starlight, style, 7, 101, key)[0];
        assert!(
            a == b + 1 || (a == 0 && b == 254) || (a == 1 && b == 0),
            "{a} {b}"
        );
    }

    #[test]
    fn fluttering_changes_every_seven_ticks() {
        let style = Style {
            colour: [0; 3],
            colourful: true,
        };
        let key = (3, 4, 0, 3);
        let changes = (0..70)
            .filter(|t| {
                colour(Effect::Fluttering, style, 3, *t, key)
                    != colour(Effect::Fluttering, style, 3, t + 1, key)
            })
            .count();
        // A list can hold the same colour twice in a row only by chance.
        assert!((9..=10).contains(&changes), "{changes}");
    }
}
