//! The animations of the board's lights, for the drawing: the board plays
//! them by itself and says nothing of them. Times, hues and brightness were
//! measured on films of a GoXLR Mini with firmware 1.2.1.49.

use super::pages::FADERS;
use super::{Goxlr, lighting};
use eframe::egui::Color32;
use serde_json::{Value, json};

/// A light that is off.
pub const DARK: Color32 = Color32::from_gray(18);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    None,
    Retro,
    Bright,
    Dark,
    Simple,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fall {
    Up,
    Down,
    Off,
}

/// What the board was told to play.
#[derive(Debug, Clone, Copy)]
struct Look {
    mode: Mode,
    fall: Fall,
    /// The two modifiers, from 0 to 100.
    mods: [i64; 2],
    /// How much slower the board plays, for what the faders show.
    load: f64,
}

/// Where each animation of the board is. Each has its own clock, which stops
/// while another plays and goes on from there: the board never starts one
/// again and does not say where it is. The user can, with the board stopped
/// ([`Clocks::hold`]), so that being quick does not matter.
#[derive(Debug, Clone, Default)]
pub struct Clocks {
    playing: Option<(Look, f64)>,
    /// Turns of the wheel, drops fallen and times the buttons went out.
    hue: [f64; 5],
    fallen: [f64; 5],
    out: f64,
    /// Turns since the user said where each was, and how much quicker than
    /// measured the board then proved to be.
    told: [Option<f64>; 5],
    quicker: f64,
    /// Stopped with the board, and the hue they had come to.
    still: Option<f64>,
}

/// What the lights do at one moment.
#[derive(Debug, Clone, Copy)]
pub struct Animation {
    look: Look,
    hue: f64,
    fallen: f64,
    out: f64,
}

/// How long, in seconds, the clocks are good for with the app closed.
const AWAY: f64 = 900.0;

/// Turns after which the user's word also tells how quick the board is, and
/// how much it can differ from the one measured.
const LEARNT: std::ops::Range<f64> = 20.0..60.0;
const QUICKER: f64 = 0.02;
/// Turns the two can drift apart meanwhile.
const DRIFTED: f64 = 0.27;

/// Places in the row of lights the rainbow runs along: the faders, their
/// buttons, bleep, cough, the logo.
const BUTTONS: usize = 4;
const LOGO: usize = 11;

/// How strong the red, green and blue of the board look together, measured
/// on films of known colours: its yellow is an orange.
const STRONG: [f32; 3] = [1.0, 0.5, 0.5];

/// A hue as the board's lights show it, as bright as the screen can. At half
/// its value a light is much brighter than half a screen, so what is between
/// two colours is not where it is on a wheel.
pub fn wheel(hue: f64) -> Color32 {
    let mut shown = lighting::on_wheel(hue.rem_euclid(1.0) as f32, 1.0).map(f32::from);
    for (part, strong) in shown.iter_mut().zip(STRONG) {
        *part = (*part / 255.0).powf(1.0 / 2.2) * strong;
    }
    let most = shown.into_iter().fold(0.0, f32::max);
    let [red, green, blue] = shown.map(|part| (part / most * 255.0).round() as u8);
    Color32::from_rgb(red, green, blue)
}

fn dim(colour: Color32, light: f64) -> Color32 {
    colour.lerp_to_gamma(Color32::BLACK, (1.0 - light) as f32)
}

impl Look {
    fn of(g: &Goxlr) -> Self {
        let at = |name: &str| format!("/lighting/animation/{name}");
        let styles = FADERS.map(|f| g.text(&format!("/lighting/faders/{f}/style")));
        Self::new(
            g.text(&at("mode")),
            g.text(&at("waterfall_direction")),
            ["mod1", "mod2"].map(|name| g.number(&at(name))),
            styles,
        )
    }

    /// Answering us slows it too, more if it has more to show.
    fn asked(mut self) -> Self {
        self.load *= 1.008 + 0.045 * (self.load - 1.0);
        self
    }

