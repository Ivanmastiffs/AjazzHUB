//! Lighting computed on the PC and streamed to the keyboard (roadmap phase
//! 11), rebuilt from captures of the original app V1.0.0.5 (2026-12-09,
//! docs/captures/2026-12-09-original-app-realtime-music.txt).
//!
//! What the capture shows, effect by effect:
//! - **Static On:** every key `FE 00 00` (the default red), still.
//! - The other effects of the Real-time Lighting page: see
//!   [`super::realtime`] (capture of 2026-12-19).
//! - **Music Rhythm** (capture of 2026-12-19, every setting of the page in
//!   turn): a spectrum analyser on the app's `row_col` grid of
//!   `rgb-keyboard.xml`, 18 columns, bars from the bottom row up. Lit keys
//!   take the Rhythm colour at full scale, the others the Background colour
//!   scaled by Background Brightness (black when Off). Both lists have the
//!   same colours:
//!   - solid colours: `FE` components (Orange `FE 3F 00`);
//!   - Green/Yellow/Red: by rows of two, red on top, green at the bottom;
//!   - Rainbow: one colour per row, red at the bottom, then yellow, green,
//!     cyan, blue, magenta on top; Reverse Rainbow the other way round;
//!   - Gradient: a colour wheel around the right of the keys, a fixed hue
//!     per key ([`GRADIENT`]) turning about 292° a second;
//!   - Spectrum Cycle: every key the same hue, in 5° steps, about 320° a
//!     second.
//!
//!   [hypothesis] The mapping from sound to bar height (bands, scale) is
//!   ours: the capture has the bars, not the sound. Amplitude scales it as
//!   through the receiver ([`crate::ops::music::music_level`]).
//! - **Ambilight** (last of the Rhythm list, cable only; capture of
//!   2026-12-19 with test patterns on the screen): no sound and no other
//!   setting. The primary screen is cut into the `row_col` grid, 18 columns
//!   by 6 rows, and each key takes the average colour of its cell at full
//!   scale (`FF`, not `FE`): a white strip over an eighth of a cell lights
//!   the key `20 20 20`. The caller supplies the cells
//!   ([`Engine::set_screen`]).
//!
//! Pure: no I/O, the caller supplies time and audio levels.

use super::{PerKeyColors, Rgb, realtime};
use crate::layout::ANSI;
use crate::ops::music::{MusicColour, music_level};

/// Number of `row_col` columns, one audio band each.
pub const BANDS: usize = 18;
/// The grid Ambilight cuts the screen into.
pub const SCREEN_COLS: usize = BANDS;
pub const SCREEN_ROWS: usize = ROWS;
pub const SCREEN_CELLS: usize = SCREEN_COLS * SCREEN_ROWS;
/// Rows of the `row_col` grid, 0 at the top.
const ROWS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcEffect {
    StaticOn,
    Starlight,
    Fluttering,
    DynamicBreathing,
    ColorfulFountain,
    RainbowWave,
    FollowingCurrents,
    PeakRevolving,
    TurnOff,
    /// The Music Rhythm page, drawn with a [`MusicStyle`].
    Music,
    /// The screen's colours, on the Music Rhythm page.
    Ambilight,
}

impl PcEffect {
    /// In the order of the original app's lists.
    pub const ALL: [PcEffect; 11] = [
        PcEffect::StaticOn,
        PcEffect::Starlight,
        PcEffect::Fluttering,
        PcEffect::DynamicBreathing,
        PcEffect::ColorfulFountain,
        PcEffect::RainbowWave,
        PcEffect::FollowingCurrents,
        PcEffect::PeakRevolving,
        PcEffect::TurnOff,
        PcEffect::Music,
        PcEffect::Ambilight,
    ];

