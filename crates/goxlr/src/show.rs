//! The effects of the lights, played by the program. No I/O.
//!
//! The board can play them by itself, but it goes on from where it stopped
//! the last time, does not say where that is and cannot be told to start
//! again. Played from here they always start alike, and who draws the board
//! shows the same moment. Speeds and hues are those of the board, measured
//! on films of a GoXLR Mini with firmware 1.2.1.49.

use crate::lights::{Animation, AnimationMode as Mode, Colour, Lights, Waterfall};
use crate::protocol::Light;
use std::time::Instant;

/// Places in the row of lights the rainbow runs along: the faders, their
/// buttons, bleep, cough, the logo.
const BUTTONS: usize = 4;
const LOGO: usize = 11;
const WHITE: Colour = Colour([255; 3]);
/// How bright the buttons of the dark rainbow are.
pub const DARKER: f64 = 0.7;

/// Who the colours are for: lights and screens show the same numbers in
/// different ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eye {
    Board,
    Screen,
}

/// The screen's curve: half the value is far less than half the light.
const CURVE: f64 = 2.2;
/// How strong the red, green and blue of the board look together: its
/// yellow is an orange.
const STRONG: [f64; 3] = [1.0, 0.5, 0.5];

impl Eye {
    /// A hue, 0 to 1, as bright as it can be.
    pub fn wheel(self, hue: f64) -> Colour {
        let ramp = [0.0, 4.0, 2.0].map(|shift| {
            let ramp = ((hue * 6.0 + shift).rem_euclid(6.0) - 3.0).abs() - 1.0;
            ramp.clamp(0.0, 1.0)
        });
        let shown = match self {
            Eye::Board => ramp,
            Eye::Screen => {
                let mut seen = ramp.map(|part| part.powf(1.0 / CURVE));
                for (part, strong) in seen.iter_mut().zip(STRONG) {
                    *part *= strong;
                }
                let most = seen.into_iter().fold(0.0, f64::max);
                seen.map(|part| part / most)
            }
        };
        Colour(shown.map(|part| (part * 255.0).round() as u8))
    }

    /// `light` is how bright it looks, 0 to 1.
    pub fn dim(self, Colour(rgb): Colour, light: f64) -> Colour {
        let light = match self {
            Eye::Board => light.powf(CURVE),
            Eye::Screen => light,
        };
        Colour(rgb.map(|part| (f64::from(part) * light).round() as u8))
    }
}

/// How far each movement of an effect is, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Phase {
    /// The turn of the wheel.
    pub hue: f64,
    /// The wave along the faders.
    pub fallen: f64,
    /// Between two times the buttons go out.
    pub out: f64,
}

/// Where every effect starts: the first fader red, the wave at its start,
/// the buttons lit.
impl Default for Phase {
    fn default() -> Self {
        Self {
            hue: 0.0,
            fallen: 0.0,
            out: 0.5,
        }
    }
}

/// Turns of the wheel in a second.
fn speed(a: &Animation) -> f64 {
    let steps = 7.0 * f64::from(a.modifiers[0].min(100)) / 100.0;
    match a.mode {
        Mode::RetroRainbow => 0.04713 * steps.max(1.0),
        Mode::RainbowBright | Mode::RainbowDark => 0.04467 * (4.0 + steps),
        Mode::Simple | Mode::None => 0.0,
    }
}

/// Seconds between two waves.
const WAVE: f64 = 1.868;

/// Seconds between two times the buttons go out.
fn each_out(a: &Animation) -> f64 {
    3.82 + 0.0585 * f64::from(a.modifiers[0].min(100))
}

impl Phase {
    #[must_use]
    fn after(self, a: &Animation, seconds: f64) -> Self {
        let on = |from: f64, by: f64| (from + by).rem_euclid(1.0);
        Self {
            hue: on(self.hue, seconds * speed(a)),
            fallen: on(self.fallen, seconds / WAVE),
            out: on(self.out, seconds / each_out(a)),
        }
    }

    /// How bright the wave leaves a light `along` its way, 0 to 1.
    pub fn wave(&self, along: f64) -> f64 {
        0.66 + 0.34 * ((self.fallen - along) * std::f64::consts::TAU).cos()
    }
}