    fn new(mode: &str, waterfall: &str, mods: [i64; 2], styles: [&str; 4]) -> Self {
        // Measured with the four alike [hypothesis: each counts for itself].
        let slower = styles.map(|style| match style {
            "GradientMeter" => 1.135,
            "Meter" => 0.23,
            "Gradient" => 0.174,
            _ => 0.0,
        });
        Self {
            mode: match mode {
                "RetroRainbow" => Mode::Retro,
                "RainbowBright" => Mode::Bright,
                "RainbowDark" => Mode::Dark,
                "Simple" => Mode::Simple,
                _ => Mode::None,
            },
            fall: match waterfall {
                "Up" => Fall::Up,
                "Off" => Fall::Off,
                _ => Fall::Down,
            },
            mods: mods.map(|n| n.clamp(0, 100)),
            load: 1.0 + slower.iter().sum::<f64>() / 4.0,
        }
    }

    /// Turns of the wheel in a second: whole steps of the first modifier.
    fn speed(&self) -> f64 {
        let steps = 7 * self.mods[0] / 100;
        let turns = match self.mode {
            Mode::Retro => 0.04713 * steps.max(1) as f64,
            Mode::Bright | Mode::Dark => 0.04467 * (4 + steps) as f64,
            Mode::None | Mode::Simple => 0.0,
        };
        turns / self.load
    }

    /// How far on the wheel the logo is from the first place.
    fn logo(&self) -> f64 {
        match self.mode {
            Mode::Bright | Mode::Dark => along(*self, LOGO),
            _ => 0.0,
        }
    }

    /// Seconds from a drop to the next.
    fn each_drop(&self) -> f64 {
        let each = if self.mode == Mode::Simple {
            1.768
        } else {
            1.868
        };
        each * self.load
    }

    /// Seconds between two times the buttons go out.
    fn each_out(&self) -> f64 {
        (3.82 + 0.0585 * self.mods[0] as f64) * self.load
    }
}

impl Clocks {
    /// To be told often, and at once when the settings change: `time` is the
    /// board's.
    pub fn follow(g: &Goxlr, mut clocks: Self, time: f64) -> Self {
        let look = g.settings.is_some().then(|| Look::of(g));
        clocks.go(look.map(Look::asked), time);
        clocks
    }

    /// What to write when the app closes, if the user said where the board
    /// was: `at` is the time of day, in seconds.
    pub fn kept(&self, at: f64) -> Option<Value> {
        self.playing?;
        self.told.iter().any(Option::is_some).then(|| {
            json!({
                "at": at,
                "hue": self.hue,
                "fallen": self.fallen,
                "out": self.out,
                "told": self.told,
                "quicker": self.quicker,
            })
        })
    }

    /// From what was written: the board went on by itself, with nobody
    /// asking it anything.
    pub fn resume(g: &Goxlr, kept: &Value, at: f64, time: f64) -> Self {
        Self::after(kept, Look::of(g), at, time).unwrap_or_default()
    }

    fn after(kept: &Value, look: Look, at: f64, time: f64) -> Option<Self> {
        let numbers = |name: &str| {
            let mut all = [None; 5];
            for (to, from) in all.iter_mut().zip(kept[name].as_array()?) {
                *to = from.as_f64();
            }
            Some(all)
        };
        let quicker = kept["quicker"].as_f64()?.clamp(-QUICKER, QUICKER);
        let away = at - kept["at"].as_f64()?;
        if !(0.0..AWAY).contains(&away) {
            // Too long ago: only the pace is still good.
            return Some(Self {
                quicker,
                ..Self::default()
            });
        }
        Some(Self {
            playing: Some((look, time - away)),
            hue: numbers("hue")?.map(Option::unwrap_or_default),
            fallen: numbers("fallen")?.map(Option::unwrap_or_default),
            out: kept["out"].as_f64()?,
            told: numbers("told")?,
            quicker,
            still: None,
        })
    }