    /// Name as in the original app.
    pub fn name(self) -> &'static str {
        match self {
            PcEffect::StaticOn => "Static On",
            PcEffect::Starlight => "Starlight",
            PcEffect::Fluttering => "Fluttering",
            PcEffect::DynamicBreathing => "Dynamic Breathing",
            PcEffect::ColorfulFountain => "Colorful Fountain",
            PcEffect::RainbowWave => "Rainbow Wave",
            PcEffect::FollowingCurrents => "Following Currents",
            PcEffect::PeakRevolving => "Peak Revolving",
            PcEffect::TurnOff => "Turn Off Lighting",
            PcEffect::Music => "Music Rhythm",
            PcEffect::Ambilight => "Ambilight",
        }
    }

    /// Whether the effect follows the sound played by the PC.
    pub fn needs_audio(self) -> bool {
        self == PcEffect::Music
    }

    /// Whether the effect follows the colours of the screen.
    pub fn needs_screen(self) -> bool {
        self == PcEffect::Ambilight
    }

    /// The animation of the Real-time Lighting page, if the effect moves.
    fn animated(self) -> Option<realtime::Effect> {
        use realtime::Effect as E;
        Some(match self {
            PcEffect::Starlight => E::Starlight,
            PcEffect::Fluttering => E::Fluttering,
            PcEffect::DynamicBreathing => E::Breathing,
            PcEffect::ColorfulFountain => E::Fountain,
            PcEffect::RainbowWave => E::Rainbow,
            PcEffect::FollowingCurrents => E::Currents,
            PcEffect::PeakRevolving => E::Peak,
            _ => return None,
        })
    }

    /// Whether the page shows Lighting Speed for the effect.
    pub fn has_speed(self) -> bool {
        self.animated().is_some()
    }

    /// Whether the page shows Colorful for the effect.
    pub fn has_colourful(self) -> bool {
        self.has_speed() && self != PcEffect::Fluttering
    }

    /// Whether the colour chosen shows, with Colorful as given.
    pub fn uses_colour(self, colourful: bool) -> bool {
        self == PcEffect::StaticOn || (self.has_colourful() && !colourful)
    }

    /// Whether the effect is on the Music Rhythm page.
    pub fn on_music_page(self) -> bool {
        matches!(self, PcEffect::Music | PcEffect::Ambilight)
    }
}

/// The settings of the Music Rhythm page, the same over the cable and
/// through the receiver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MusicStyle {
    pub rhythm: MusicColour,
    /// `None` = Off.
    pub background: Option<MusicColour>,
    /// Percent, 0..=100.
    pub background_brightness: u8,
    /// Percent, 0..=100: scales the sound before it becomes bars.
    pub amplitude: u8,
}

impl MusicStyle {
    /// The background list of the cable page, after Off (capture
    /// 2026-12-19): the solid colours, then the rhythm patterns.
    pub const CABLE_BACKGROUND: [MusicColour; 11] = [
        MusicColour::White,
        MusicColour::Red,
        MusicColour::Orange,
        MusicColour::Yellow,
        MusicColour::Blue,
        MusicColour::Green,
        MusicColour::GreenYellowRed,
        MusicColour::Rainbow,
        MusicColour::ReverseRainbow,
        MusicColour::Gradient,
        MusicColour::SpectrumCycle,
    ];
}

impl Default for MusicStyle {
    /// The original app's page as the user found it (2026-12-18), first colour.
    fn default() -> Self {
        Self {
            rhythm: MusicColour::GreenYellowRed,
            background: None,
            background_brightness: 100,
            amplitude: 30,
        }
    }
}

