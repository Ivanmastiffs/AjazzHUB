//! On-board lighting effect (04 13). Algorithms run in the firmware.

use crate::frame::{Packet, TRAILER, op};
use crate::session::{ProtocolError, Timing, write_blocks};
use crate::transport::Transport;
use hub_i18n::tr;
use serde::{Deserialize, Serialize};

/// Firmware effects (PROTOCOL_REPORT §3.4). `Custom` (0x80) is per-key RGB,
/// handled by [`super::perkey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum LightingMode {
    Off = 0x00,
    Static = 0x01,
    SingleOn = 0x02,
    SingleOff = 0x03,
    Glittering = 0x04,
    Falling = 0x05,
    Colourful = 0x06,
    Breath = 0x07,
    Spectrum = 0x08,
    Outward = 0x09,
    Scrolling = 0x0A,
    Rolling = 0x0B,
    Rotating = 0x0C,
    Explode = 0x0D,
    Launch = 0x0E,
    Ripples = 0x0F,
    Flowing = 0x10,
    Pulsating = 0x11,
    Tilt = 0x12,
    Shuttle = 0x13,
}

impl LightingMode {
    pub const ALL: [LightingMode; 20] = [
        Self::Off,
        Self::Static,
        Self::SingleOn,
        Self::SingleOff,
        Self::Glittering,
        Self::Falling,
        Self::Colourful,
        Self::Breath,
        Self::Spectrum,
        Self::Outward,
        Self::Scrolling,
        Self::Rolling,
        Self::Rotating,
        Self::Explode,
        Self::Launch,
        Self::Ripples,
        Self::Flowing,
        Self::Pulsating,
        Self::Tilt,
        Self::Shuttle,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => tr("Spenta", "Off"),
            Self::Static => tr("Statica", "Static"),
            Self::SingleOn => tr("Singolo acceso - interattivo", "Single on - interactive"),
            Self::SingleOff => tr("Singolo spento - interattivo", "Single off - interactive"),
            Self::Glittering => tr("Scintillio", "Glittering"),
            Self::Falling => tr("Caduta", "Falling"),
            Self::Colourful => tr("Multicolore", "Colourful"),
            Self::Breath => tr("Respiro", "Breath"),
            Self::Spectrum => tr("Spettro", "Spectrum"),
            Self::Outward => tr("Verso l'esterno", "Outward"),
            Self::Scrolling => tr("Scorrimento", "Scrolling"),
            Self::Rolling => tr("Rotolamento", "Rolling"),
            Self::Rotating => tr("Rotazione", "Rotating"),
            Self::Explode => tr("Esplosione - interattivo", "Explode - interactive"),
            Self::Launch => tr("Lancio - interattivo", "Launch - interactive"),
            Self::Ripples => tr("Onde - interattivo", "Ripples - interactive"),
            Self::Flowing => tr("Flusso", "Flowing"),
            Self::Pulsating => tr("Pulsazione", "Pulsating"),
            Self::Tilt => tr("Inclinazione", "Tilt"),
            Self::Shuttle => tr("Navetta", "Shuttle"),
        }
    }

    /// Speed 1–5 for every animation, as in the original app (checked by the
    /// user effect by effect, 2026-12-09). Colour is offered for all effects.
    pub fn has_speed(self) -> bool {
        !matches!(self, Self::Off | Self::Static)
    }

    /// Directions the original app offers for this mode (checked by the
    /// user effect by effect, 2026-12-09); empty when it offers none.
    pub fn directions(self) -> &'static [Direction] {
        match self {
            Self::Scrolling => &[Direction::Up, Direction::Down],
            Self::Rolling | Self::Rotating | Self::Flowing | Self::Tilt => {
                &[Direction::Left, Direction::Right]
            }
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Direction {
    /// Captured from the original app (Rolling, "right" button, 2026-12-09);
    /// also what it sends when an effect is picked, and for effects without
    /// a direction.
    Right = 0,
    /// Captured from the original app (Rolling, "left" button, 2026-12-09).
    Left = 1,
    /// Captured from the original app (Scrolling, "up" button), 2026-12-09.
    Up = 2,
    /// Captured from the original app (Scrolling, "down" button), 2026-12-09.
    /// ak820-center had 3 = right and 1 = down.
    Down = 3,
}

/// Colour source: fixed colour or firmware rainbow, byte 8 = 0 / 1 as the
/// original app's "Colorful" box sends it. There is no reversed rainbow for
/// the on-board effects: the value 2 we used to send looked exactly like 1
/// on the keyboard (webcam, 2026-12-18), so a saved "ReversedRainbow" now
/// reads as `Rainbow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ColourMode {
    Fixed = 0,
    #[serde(alias = "ReversedRainbow")]
    Rainbow = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingEffect {
    pub mode: LightingMode,
    pub color: [u8; 3],
    pub colour_mode: ColourMode,
    /// 0–5; the original app offers 1–5.
    pub brightness: u8,
    /// 0–5; the original app offers 1 (slowest) to 5 (fastest).
    pub speed: u8,
    pub direction: Direction,
}

impl Default for LightingEffect {
    fn default() -> Self {
        Self {
            mode: LightingMode::Static,
            color: [0xF2, 0x9D, 0x1F],
            colour_mode: ColourMode::Fixed,
            brightness: 4,
            speed: 3,
            direction: Direction::Right,
        }
    }
}

pub const MAX_LEVEL: u8 = 5;

/// Data block: `[0]=mode [1..3]=RGB [8]=colourful [9]=brightness [10]=speed
/// [11]=direction [14..15]=AA 55`. Layout and the 0x01–0x13 mode ids match
/// a capture of the original app selecting all 20 effects
/// (docs/captures/2026-12-09-original-app-lighting-effects.txt).
pub fn encode(e: &LightingEffect) -> Result<Packet, ProtocolError> {
    if e.brightness > MAX_LEVEL || e.speed > MAX_LEVEL {
        return Err(ProtocolError::Invalid(
            tr(
                "luminosità e velocità vanno da 0 a 5",
                "brightness and speed go from 0 to 5",
            )
            .into(),
        ));
    }
    let mut p = [0u8; 64];
    if e.mode == LightingMode::Off {
        // The original app sends "LED Off" as an empty block: no colour,
        // brightness, speed or direction.
        p[14..16].copy_from_slice(&TRAILER);
        return Ok(p);
    }
    p[0] = e.mode as u8;
    p[1..4].copy_from_slice(&e.color);
    p[8] = e.colour_mode as u8;
    p[9] = e.brightness;
    p[10] = e.speed;
    p[11] = e.direction as u8;
    p[14..16].copy_from_slice(&TRAILER);
    Ok(p)
}

pub fn apply<T: Transport + ?Sized>(
    t: &mut T,
    e: &LightingEffect,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let block = encode(e)?;
    write_blocks(t, 1, op::LIGHTING, 0, &[block], timing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::MockTransport;

    #[test]
    fn fixture_static_amber() {
        let e = LightingEffect {
            mode: LightingMode::Static,
            color: [0xF2, 0x9D, 0x1F],
            colour_mode: ColourMode::Fixed,
            brightness: 4,
            speed: 0,
            direction: Direction::Right,
        };
        let p = encode(&e).unwrap();
        assert_eq!(
            &p[..16],
            &[
                0x01, 0xF2, 0x9D, 0x1F, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0xAA, 0x55
            ]
        );
        assert!(p[16..].iter().all(|&b| b == 0));
    }

    /// Blocks the original app sent, 2026-12-09: red, colourful on,
    /// brightness 5, speed 3, direction 0, for every effect in list order.
    #[test]
    fn fixture_original_app_effects() {
        for (n, mode) in LightingMode::ALL.into_iter().enumerate().skip(1) {
            let e = LightingEffect {
                mode,
                color: [0xFF, 0, 0],
                colour_mode: ColourMode::Rainbow,
                brightness: 5,
                speed: 3,
                direction: Direction::Right,
            };
            let mut want = [0u8; 16];
            want[0] = n as u8;
            want[1] = 0xFF;
            want[8..11].copy_from_slice(&[1, 5, 3]);
            want[14..16].copy_from_slice(&[0xAA, 0x55]);
            assert_eq!(&encode(&e).unwrap()[..16], &want, "{}", mode.name());
        }
        let off = LightingEffect {
            mode: LightingMode::Off,
            ..LightingEffect::default()
        };
        let mut want = [0u8; 64];
        want[14..16].copy_from_slice(&[0xAA, 0x55]);
        assert_eq!(encode(&off).unwrap(), want);
    }

    /// Rolling in the original app, 2026-12-09: picked → 0, "left" → 1,
    /// "right" → 0 (byte 11).
    #[test]
    fn fixture_rolling_left_and_right() {
        let rolling = |direction| LightingEffect {
            mode: LightingMode::Rolling,
            color: [0xFF, 0, 0],
            colour_mode: ColourMode::Rainbow,
            brightness: 5,
            speed: 3,
            direction,
        };
        assert_eq!(encode(&rolling(Direction::Left)).unwrap()[11], 1);
        assert_eq!(encode(&rolling(Direction::Right)).unwrap()[11], 0);
    }

    #[test]
    fn directions_as_offered_by_the_original_app() {
        let with: Vec<_> = LightingMode::ALL
            .into_iter()
            .filter(|m| !m.directions().is_empty())
            .collect();
        assert_eq!(
            with,
            [
                LightingMode::Scrolling,
                LightingMode::Rolling,
                LightingMode::Rotating,
                LightingMode::Flowing,
                LightingMode::Tilt
            ]
        );
    }

    #[test]
    fn fixture_breath_rainbow_fast_up() {
        let e = LightingEffect {
            mode: LightingMode::Breath,
            color: [0, 0, 0],
            colour_mode: ColourMode::Rainbow,
            brightness: 5,
            speed: 5,
            direction: Direction::Up,
        };
        assert_eq!(
            &encode(&e).unwrap()[..12],
            &[0x07, 0, 0, 0, 0, 0, 0, 0, 1, 5, 5, 2]
        );
    }

    #[test]
    fn rejects_out_of_range() {
        let e = LightingEffect {
            brightness: 6,
            ..LightingEffect::default()
        };
        assert!(encode(&e).is_err());
    }

    #[test]
    fn full_exchange() {
        let mut t = MockTransport::new();
        apply(&mut t, &LightingEffect::default(), &Timing::default()).unwrap();
        assert_eq!(
            t.control_ops(),
            [op::START, op::LIGHTING, op::COMMIT, op::FINISH]
        );
        let sent = t.sent_features();
        assert_eq!(sent[1][8], 1);
        assert_eq!(sent[2][0], LightingMode::Static as u8);
    }
}