    /// Without a look the board is not ours, and nothing is known of it.
    fn go(&mut self, look: Option<Look>, time: f64) {
        let Some(look) = look else {
            *self = Self::default();
            return;
        };
        if let Some((was, since)) = self.playing.filter(|_| self.still.is_none()) {
            let gone = (time - since).max(0.0) * (1.0 + self.quicker);
            let mode = was.mode as usize;
            self.hue[mode] = (self.hue[mode] + gone * was.speed()).rem_euclid(1.0);
            if let Some(turns) = &mut self.told[mode] {
                *turns += gone * was.speed();
            }
            // Without the waterfall the drops stop where they are.
            if was.fall != Fall::Off {
                self.fallen[mode] = (self.fallen[mode] + gone / was.each_drop()).rem_euclid(1.0);
            }
            if was.mode == Mode::Simple {
                self.out = (self.out + gone / was.each_out()).rem_euclid(1.0);
            }
        }
        self.playing = Some((look, time));
    }

    pub fn now(&self) -> Option<Animation> {
        self.playing.map(|(look, _)| Animation {
            look,
            hue: self.hue[look.mode as usize],
            fallen: self.fallen[look.mode as usize],
            out: self.out,
        })
    }

    /// The board is being stopped: the clocks too, until they are told where
    /// it is.
    pub fn hold(&mut self) {
        self.still = self.now().map(|now| now.hue);
    }

    pub fn is_still(&self) -> bool {
        self.still.is_some()
    }

    /// The stopped board shows its logo in this hue, 0 to 1.
    pub fn set_logo(&mut self, hue: f64) {
        if let Some((look, _)) = self.playing {
            self.hue[look.mode as usize] = (hue - look.logo()).rem_euclid(1.0);
        }
    }

    /// How far its drops have fallen, 0 to 1.
    pub fn set_fallen(&mut self, fallen: f64) {
        if let Some((look, _)) = self.playing {
            self.fallen[look.mode as usize] = fallen.rem_euclid(1.0);
        }
    }

    /// The board has just gone on: from now on the drawn one goes with it.
    pub fn go_on(&mut self, time: f64) {
        let (Some(before), Some((look, since))) = (self.still.take(), &mut self.playing) else {
            return;
        };
        *since = time;
        let mode = look.mode as usize;
        // Told again after a while, how far off we were is how much quicker
        // or slower it goes: not after a moment, when the user's eye counts
        // more, nor after so long that it may be a whole turn off.
        if let Some(turns) = self.told[mode].filter(|turns| LEARNT.contains(turns)) {
            let off = (self.hue[mode] - before + 0.5).rem_euclid(1.0) - 0.5;
            // Further off, it was not only the pace.
            if off.abs() < DRIFTED {
                let quicker = (1.0 + self.quicker) * (1.0 + off / turns) - 1.0;
                self.quicker = quicker.clamp(-QUICKER, QUICKER);
            }
        }
        self.told[mode] = Some(0.0);
    }
}

/// How far along the wheel a place of the row is.
fn along(look: Look, place: usize) -> f64 {
    place as f64 * (0.012 + 0.00063 * look.mods[1] as f64)
}

impl Animation {
    pub fn moves(&self) -> bool {
        self.look.mode != Mode::None
    }

    fn rainbow(&self) -> bool {
        matches!(self.look.mode, Mode::Bright | Mode::Dark)
    }

    /// The lights beside a muted fader stay as they were.
    pub fn covers_mute(&self) -> bool {
        self.rainbow() || self.look.mode == Mode::Retro
    }

    /// The two colours of everything in the retro rainbow, always opposite.
    pub fn both(&self) -> Option<[Color32; 2]> {
        (self.look.mode == Mode::Retro).then(|| [wheel(self.hue), wheel(self.hue + 0.5)])
    }

    /// Of a rainbow with a hue for every place.
    pub fn turns(&self) -> bool {
        self.covers_mute()
    }