/// `light_index` → (`row`, `col`) of `row_col` in the original app's
/// `layouts/rgb-keyboard.xml`.
const ROW_COL: [(u8, u8, u8); 81] = [
    (1, 0, 0),
    (2, 0, 1),
    (3, 0, 2),
    (4, 0, 3),
    (5, 0, 5),
    (6, 0, 6),
    (7, 0, 7),
    (8, 0, 8),
    (9, 0, 9),
    (10, 0, 10),
    (11, 0, 11),
    (12, 0, 12),
    (13, 0, 13),
    (119, 0, 14),
    (19, 1, 0),
    (20, 1, 1),
    (21, 1, 2),
    (22, 1, 3),
    (23, 1, 4),
    (24, 1, 5),
    (25, 1, 6),
    (26, 1, 7),
    (27, 1, 8),
    (28, 1, 9),
    (29, 1, 10),
    (30, 1, 11),
    (31, 1, 12),
    (103, 1, 14),
    (117, 1, 15),
    (37, 2, 0),
    (38, 2, 1),
    (39, 2, 2),
    (40, 2, 3),
    (41, 2, 4),
    (42, 2, 5),
    (43, 2, 6),
    (44, 2, 7),
    (45, 2, 8),
    (46, 2, 9),
    (47, 2, 10),
    (48, 2, 11),
    (49, 2, 12),
    (67, 2, 14),
    (118, 2, 15),
    (55, 3, 0),
    (56, 3, 2),
    (57, 3, 3),
    (58, 3, 4),
    (59, 3, 5),
    (60, 3, 6),
    (61, 3, 7),
    (62, 3, 8),
    (63, 3, 9),
    (64, 3, 10),
    (65, 3, 11),
    (66, 3, 12),
    (85, 3, 14),
    (121, 3, 15),
    (73, 4, 0),
    (74, 4, 2),
    (75, 4, 3),
    (76, 4, 4),
    (77, 4, 5),
    (78, 4, 6),
    (79, 4, 7),
    (80, 4, 8),
    (81, 4, 9),
    (82, 4, 10),
    (83, 4, 11),
    (84, 4, 14),
    (101, 4, 16),
    (91, 5, 0),
    (92, 5, 1),
    (93, 5, 3),
    (94, 5, 6),
    (95, 5, 10),
    (96, 5, 12),
    (98, 5, 14),
    (99, 5, 15),
    (100, 5, 16),
    (102, 5, 17),
];

fn grid(led: u8) -> (usize, usize) {
    let &(_, r, c) = ROW_COL
        .iter()
        .find(|(l, _, _)| *l == led)
        .expect("every layout LED is in the row_col table");
    (usize::from(r), usize::from(c))
}

/// Static On colour seen in the capture.
pub const STATIC_ON: [u8; 3] = [0xFE, 0x00, 0x00];

/// Gradient: the hue of each LED at the start, as measured (capture of
/// 2026-12-19, 200 frames, worst spread 6.4°).
#[rustfmt::skip]
const GRADIENT: [(u8, u16); 81] = [
    (1, 246), (2, 247), (3, 248), (4, 249), (5, 252), (6, 255), (7, 259), (8, 264), (9, 274),
    (10, 288), (11, 310), (12, 339), (13, 355), (19, 241), (20, 241), (21, 242), (22, 242), (23,
    244), (24, 245), (25, 248), (26, 249), (27, 255), (28, 262), (29, 273), (30, 299), (31,
    338), (37, 237), (38, 236), (39, 236), (40, 237), (41, 237), (42, 237), (43, 238), (44,
    239), (45, 242), (46, 244), (47, 250), (48, 270), (49, 3), (55, 231), (56, 231), (57, 230),
    (58, 230), (59, 230), (60, 229), (61, 229), (62, 226), (63, 224), (64, 218), (65, 198), (66,
    106), (67, 44), (73, 227), (74, 225), (75, 225), (76, 223), (77, 222), (78, 220), (79, 217),
    (80, 213), (81, 206), (82, 194), (83, 169), (84, 83), (85, 64), (91, 222), (92, 221), (93,
    219), (94, 212), (95, 179), (96, 134), (98, 97), (99, 88), (100, 81), (101, 72), (102, 76),
    (103, 24), (117, 31), (118, 48), (119, 16), (121, 63)
];
/// Gradient: hue degrees per second.
const GRADIENT_TURN_PER_S: f64 = 292.0;
/// Spectrum Cycle: hue degrees per second, in steps of [`SPECTRUM_STEP`].
const SPECTRUM_TURN_PER_S: f64 = 320.0;
const SPECTRUM_STEP: f64 = 5.0;
/// Full-scale component of the solid and row colours.
const FULL: u8 = 0xFE;
/// Rainbow: the colour of each row, top first.
const RAINBOW_ROWS: [[u8; 3]; ROWS] = [
    [FULL, 0, FULL],
    [0, 0, FULL],
    [0, FULL, FULL],
    [0, FULL, 0],
    [FULL, FULL, 0],
    [FULL, 0, 0],
];

