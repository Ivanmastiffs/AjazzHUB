//! Colours and animations. No I/O.

use crate::protocol::{Command, Firmware, Light, Write};

/// Red, green, blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colour(pub [u8; 3]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonLight {
    /// On, and the one that can be shown when off.
    pub colours: [Colour; 2],
    pub off: Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaderLight {
    /// Top and bottom.
    pub colours: [Colour; 2],
    /// The two colours fade into each other.
    pub gradient: bool,
    /// The light follows the sound.
    pub meter: bool,
}

/// The value is the board's number. 4 is only for the full-size GoXLR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnimationMode {
    RetroRainbow = 0,
    RainbowDark = 1,
    RainbowBright = 2,
    Simple = 3,
    #[default]
    None = 5,
}

impl AnimationMode {
    /// It plays with the chosen colours, or leaves them alone.
    fn uses_colours(self) -> bool {
        matches!(self, AnimationMode::Simple | AnimationMode::None)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Waterfall {
    #[default]
    Down = 0,
    Up = 1,
    Off = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Animation {
    pub mode: AnimationMode,
    /// 0 to 100; what they change depends on the mode.
    pub modifiers: [u8; 2],
    pub waterfall: Waterfall,
    /// Stopped where it is; it goes on from there.
    pub still: bool,
}

/// The animation stopped for the user to see where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hold {
    #[default]
    No,
    /// Still going, with everything it lights to be seen.
    Ready,
    Still,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lights {
    /// In the order of [`crate::protocol::Button::ALL`].
    pub buttons: [ButtonLight; 6],
    pub faders: [FaderLight; 4],
    pub accent: Colour,
    pub animation: Animation,
}

impl Default for Lights {
    fn default() -> Self {
        const WHITE: Colour = Colour([255; 3]);
        Self {
            buttons: [ButtonLight {
                colours: [WHITE; 2],
                off: Light::DimmedColour1,
            }; 6],
            faders: [FaderLight {
                colours: [WHITE; 2],
                gradient: false,
                meter: true,
            }; 4],
            accent: WHITE,
            animation: Animation::default(),
        }
    }
}

/// Places in the map of the colours, in colours of 4 bytes. The newer map
/// has more room for the faders, which moves what follows them.
struct Places {
    size: usize,
    buttons: [usize; 6],
    faders: [usize; 4],
}

const OLD: Places = Places {
    size: 328,
    buttons: [12, 14, 16, 18, 78, 80],
    faders: [20, 22, 24, 26],
};
const NEW: Places = Places {
    size: 520,
    buttons: [12, 14, 16, 18, 126, 128],
    faders: [20, 34, 48, 62],
};
/// The light inside and the accent.
const ACCENT: [usize; 2] = [8, 10];

impl Lights {
    /// `dark`: the faders without light, because muted.
    pub(crate) fn writes(&self, dark: [bool; 4], firmware: Firmware) -> Vec<Write> {
        let mut all = vec![self.colours(dark, firmware)];
        if firmware.has_animations() {
            let animation = self.animation();
            // The colours go after an animation that uses them.
            let at = usize::from(!self.animation.mode.uses_colours());
            all.insert(at, animation);
        }
        for (i, fader) in (0u8..).zip(&self.faders) {
            all.push(Write::new(
                Command::FaderStyle(i),
                [u8::from(fader.gradient), u8::from(fader.meter)],
            ));
        }
        all
    }

    /// Changing the animation spoils the colours: they have to follow.
    pub(crate) fn colours_follow_animation(&self) -> bool {
        self.animation.mode.uses_colours() && !self.animation.still
    }

    /// Stopped to be looked at: the faders lit up to where they are, sound
    /// or not.
    pub(crate) fn held(mut self, hold: Hold) -> Self {
        if hold != Hold::No {
            for fader in &mut self.faders {
                (fader.gradient, fader.meter) = (false, false);
            }
            self.animation.still = hold == Hold::Still;
        }
        self
    }

    fn animation(&self) -> Write {
        let a = self.animation;
        Write::new(
            Command::Animation,
            [
                u8::from(a.mode != AnimationMode::None && !a.still),
                a.mode as u8,
                a.modifiers[0].min(100),
                a.modifiers[1].min(100),
                a.waterfall as u8,
            ],
        )
    }

    fn colours(&self, dark: [bool; 4], firmware: Firmware) -> Write {
        let places = if firmware.has_animations() { NEW } else { OLD };
        let mut map = vec![0; places.size];
        let mut put = |place: usize, Colour([red, green, blue]): Colour| {
            map[place * 4..][..4].copy_from_slice(&[blue, green, red, 0xff]);
        };
        for place in ACCENT {
            put(place, self.accent);
        }
        for (button, place) in self.buttons.iter().zip(places.buttons) {
            put(place, button.colours[0]);
            put(place + 1, button.colours[1]);
        }
        for ((fader, place), dark) in self.faders.iter().zip(places.faders).zip(dark) {
            if !dark {
                put(place, fader.colours[0]);
                put(place + 1, fader.colours[1]);
            }
        }
        Write::new(Command::Colours, map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW_FIRMWARE: Firmware = Firmware([1, 2, 1, 49]);

    fn lights() -> Lights {
        let mut lights = Lights::default();
        lights.buttons[4].colours = [Colour([1, 2, 3]), Colour([4, 5, 6])];
        lights.faders[1].colours = [Colour([7, 8, 9]), Colour([10, 11, 12])];
        lights
    }

    #[test]
    fn colours_are_where_the_firmware_wants_them() {
        for (firmware, size, bleep, fader) in [
            (NEW_FIRMWARE, 520, 126, 34),
            (Firmware::default(), 328, 78, 22),
        ] {
            let map = lights().colours([false; 4], firmware).body;
            assert_eq!(map.len(), size);
            // Blue, green, red, opaque.
            assert_eq!(map[bleep * 4..][..8], [3, 2, 1, 255, 6, 5, 4, 255]);
            assert_eq!(map[fader * 4..][..8], [9, 8, 7, 255, 12, 11, 10, 255]);
        }
    }

    #[test]
    fn a_muted_fader_is_dark() {
        let map = lights().colours([false, true, false, false], NEW_FIRMWARE);
        assert_eq!(map.body[34 * 4..][..8], [0; 8]);
        assert_eq!(map.body[20 * 4..][..8], [255; 8]);
    }

    #[test]
    fn an_animation_has_the_documented_bytes() {
        let mut lights = lights();
        assert_eq!(lights.animation().body, [0, 5, 0, 0, 0]);
        lights.animation = Animation {
            mode: AnimationMode::RainbowBright,
            modifiers: [40, 200],
            waterfall: Waterfall::Off,
            still: false,
        };
        assert_eq!(lights.animation().body, [1, 2, 40, 100, 2]);
        // Old firmware does not know the command.
        let old = lights.writes([false; 4], Firmware::default());
        assert!(old.iter().all(|w| w.command != Command::Animation));
    }

    #[test]
    fn colours_come_after_an_animation_that_uses_them() {
        let mut lights = lights();
        let first = |l: &Lights| l.writes([false; 4], NEW_FIRMWARE)[0].command;
        assert_eq!(first(&lights), Command::Animation);
        lights.animation.mode = AnimationMode::RetroRainbow;
        assert_eq!(first(&lights), Command::Colours);
    }
}
