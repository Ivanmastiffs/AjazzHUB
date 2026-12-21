//! The music rhythm's colours and levels, shared by the cable effects
//! ([`crate::ops::effects`]) and the 2.4 GHz receiver's music frame
//! ([`crate::dongle::music`]). Codes and lists from the original app's
//! "Music Rhythm" page (2026-12-18 captures).

use hub_i18n::tr;

/// Bands of a music frame, bass first.
pub const MUSIC_BANDS: usize = 18;
/// Highest level of a band (a full bar): the keyboard has 6 rows.
pub const MUSIC_LEVEL_MAX: u8 = 6;

/// Colours of the original app's "Music Rhythm" page through the receiver.
/// The bars ("Rhythm") and the unlit keys ("Background Mode") share the
/// codes; the background has the solid colours only, `00` being Off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MusicColour {
    GreenYellowRed = 0x01,
    Rainbow = 0x02,
    ReverseRainbow = 0x03,
    Gradient = 0x04,
    SpectrumCycle = 0x05,
    White = 0x06,
    Red = 0x07,
    Orange = 0x08,
    Yellow = 0x09,
    Blue = 0x0A,
    Green = 0x0B,
}

impl MusicColour {
    /// The bars' colours, in the order of the original app's list (Green
    /// before Blue there, although their codes are the other way round).
    pub const RHYTHM: [MusicColour; 11] = [
        MusicColour::GreenYellowRed,
        MusicColour::Rainbow,
        MusicColour::ReverseRainbow,
        MusicColour::Gradient,
        MusicColour::SpectrumCycle,
        MusicColour::White,
        MusicColour::Red,
        MusicColour::Orange,
        MusicColour::Yellow,
        MusicColour::Green,
        MusicColour::Blue,
    ];
    /// The background's colours, in the order of the original app's list.
    pub const BACKGROUND: [MusicColour; 6] = [
        MusicColour::White,
        MusicColour::Red,
        MusicColour::Orange,
        MusicColour::Yellow,
        MusicColour::Blue,
        MusicColour::Green,
    ];

    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            MusicColour::GreenYellowRed => tr("Verde, giallo e rosso", "Green, yellow and red"),
            MusicColour::Rainbow => tr("Arcobaleno", "Rainbow"),
            MusicColour::ReverseRainbow => tr("Arcobaleno inverso", "Rainbow reverse"),
            MusicColour::Gradient => tr("Sfumato", "Gradient"),
            MusicColour::SpectrumCycle => tr("Ciclo dello spettro", "Spectrum cycle"),
            MusicColour::White => tr("Bianco", "White"),
            MusicColour::Red => tr("Rosso", "Red"),
            MusicColour::Orange => tr("Arancione", "Orange"),
            MusicColour::Yellow => tr("Giallo", "Yellow"),
            MusicColour::Blue => tr("Blu", "Blue"),
            MusicColour::Green => tr("Verde", "Green"),
        }
    }

    /// The colour of a solid one; `None` for the colours that change along
    /// the bar or over time (drawn by the keyboard's firmware).
    pub fn rgb(self) -> Option<[u8; 3]> {
        match self {
            MusicColour::White => Some([255, 255, 255]),
            MusicColour::Red => Some([255, 0, 0]),
            MusicColour::Orange => Some([255, 128, 0]),
            MusicColour::Yellow => Some([255, 255, 0]),
            MusicColour::Blue => Some([0, 0, 255]),
            MusicColour::Green => Some([0, 255, 0]),
            _ => None,
        }
    }
}

/// A band level 0..=1 as sent, at the page's Amplitude (0..=100 %).
/// [hypothesis] The capture shows only that Amplitude scales the levels
/// (the same sound gave a mean level of 0.08 at 14 % and 1.0 at 99 %); the
/// exact curve is ours: 100 % sends the analysed level as it is.
pub fn music_level(level: f32, amplitude: u8) -> u8 {
    let scaled = level.clamp(0.0, 1.0) * f32::from(amplitude.min(100)) / 100.0;
    (scaled * f32::from(MUSIC_LEVEL_MAX)).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amplitude_scales_the_levels() {
        assert_eq!(music_level(1.0, 100), MUSIC_LEVEL_MAX);
        assert_eq!(music_level(1.0, 50), 3);
        assert_eq!(music_level(0.5, 14), 0);
        assert_eq!(music_level(2.0, 200), MUSIC_LEVEL_MAX);
    }
}