/// A colour of the Music Rhythm lists at `row` and `led`, `t` seconds in.
fn music_colour(c: MusicColour, row: usize, led: u8, t: f64) -> [u8; 3] {
    match c {
        MusicColour::GreenYellowRed => match row {
            0 | 1 => [FULL, 0, 0],
            2 | 3 => [FULL, FULL, 0],
            _ => [0, FULL, 0],
        },
        MusicColour::Rainbow => RAINBOW_ROWS[row],
        MusicColour::ReverseRainbow => RAINBOW_ROWS[ROWS - 1 - row],
        MusicColour::Gradient => {
            let start = GRADIENT
                .iter()
                .find(|(l, _)| *l == led)
                .map_or(0.0, |(_, h)| f64::from(*h));
            hue_rgb((start + t * GRADIENT_TURN_PER_S).rem_euclid(360.0) as f32)
        }
        MusicColour::SpectrumCycle => {
            let h = (t * SPECTRUM_TURN_PER_S / SPECTRUM_STEP).floor() * SPECTRUM_STEP;
            hue_rgb(h.rem_euclid(360.0) as f32)
        }
        MusicColour::White => [FULL, FULL, FULL],
        MusicColour::Red => [FULL, 0, 0],
        MusicColour::Orange => [FULL, 0x3F, 0],
        MusicColour::Yellow => [FULL, FULL, 0],
        MusicColour::Blue => [0, 0, FULL],
        MusicColour::Green => [0, FULL, 0],
    }
}

/// State of a running effect. One [`Engine::frame`] call per streamed frame.
pub struct Engine {
    effect: PcEffect,
    /// The colour chosen (Static On and the effects without Colorful).
    colour: [u8; 3],
    colourful: bool,
    speed: u8,
    seed: u32,
    /// Ticks of the animation so far, and the time of the last frame.
    ticks: f64,
    last: Option<f64>,
    music: MusicStyle,
    /// Ambilight: the screen's cells, row by row from the top left.
    screen: [[u8; 3]; SCREEN_CELLS],
}

impl Engine {
    pub fn new(effect: PcEffect, seed: u32) -> Self {
        Self {
            effect,
            colour: STATIC_ON,
            colourful: true,
            speed: realtime::SPEED_MAX,
            seed,
            ticks: 0.0,
            last: None,
            music: MusicStyle::default(),
            screen: [[0; 3]; SCREEN_CELLS],
        }
    }

    pub fn effect(&self) -> PcEffect {
        self.effect
    }

    /// The colour chosen (the capture shows the default, `FE 00 00`).
    pub fn set_colour(&mut self, c: [u8; 3]) {
        self.colour = c;
    }

    /// Colorful of the Real-time Lighting page (on when the page opens).
    pub fn set_colourful(&mut self, on: bool) {
        self.colourful = on;
    }

    /// Lighting Speed, 1..=15 (15 when the page opens).
    pub fn set_speed(&mut self, speed: u8) {
        self.speed = speed;
    }

    /// Settings of the Music Rhythm page.
    pub fn set_music(&mut self, m: MusicStyle) {
        self.music = m;
    }

    /// Ambilight: the average colour of each cell of the screen.
    pub fn set_screen(&mut self, cells: [[u8; 3]; SCREEN_CELLS]) {
        self.screen = cells;
    }