    /// The hue of the logo, 0 to 1.
    pub fn logo_hue(&self) -> f64 {
        (self.hue + self.look.logo()).rem_euclid(1.0)
    }

    /// How far the drops have fallen, 0 to 1, if there are.
    pub fn drops(&self) -> Option<f64> {
        let some =
            self.look.fall != Fall::Off && (self.rainbow() || self.look.mode == Mode::Simple);
        some.then_some(self.fallen)
    }

    /// They go up instead.
    pub fn rises(&self) -> bool {
        self.look.fall == Fall::Up
    }

    fn hue_at(&self, place: usize) -> f64 {
        along(self.look, place) + self.hue
    }

    /// A light beside a fader: `place` from 0 at the bottom to 1 at the top,
    /// `lit` when under the fader or the sound, `own` its colour without
    /// animations.
    pub fn light(&self, fader: usize, place: f32, lit: bool, own: Color32) -> Color32 {
        if self.look.mode == Mode::None {
            return own;
        }
        if let Some([above, under]) = self.both() {
            return if lit { under } else { above };
        }
        if self.look.fall == Fall::Off {
            return match self.look.mode {
                Mode::Simple => own,
                _ => wheel(self.hue_at(fader) + if lit { 0.0 } else { 0.5 }),
            };
        }
        if !lit || own == DARK && self.look.mode == Mode::Simple {
            return DARK;
        }
        // One drop after the other goes through all the column, lighting what
        // it meets, which then fades until the next.
        let place = f64::from(place);
        let gone = if self.look.fall == Fall::Up {
            place
        } else {
            1.0 - place
        };
        let since = (self.fallen - gone).rem_euclid(1.0);
        let light = 1.0 - 0.62 * since.powf(1.5);
        if self.look.mode == Mode::Simple {
            return dim(own, light);
        }
        // The hue is the one of when the drop passed.
        let mod2 = self.look.mods[1] as f64 / 100.0;
        let apart = 0.2 + 0.16 * mod2 * mod2;
        let passed = self.hue - since * self.look.each_drop() * self.look.speed();
        dim(wheel(fader as f64 * apart + passed), light)
    }

    /// A button, the mute ones first: `active` when it shows its first
    /// colour, `own` its colour without animations.
    pub fn button(&self, n: usize, active: bool, own: Color32) -> Color32 {
        match self.look.mode {
            Mode::None | Mode::Retro => own,
            Mode::Bright | Mode::Dark if active => Color32::WHITE,
            Mode::Bright => wheel(self.hue_at(BUTTONS + n)),
            Mode::Dark => dim(wheel(self.hue_at(BUTTONS + n)), 0.7),
            // All together they go out for a moment.
            Mode::Simple => {
                let from = ((self.out + 0.5).rem_euclid(1.0) - 0.5) * self.look.each_out();
                dim(own, 1.0 - 1.0 / (1.0 + (from / 0.25).powi(2)))
            }
        }
    }

