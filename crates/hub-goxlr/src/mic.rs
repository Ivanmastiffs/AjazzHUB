//! Settings of the microphone. No I/O. Values out of range are brought back
//! into it when sent.

use crate::protocol::{Effect, MicSetting, Write};

/// The value is the number of the input for the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MicKind {
    #[default]
    Dynamic = 1,
    /// Turns on 48 V on the XLR input.
    Condenser = 2,
    Jack = 3,
}

/// Milliseconds the gate can take to open or close.
pub const GATE_TIMES: [u16; 46] = [
    10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200, 250,
    300, 350, 400, 450, 500, 550, 600, 650, 700, 750, 800, 850, 900, 950, 1000, 1100, 1200, 1300,
    1400, 1500, 1600, 1700, 1800, 1900, 2000,
];
pub const COMPRESSOR_RATIOS: [f32; 15] = [
    1.0, 1.1, 1.2, 1.4, 1.6, 1.8, 2.0, 2.5, 3.2, 4.0, 5.6, 8.0, 16.0, 32.0, 64.0,
];
/// Places in the tables of the compressor's attack and release times.
pub const COMPRESSOR_TIMES: u8 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gate {
    pub on: bool,
    /// Decibels, -59 to 0.
    pub threshold: i8,
    /// Percent.
    pub attenuation: u8,
    /// Places in [`GATE_TIMES`].
    pub attack: u8,
    pub release: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compressor {
    /// Decibels, -40 to 0.
    pub threshold: i8,
    /// Place in [`COMPRESSOR_RATIOS`].
    pub ratio: u8,
    pub attack: u8,
    pub release: u8,
    /// Decibels, -6 to 24.
    pub make_up_gain: i8,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub frequency: f32,
    /// Decibels, -9 to 9.
    pub gain: i8,
}

/// Keys and frequency range of each band.
const BANDS: [(MicSetting, MicSetting, f32, f32); 6] = {
    use MicSetting::*;
    [
        (Equaliser90HzFrequency, Equaliser90HzGain, 30.0, 90.0),
        (Equaliser250HzFrequency, Equaliser250HzGain, 100.0, 300.0),
        (Equaliser500HzFrequency, Equaliser500HzGain, 310.0, 800.0),
        (Equaliser1KHzFrequency, Equaliser1KHzGain, 800.0, 2500.0),
        (Equaliser3KHzFrequency, Equaliser3KHzGain, 2600.0, 5000.0),
        (Equaliser8KHzFrequency, Equaliser8KHzGain, 5100.0, 18000.0),
    ]
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mic {
    pub kind: MicKind,
    /// Decibels, 0 to 72, for each kind.
    pub gains: [u8; 3],
    pub gate: Gate,
    pub compressor: Compressor,
    pub equaliser: [Band; 6],
    /// Percent.
    pub de_esser: u8,
}

impl Default for Mic {
    /// No gain and no 48 V: nothing that can hurt ears or microphone.
    fn default() -> Self {
        Self {
            kind: MicKind::Dynamic,
            gains: [0; 3],
            gate: Gate {
                on: true,
                threshold: -30,
                attenuation: 100,
                attack: 0,
                release: 19,
            },
            compressor: Compressor {
                threshold: 0,
                ratio: 0,
                attack: 1,
                release: 1,
                make_up_gain: 0,
            },
            equaliser: [90.0, 250.0, 500.0, 1000.0, 3000.0, 8000.0]
                .map(|frequency| Band { frequency, gain: 0 }),
            de_esser: 0,
        }
    }
}

impl Mic {
    pub fn gain(&self) -> u8 {
        self.gains[self.kind as usize - 1]
    }

    /// The board keeps the gate and the compressor in two places.
    pub(crate) fn writes(&self) -> Vec<Write> {
        use {Effect as E, MicSetting as M};

        let mut all = vec![Write::mic_input(self.kind as u8, self.gain().min(72))];
        let mut both = |effect, setting, value: i8| {
            all.push(Write::effect(effect, value.into()));
            all.push(Write::mic_setting(setting, value.into()));
        };
        let place = |value: u8, places: usize| value.min(places as u8 - 1) as i8;

        let g = self.gate;
        let times = GATE_TIMES.len();
        both(
            E::GateThreshold,
            M::GateThreshold,
            g.threshold.clamp(-59, 0),
        );
        both(
            E::GateAttenuation,
            M::GateAttenuation,
            attenuation(g.attenuation),
        );
        both(E::GateAttack, M::GateAttack, place(g.attack, times));
        both(E::GateRelease, M::GateRelease, place(g.release, times));

        let c = self.compressor;
        let times = COMPRESSOR_TIMES.into();
        both(
            E::CompressorThreshold,
            M::CompressorThreshold,
            c.threshold.clamp(-40, 0),
        );
        both(
            E::CompressorAttack,
            M::CompressorAttack,
            place(c.attack, times),
        );
        both(
            E::CompressorRelease,
            M::CompressorRelease,
            place(c.release, times),
        );
        both(
            E::CompressorMakeUpGain,
            M::CompressorMakeUpGain,
            c.make_up_gain.clamp(-6, 24),
        );
        // The ratio is a place in one, and the ratio itself in the other.
        let ratio = place(c.ratio, COMPRESSOR_RATIOS.len());
        all.push(Write::effect(E::CompressorRatio, ratio.into()));
        all.push(Write::mic_setting(
            M::CompressorRatio,
            COMPRESSOR_RATIOS[ratio as usize],
        ));

        // What the mode means is not known: 2 is the only one in use.
        all.push(Write::effect(E::GateMode, 2));
        all.push(Write::effect(E::GateEnabled, g.on.into()));
        all.push(Write::effect(E::DeEsser, self.de_esser.min(100).into()));

        for (band, (frequency, gain, low, high)) in self.equaliser.iter().zip(BANDS) {
            all.push(Write::mic_setting(
                frequency,
                band.frequency.clamp(low, high),
            ));
            all.push(Write::mic_setting(gain, band.gain.clamp(-9, 9).into()));
        }
        all
    }
}

/// Decibels from percent, in the uneven steps of the board.
pub fn attenuation(percent: u8) -> i8 {
    match percent.min(100) {
        100 => -61,
        // 0 to 23.
        percent => match percent as u16 * 24 / 100 {
            step @ 0..=22 => -6 - step as i8,
            _ => -30,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Command;
    use std::collections::HashSet;

    #[test]
    fn each_setting_is_sent_once() {
        let all = Mic::default().writes();
        let commands: HashSet<_> = all.iter().map(|w| w.command).collect();
        assert_eq!(commands.len(), all.len());
        // Input, 9 settings in two places, 3 in one, 6 bands.
        assert_eq!(all.len(), 1 + 18 + 3 + 12);
    }

    #[test]
    fn attenuation_follows_the_table_of_the_board() {
        // -23 is what GoXLR Utility sends for 71%.
        for (percent, db) in [(0, -6), (4, -6), (5, -7), (71, -23), (95, -28), (96, -30)] {
            assert_eq!(attenuation(percent), db, "{percent}%");
        }
        assert_eq!(attenuation(99), -30);
        assert_eq!(attenuation(100), -61);
        assert_eq!(attenuation(255), -61);
    }

    #[test]
    fn values_out_of_range_never_reach_the_board() {
        let mut mic = Mic {
            kind: MicKind::Jack,
            gains: [0, 0, 200],
            de_esser: 200,
            ..Mic::default()
        };
        mic.compressor.ratio = 99;
        mic.gate.release = 255;
        mic.equaliser[0] = Band {
            frequency: 20000.0,
            gain: 100,
        };
        let all = mic.writes();
        let has = |w: Write| assert!(all.contains(&w), "{w:?}");
        has(Write::mic_input(3, 72));
        has(Write::effect(Effect::DeEsser, 100));
        has(Write::effect(Effect::CompressorRatio, 14));
        has(Write::mic_setting(MicSetting::CompressorRatio, 64.0));
        has(Write::effect(Effect::GateRelease, 45));
        has(Write::mic_setting(MicSetting::Equaliser90HzFrequency, 90.0));
        has(Write::mic_setting(MicSetting::Equaliser90HzGain, 9.0));
    }

    #[test]
    fn only_a_condenser_gets_48_volts() {
        for kind in [MicKind::Dynamic, MicKind::Condenser, MicKind::Jack] {
            let mic = Mic {
                kind,
                ..Mic::default()
            };
            let all = mic.writes();
            let input = all.iter().find(|w| w.command == Command::MicInput).unwrap();
            assert_eq!(input.body[4] == 1, kind == MicKind::Condenser);
        }
    }
}