    /// Colours of the next frame. `t` is seconds since the effect started;
    /// `levels` are the audio bands 0..=1, left to right (music effects).
    pub fn frame(&mut self, t: f64, levels: &[f32; BANDS]) -> PerKeyColors {
        // The speed can change while it runs: ticks add up frame by frame.
        let rainbow = self.effect == PcEffect::RainbowWave;
        let dt = self.last.map_or(0.0, |last| (t - last).max(0.0));
        self.last = Some(t);
        self.ticks += dt * 1000.0 / realtime::tick_ms(rainbow, self.speed);
        let tick = self.ticks as u64;
        let style = realtime::Style {
            colour: self.colour,
            colourful: self.colourful,
        };
        let mut out = PerKeyColors::default();
        for (i, k) in ANSI.iter().enumerate() {
            let (row, col) = grid(k.led);
            let c = match self.effect {
                PcEffect::StaticOn => self.colour,
                PcEffect::TurnOff => [0; 3],
                PcEffect::Ambilight => self.screen[row * SCREEN_COLS + col],
                PcEffect::Music => {
                    let m = self.music;
                    let height = music_level(levels[col], m.amplitude);
                    if usize::from(height) > ROWS - 1 - row {
                        music_colour(m.rhythm, row, k.led, t)
                    } else {
                        m.background.map_or([0; 3], |b| {
                            let p = u32::from(m.background_brightness.min(100));
                            music_colour(b, row, k.led, t).map(|v| (u32::from(v) * p / 100) as u8)
                        })
                    }
                }
                e => match e.animated() {
                    Some(a) => realtime::colour(a, style, self.seed, tick, (i, k.led, row, col)),
                    None => [0; 3],
                },
            };
            out.keys.insert(k.id.to_owned(), Rgb(c[0], c[1], c[2]));
        }
        out
    }
}

/// Bars of a spectrum on the `row_col` grid, as the music effects draw them:
/// a key is lit when its band's bar reaches its row, counted from the bottom.
/// `lit` gets the key's row (0 at the top) and column; the other keys take
/// `unlit`.
pub fn spectrum(
    levels: &[f32; BANDS],
    mut lit: impl FnMut(usize, usize) -> [u8; 3],
    unlit: [u8; 3],
) -> PerKeyColors {
    let mut out = PerKeyColors::default();
    for k in ANSI.iter() {
        let (row, col) = grid(k.led);
        let c = if bar_height(levels[col]) > ROWS - 1 - row {
            lit(row, col)
        } else {
            unlit
        };
        out.keys.insert(k.id.to_owned(), Rgb(c[0], c[1], c[2]));
    }
    out
}

/// Rows of the grid the bars climb.
pub const SPECTRUM_ROWS: usize = ROWS;

/// Number of lit rows (0..=6) for a band level 0..=1.
fn bar_height(level: f32) -> usize {
    (level.clamp(0.0, 1.0) * ROWS as f32).round() as usize
}