/// The time of the effect in use, the same for the board and its drawing.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    playing: Animation,
    phase: Phase,
    at: Instant,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            playing: Animation::default(),
            phase: Phase::default(),
            at: Instant::now(),
        }
    }
}

impl Clock {
    /// Another effect starts from the beginning; another speed goes on from
    /// there.
    pub fn follow(&mut self, new: Animation, at: Instant) {
        let same = |a: &Animation| (a.mode, a.waterfall);
        self.phase = if same(&new) == same(&self.playing) {
            self.at(at)
        } else {
            Phase::default()
        };
        self.playing = new;
        self.at = at;
    }

    pub fn at(&self, at: Instant) -> Phase {
        let gone = at.saturating_duration_since(self.at).as_secs_f64();
        self.phase.after(&self.playing, gone)
    }

    /// Where `wanted` is, which the board may not have yet.
    pub fn of(&self, wanted: &Animation, at: Instant) -> Phase {
        let mut clock = *self;
        clock.follow(*wanted, at);
        clock.phase
    }
}

impl Lights {
    /// The lights at one moment of their effect, with nothing left for the
    /// board to play.
    #[must_use]
    pub fn shown(mut self, phase: &Phase, eye: Eye) -> Self {
        let a = std::mem::take(&mut self.animation);
        let spread = f64::from(a.modifiers[1].min(100)) / 100.0;
        let place = |n: usize| phase.hue + n as f64 * (0.012 + 0.063 * spread);
        // The wave runs from the first end to the second, half a wave later.
        let ends = match a.waterfall {
            Waterfall::Down => Some([0.0, 0.5]),
            Waterfall::Up => Some([0.5, 0.0]),
            Waterfall::Off => None,
        };
        match a.mode {
            Mode::None => {}
            Mode::RetroRainbow => {
                let both = [0.0, 0.5].map(|half| eye.wheel(phase.hue + half));
                self.accent = both[0];
                for button in &mut self.buttons {
                    button.colours = both;
                }
                for fader in &mut self.faders {
                    fader.colours = both;
                }
            }
            Mode::RainbowBright | Mode::RainbowDark => {
                self.accent = eye.wheel(place(LOGO));
                for (n, button) in self.buttons.iter_mut().enumerate() {
                    let colour = eye.wheel(place(BUTTONS + n));
                    let light = if a.mode == Mode::RainbowDark {
                        DARKER
                    } else {
                        1.0
                    };
                    button.colours = [WHITE, eye.dim(colour, light)];
                    button.off = Light::Colour2;
                }
                for (n, fader) in self.faders.iter_mut().enumerate() {
                    fader.colours = match ends {
                        None => [0.5, 0.0].map(|half| eye.wheel(place(n) + half)),
                        Some(ends) => ends.map(|along| {
                            let apart = n as f64 * (0.2 + 0.16 * spread * spread);
                            let hue = eye.wheel(phase.hue + apart - along * 0.5);
                            eye.dim(hue, phase.wave(along))
                        }),
                    };
                }
            }
            Mode::Simple => {
                // All together they go out for a moment.
                let from = ((phase.out + 0.5).rem_euclid(1.0) - 0.5) * each_out(&a);
                let light = 1.0 - 1.0 / (1.0 + (from / 0.25).powi(2));
                for button in &mut self.buttons {
                    button.colours = button.colours.map(|own| eye.dim(own, light));
                }
                if let Some(ends) = ends {
                    for fader in &mut self.faders {
                        let [top, bottom] = fader.colours;
                        fader.colours = [(top, ends[0]), (bottom, ends[1])]
                            .map(|(own, along)| eye.dim(own, phase.wave(along)));
                    }
                }
            }
        }
        // Between its ends the wave is seen to run.
        let waves = matches!(
            a.mode,
            Mode::RainbowBright | Mode::RainbowDark | Mode::Simple
        );
        if waves && ends.is_some() {
            for fader in &mut self.faders {
                fader.gradient = true;
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const MODES: [Mode; 4] = [
        Mode::RetroRainbow,
        Mode::RainbowDark,
        Mode::RainbowBright,
        Mode::Simple,
    ];

    fn effect(mode: Mode, modifiers: [u8; 2], waterfall: Waterfall) -> Animation {
        Animation {
            mode,
            modifiers,
            waterfall,
        }
    }

    fn lights(animation: Animation) -> Lights {
        Lights {
            animation,
            ..Lights::default()
        }
    }

    #[test]
    fn every_effect_starts_from_the_same_place() {
        let start = Instant::now();
        let mut clock = Clock::default();
        let mut time = start;
        for (n, mode) in MODES.into_iter().cycle().take(12).enumerate() {
            clock.follow(effect(mode, [n as u8 * 8, 30], Waterfall::Down), time);
            assert_eq!(clock.at(time), Phase::default(), "{mode:?}");
            time += Duration::from_millis(1370 * (n as u64 + 1));
            assert_ne!(clock.at(time), Phase::default(), "{mode:?}");
        }
    }

    #[test]
    fn another_speed_goes_on_from_there() {
        let start = Instant::now();
        let after = |s: f64| start + Duration::from_secs_f64(s);
        let mut clock = Clock::default();
        clock.follow(effect(Mode::RainbowBright, [0, 0], Waterfall::Off), start);
        let before = clock.at(after(3.0));
        let faster = effect(Mode::RainbowBright, [100, 50], Waterfall::Off);
        assert_eq!(clock.of(&faster, after(3.0)), before);
        clock.follow(faster, after(3.0));
        assert_eq!(clock.at(after(3.0)), before);
        // Asked often or seldom, it comes to the same place.
        let mut often = clock;
        for n in 0..500 {
            often.follow(faster, after(3.0 + f64::from(n) * 0.02));
        }
        let [a, b] = [clock, often].map(|c| c.at(after(13.0)).hue);
        assert!((a - b).abs() < 1e-6);
    }

    #[test]
    fn without_an_effect_the_lights_are_as_chosen() {
        let own = lights(effect(Mode::None, [50, 50], Waterfall::Down));
        let shown = own.shown(&Phase::default(), Eye::Board);
        assert_eq!((shown.faders, shown.buttons), (own.faders, own.buttons));
        assert_eq!(shown.accent, own.accent);
    }

    #[test]
    fn nothing_is_left_for_the_board_to_play() {
        for mode in MODES {
            for waterfall in [Waterfall::Down, Waterfall::Up, Waterfall::Off] {
                let own = lights(effect(mode, [50, 50], waterfall));
                let shown = own.shown(&Phase::default(), Eye::Board);
                assert_eq!(shown.animation.mode, Mode::None);
            }
        }
    }

    #[test]
    fn a_rainbow_starts_red_and_covers_every_light() {
        let own = lights(effect(Mode::RainbowBright, [0, 100], Waterfall::Off));
        let shown = own.shown(&Phase::default(), Eye::Board);
        assert_eq!(shown.faders[0].colours[1], Colour([255, 0, 0]));
        assert_ne!(shown.accent, own.accent);
        for (n, button) in shown.buttons.iter().enumerate() {
            assert_eq!(button.off, Light::Colour2);
            assert_ne!(button.colours[1], WHITE, "{n}");
        }
        assert_ne!(shown.faders[0].colours, shown.faders[3].colours);
    }

    #[test]
    fn the_wave_goes_the_way_chosen() {
        let quarter = Phase {
            fallen: 0.25,
            ..Phase::default()
        };
        let brightest = |waterfall, phase: &Phase| {
            let own = lights(effect(Mode::Simple, [0, 0], waterfall));
            let [top, bottom] = own.shown(phase, Eye::Screen).faders[1].colours;
            (top.0[0], bottom.0[0])
        };
        let (top, bottom) = brightest(Waterfall::Down, &Phase::default());
        assert!(top > bottom);
        let (top, bottom) = brightest(Waterfall::Up, &Phase::default());
        assert!(top < bottom);
        let (top, bottom) = brightest(Waterfall::Down, &quarter);
        assert!(top.abs_diff(bottom) < 2, "half way");
        assert_eq!(brightest(Waterfall::Off, &quarter), (255, 255));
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
            let [r, g, b] = Eye::Screen.wheel(told).0.map(f64::from);
            let most = r.max(g).max(b);
            let range = most - r.min(g).min(b);
            let sixth = if most == r {
                (g - b) / range
            } else if most == g {
                (b - r) / range + 2.0
            } else {
                (r - g) / range + 4.0
            };
            let hue = (sixth / 6.0).rem_euclid(1.0);
            assert!((hue - seen).abs() < 0.04, "{told}: {hue}");
        }
    }
}