    pub fn logo(&self, own: Color32) -> Color32 {
        match self.both() {
            Some([one, _]) => one,
            None if self.rainbow() => wheel(self.hue_at(LOGO)),
            None => own,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: Color32 = Color32::from_rgb(0, 0, 255);

    fn look(mode: &str, waterfall: &str, mods: [i64; 2]) -> Option<Look> {
        Some(Look::new(mode, waterfall, mods, ["TwoColour"; 4]))
    }

    fn show(mode: &str, waterfall: &str, mods: [i64; 2], time: f64) -> Animation {
        let mut clocks = Clocks::default();
        for time in [0.0, time] {
            clocks.go(look(mode, waterfall, mods), time);
        }
        clocks.now().unwrap()
    }

    fn near(a: Color32, b: Color32) -> bool {
        let pairs = a.to_array().into_iter().zip(b.to_array());
        pairs.into_iter().all(|(a, b)| a.abs_diff(b) <= 3)
    }

    #[test]
    fn without_animations_everything_is_as_chosen() {
        let still = show("None", "Down", [50, 50], 3.0);
        assert!(!still.moves());
        assert_eq!(still.light(1, 0.4, true, OWN), OWN);
        assert_eq!(still.button(0, true, OWN), OWN);
        assert_eq!(still.logo(OWN), OWN);
    }

    #[test]
    fn the_retro_rainbow_turns_two_opposite_colours() {
        let at = |mod1, time| show("RetroRainbow", "Down", [mod1, 0], time);
        // Measured: about seven seconds for a turn in the middle.
        let turn = 1.0 / at(50, 0.0).look.speed();
        assert!((6.0..7.5).contains(&turn), "{turn}");
        let [one, two] = at(50, 1.0).both().unwrap();
        assert!(!near(one, two));
        let half = at(50, 1.0 + turn / 2.0).both().unwrap();
        assert!(near(half[0], two) && near(half[1], one));
        // The same in every column and place: only the fader divides them.
        assert_eq!(at(50, 1.0).light(0, 0.1, true, OWN), two);
        assert_eq!(at(50, 1.0).light(3, 0.6, true, OWN), two);
        assert_eq!(at(50, 1.0).light(3, 0.9, false, OWN), one);
        assert_eq!(at(50, 1.0).logo(OWN), one);
    }

    #[test]
    fn drops_run_through_the_columns() {
        for (waterfall, before, after) in [("Down", 0.9, 0.5), ("Up", 0.5, 0.9)] {
            for (mode, each) in [("Simple", 1.768), ("RainbowBright", 1.868)] {
                let light = |place: f32, time| {
                    let [r, g, b, _] = show(mode, waterfall, [0, 0], time)
                        .light(0, place, true, OWN)
                        .to_array();
                    r.max(g).max(b)
                };
                // The drop is at the first place, and 0.4 of the way later
                // at the other.
                let start = if waterfall == "Down" { 0.1 } else { 0.5 };
                let time = each * (10.0 + start) + 0.01;
                assert!(light(before, time) > 245, "{mode} {waterfall}");
                assert!(light(after, time) < 215, "{mode} {waterfall}");
                assert!(light(after, time + each * 0.4) > 245);
                assert!(light(before, time + each * 0.95) < 125, "nearly out");
            }
        }
    }

    #[test]
    fn nothing_falls_above_the_fader() {
        let falling = |mode| show(mode, "Down", [0, 0], 1.0).light(2, 0.9, false, OWN);
        assert_eq!((falling("Simple"), falling("RainbowBright")), (DARK, DARK));
        // Standing still, it is lit there too, in the opposite hue.
        let still = show("RainbowBright", "Off", [0, 0], 1.0);
        let [under, above] = [true, false].map(|lit| still.light(2, 0.9, lit, OWN));
        assert!(above != DARK && !near(under, above));
        assert_eq!(still.light(2, 0.1, true, OWN), under);
        let simple = show("Simple", "Off", [0, 0], 1.0);
        assert_eq!(simple.light(2, 0.9, false, OWN), OWN);
    }

    #[test]
    fn buttons_follow_the_rainbow_unless_active() {
        let bright = |mods, time| show("RainbowBright", "Off", mods, time);
        assert_eq!(bright([0, 0], 1.0).button(2, true, OWN), Color32::WHITE);
        // The first modifier is the speed, the second how far apart they are.
        let turn = 1.0 / bright([100, 0], 0.0).look.speed();
        let at = |time| bright([100, 0], time).button(0, false, OWN);
        assert!(near(at(1.0), at(1.0 + turn)) && !near(at(1.0), at(1.0 + turn / 2.0)));
        let apart = |mod2| along(bright([0, mod2], 1.0).look, 2);
        assert!(apart(0) < 0.03 && apart(100) > 0.14);
        let dark = show("RainbowDark", "Off", [0, 0], 1.0);
        assert_ne!(
            dark.button(0, false, OWN),
            bright([0, 0], 1.0).button(0, false, OWN)
        );
        assert_eq!(
            dark.light(0, 0.2, true, OWN),
            bright([0, 0], 1.0).light(0, 0.2, true, OWN),
            "only the buttons are darker"
        );
    }

    #[test]
    fn every_animation_goes_on_from_where_it_was() {
        let mut clocks = Clocks::default();
        let mut hue = |mode, mods, time| {
            clocks.go(look(mode, "Down", mods), time);
            clocks.now().unwrap().hue
        };
        hue("RainbowBright", [0, 0], 0.0);
        let left = hue("RetroRainbow", [0, 0], 3.0);
        assert_eq!(left, 0.0, "the other has its own");
        assert!((hue("RainbowBright", [0, 0], 50.0) - 3.0 * 0.17868).abs() < 1e-3);
        // Another speed starts from the same hue.
        let before = hue("RainbowBright", [100, 0], 51.0);
        assert!((before - 4.0 * 0.17868).abs() < 1e-3);
        assert!((hue("RainbowBright", [100, 0], 51.1) - before - 0.0491).abs() < 1e-3);
    }

    #[test]
    fn the_board_is_as_quick_as_measured() {
        let turn = |mode, mod1, style| 1.0 / Look::new(mode, "Down", [mod1, 0], [style; 4]).speed();
        for (mode, mod1, style, seconds) in [
            ("RainbowBright", 0, "TwoColour", 5.597),
            ("RainbowBright", 0, "Gradient", 6.573),
            ("RainbowBright", 0, "GradientMeter", 11.95),
            ("RainbowBright", 0, "Meter", 6.883),
            ("RainbowBright", 25, "Meter", 5.492),
            ("RainbowBright", 50, "Meter", 3.914),
            ("RainbowBright", 100, "Meter", 2.514),
            ("RetroRainbow", 0, "Meter", 26.07),
            ("RetroRainbow", 50, "Meter", 8.709),
            ("RetroRainbow", 100, "Meter", 3.738),
        ] {
            let ours: f64 = turn(mode, mod1, style);
            assert!(
                (ours / seconds - 1.0).abs() < 0.006,
                "{mode} {mod1} {style}: {ours}"
            );
        }
    }

    /// The board is seen stopped at `time`, its logo in `hue`.
    fn told(clocks: &mut Clocks, hue: f64, time: f64) {
        clocks.hold();
        clocks.set_logo(hue);
        clocks.go_on(time);
    }

    #[test]
    fn the_user_says_where_the_real_one_is() {
        for mode in ["RainbowBright", "RainbowDark", "RetroRainbow"] {
            let mut clocks = Clocks::default();
            clocks.go(look(mode, "Down", [0, 100]), 7.0);
            clocks.hold();
            clocks.set_logo(1.0 / 3.0);
            clocks.set_fallen(0.4);
            // However long the user takes, nothing moves.
            clocks.go(look(mode, "Down", [0, 100]), 90.0);
            let now = clocks.now().unwrap();
            assert!(near(now.logo(OWN), Color32::GREEN), "{mode}");
            assert!((now.logo_hue() - 1.0 / 3.0).abs() < 1e-9 && now.fallen == 0.4);
            assert_eq!(now.drops().is_some(), mode != "RetroRainbow");
            clocks.go_on(95.0);
            clocks.go(look(mode, "Down", [0, 100]), 96.0);
            let gone = clocks.now().unwrap().logo_hue() - 1.0 / 3.0;
            let speed = look(mode, "Down", [0, 100]).unwrap().speed();
            assert!((gone - speed).abs() < 1e-9, "{mode}: one second");
        }
        let mut clocks = Clocks::default();
        clocks.go(look("RainbowBright", "Down", [0, 0]), 7.0);
        clocks.hold();
        clocks.go(None, 8.0);
        assert!(clocks.now().is_none(), "another program has the board");
        assert!(!clocks.is_still());
    }

    #[test]
    fn hues_look_as_they_were_filmed() {
        // Told, and seen on the logo by the camera.
        for (told, seen) in [
            (0.0, 0.0),
            (0.205, 0.09),
            (0.245, 0.13),
            (1.0 / 3.0, 1.0 / 3.0),
            (0.5, 0.51),
            (0.7075, 0.81),
            (0.75, 0.88),
        ] {
            let [red, green, blue, _] = wheel(told).to_array();
            let (hue, _) = lighting::place_on_wheel([red, green, blue]);
            assert!((hue - seen).abs() < 0.04, "{told}: {hue}");
        }
    }

    #[test]
    fn drops_wait_without_the_waterfall() {
        let mut clocks = Clocks::default();
        let mut fallen = |waterfall, time| {
            clocks.go(look("RainbowBright", waterfall, [0, 0]), time);
            clocks.now().unwrap().fallen
        };
        fallen("Down", 0.0);
        let left = fallen("Off", 1.0);
        assert!(left > 0.4 && fallen("Down", 5.0) == left);
    }
    #[test]
    fn told_twice_it_learns_the_pace() {
        let bright = look("RainbowBright", "Down", [0, 0]);
        let turn = 1.0 / bright.unwrap().speed();
        // This board takes 1% longer: 25 turns of it, then 25 more.
        let real = turn * 1.01;
        let mut clocks = Clocks::default();
        clocks.go(bright, 0.0);
        told(&mut clocks, 0.3, 0.0);
        let start = clocks.hue[Mode::Bright as usize];
        clocks.go(bright, real * 25.0);
        let off = |clocks: &Clocks| {
            let off = clocks.hue[Mode::Bright as usize] - start;
            ((off + 0.5).rem_euclid(1.0) - 0.5).abs()
        };
        assert!(off(&clocks) > 0.2);
        told(&mut clocks, 0.3, real * 25.0);
        clocks.go(bright, real * 50.0);
        assert!(off(&clocks) < 0.02, "{}", off(&clocks));
    }

    #[test]
    fn closing_the_app_does_not_lose_the_board() {
        let bright = look("RainbowBright", "Down", [0, 0]).unwrap();
        let mut clocks = Clocks::default();
        clocks.go(Some(bright.asked()), 3.0);
        assert!(clocks.kept(1000.0).is_none(), "nobody said where it was");
        told(&mut clocks, 0.3, 3.0);
        let hue = clocks.now().unwrap().hue;
        let kept = clocks.kept(1000.0).unwrap();
        let kept: Value = serde_json::from_str(&kept.to_string()).unwrap();

        // Closed for 100 seconds, then the board is ours again.
        let mut again = Clocks::after(&kept, bright, 1100.0, 2.0).unwrap();
        again.go(Some(bright.asked()), 2.0);
        let off = again.now().unwrap().hue - (hue + 100.0 * bright.speed());
        assert!((off - off.round()).abs() < 1e-6, "{off}");
        assert!(again.told[Mode::Bright as usize].unwrap() > 17.0);

        for at in [999.0, 1000.0 + AWAY] {
            let late = Clocks::after(&kept, bright, at, 2.0).unwrap();
            assert!(late.now().is_none() && late.told == [None; 5]);
        }
        assert!(Clocks::after(&json!({}), bright, 1100.0, 2.0).is_none());
    }

    #[test]
    fn simple_puts_the_buttons_out_for_a_moment() {
        for (mod1, each) in [(0, 3.82), (50, 6.745), (100, 9.67)] {
            let at = |time| show("Simple", "Off", [mod1, 0], time).button(0, false, OWN);
            assert!(at(each * 3.0).b() < 10, "{mod1}");
            assert!(at(each * 3.5).b() > 245, "{mod1}");
            assert!(at(each * 4.0).b() < 10, "{mod1}");
        }
        assert_eq!(show("Simple", "Off", [0, 0], 3.82).logo(OWN), OWN);
    }
}