/// Fully saturated colour of hue `h` degrees, at full value.
pub fn hue_rgb(h: f32) -> [u8; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    [r, g, b].map(|v: f32| (v * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SILENCE: [f32; BANDS] = [0.0; BANDS];

    #[test]
    fn row_col_covers_the_layout_and_matches_its_rows() {
        for k in &ANSI {
            let (row, _) = grid(k.led);
            assert_eq!(row, usize::from(k.row), "{}", k.id);
        }
        assert_eq!(ROW_COL.len(), ANSI.len());
    }

    /// Rows measured in the capture: LEDs sharing a Rainbow Wave curve.
    #[test]
    fn rainbow_rows_match_the_capture_groups() {
        let groups: [&[u8]; 6] = [
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 119],
            &[19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 103, 117],
            &[37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 67, 118],
            &[55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 85, 121],
            &[73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 101],
            &[91, 92, 93, 94, 95, 96, 98, 99, 100, 102],
        ];
        for (row, leds) in groups.iter().enumerate() {
            for led in *leds {
                assert_eq!(grid(*led).0, row, "LED {led}");
            }
        }
    }

    /// Capture: a white strip over the first column of cells lights the
    /// first column of keys, each key its own cell.
    #[test]
    fn ambilight_takes_each_key_from_its_cell() {
        let mut e = Engine::new(PcEffect::Ambilight, 1);
        let mut cells = [[0; 3]; SCREEN_CELLS];
        for row in 0..SCREEN_ROWS {
            cells[row * SCREEN_COLS] = [0xFF, 0xFF, 0xFF];
        }
        cells[5 * SCREEN_COLS + 17] = [0x12, 0x34, 0x56];
        e.set_screen(cells);
        let f = e.frame(0.0, &SILENCE);
        assert_eq!(f.keys["Esc"], Rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(f.keys["ControlLeft"], Rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(f.keys["F1"], Rgb(0, 0, 0));
        // LED 102 is at row 5, column 17.
        let right = ANSI.iter().find(|k| k.led == 102).unwrap();
        assert_eq!(f.keys[right.id], Rgb(0x12, 0x34, 0x56));
    }

    #[test]
    fn static_on_is_the_captured_red_everywhere() {
        let f = Engine::new(PcEffect::StaticOn, 1).frame(0.0, &SILENCE);
        assert_eq!(f.keys.len(), 81);
        assert!(f.keys.values().all(|c| *c == Rgb(0xFE, 0, 0)));
    }

    fn music(m: MusicStyle) -> Engine {
        let mut e = Engine::new(PcEffect::Music, 1);
        e.set_music(m);
        e
    }

    #[test]
    fn bars_rise_from_the_bottom_row() {
        let mut levels = SILENCE;
        levels[0] = 2.0 / 6.0;
        let f = music(MusicStyle {
            amplitude: 100,
            ..MusicStyle::default()
        })
        .frame(0.0, &levels);
        // Column 0 of row_col: Ctrl (row 5), Shift (row 4) lit, CapsLock (row 3) dark.
        let lit = |id: &str| f.get(id) != Rgb(0, 0, 0);
        assert!(lit("ControlLeft") && lit("ShiftLeft"));
        assert!(!lit("CapsLock") && !lit("Esc"));
        assert!(!lit("MetaLeft"), "column 1 is silent");
    }

    /// Frames of the capture: Rhythm Blue over Green at 52 %.
    #[test]
    fn background_is_scaled_and_bars_are_full() {
        let mut levels = SILENCE;
        levels[0] = 1.0;
        let f = music(MusicStyle {
            rhythm: MusicColour::Blue,
            background: Some(MusicColour::Green),
            background_brightness: 52,
            amplitude: 100,
        })
        .frame(0.0, &levels);
        assert_eq!(f.get("Esc"), Rgb(0, 0, 0xFE));
        assert_eq!(f.get("F1"), Rgb(0, 0x84, 0));
    }

    #[test]
    fn rainbow_bars_are_red_at_the_bottom_and_magenta_on_top() {
        let f = music(MusicStyle {
            rhythm: MusicColour::Rainbow,
            amplitude: 100,
            ..MusicStyle::default()
        })
        .frame(0.0, &[1.0; BANDS]);
        assert_eq!(f.get("ControlLeft"), Rgb(0xFE, 0, 0));
        assert_eq!(f.get("Esc"), Rgb(0xFE, 0, 0xFE));
    }

    #[test]
    fn gradient_covers_every_led_and_turns() {
        assert!(
            ANSI.iter()
                .all(|k| GRADIENT.iter().any(|(l, _)| *l == k.led))
        );
        let a = music_colour(MusicColour::Gradient, 0, 1, 0.0);
        let b = music_colour(MusicColour::Gradient, 0, 1, 0.5);
        assert_ne!(a, b);
    }

    #[test]
    fn spectrum_cycle_moves_in_5_degree_steps() {
        assert_eq!(
            music_colour(MusicColour::SpectrumCycle, 0, 1, 0.0),
            [255, 0, 0]
        );
        // 320°/s: 15.6 ms per step.
        assert_eq!(
            music_colour(MusicColour::SpectrumCycle, 0, 1, 0.01),
            [255, 0, 0]
        );
        assert_eq!(
            music_colour(MusicColour::SpectrumCycle, 0, 1, 0.02),
            [255, 21, 0]
        );
    }
}
