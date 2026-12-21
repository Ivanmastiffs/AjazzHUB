//! Per-key static colours: mode 0x80 via 04 13, then the 576-byte bank via 04 23.

use crate::frame::{Packet, TRAILER, blocks, op};
use crate::layout::{ANSI, BANK_SLOTS};
use crate::session::{ProtocolError, Timing, write_blocks};
use crate::transport::Transport;
use hub_i18n::tr;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const BANK_LEN: usize = BANK_SLOTS * 4;
pub const CUSTOM_MODE: u8 = 0x80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// Colours by key id (see [`crate::layout`]); missing keys are off.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PerKeyColors {
    pub keys: BTreeMap<String, Rgb>,
}

impl PerKeyColors {
    pub fn filled(c: Rgb) -> Self {
        Self {
            keys: ANSI.iter().map(|k| (k.id.to_owned(), c)).collect(),
        }
    }

    pub fn get(&self, id: &str) -> Rgb {
        self.keys.get(id).copied().unwrap_or_default()
    }
}

/// Bank: `[led, R, G, B]` at `led * 4`, zero elsewhere, `AA 55` at 574..575.
pub fn encode_bank(c: &PerKeyColors) -> Result<[u8; BANK_LEN], ProtocolError> {
    if let Some(bad) = c.keys.keys().find(|id| crate::layout::key(id).is_none()) {
        return Err(ProtocolError::Invalid(hub_i18n::tr!(
            "tasto sconosciuto: {bad}",
            "unknown key: {bad}"
        )));
    }
    let mut bank = [0u8; BANK_LEN];
    for k in &ANSI {
        let Rgb(r, g, b) = c.get(k.id);
        let at = k.led as usize * 4;
        bank[at..at + 4].copy_from_slice(&[k.led, r, g, b]);
    }
    bank[BANK_LEN - 2..].copy_from_slice(&TRAILER);
    Ok(bank)
}

/// Lighting block selecting custom mode: `[0]=80 [9]=brightness [14..15]=AA 55`.
pub fn mode_packet(brightness: u8) -> Result<Packet, ProtocolError> {
    if brightness > super::lighting::MAX_LEVEL {
        return Err(ProtocolError::Invalid(
            tr("luminosità da 0 a 5", "brightness from 0 to 5").into(),
        ));
    }
    let mut p = [0u8; 64];
    p[0] = CUSTOM_MODE;
    p[9] = brightness;
    p[14..16].copy_from_slice(&TRAILER);
    Ok(p)
}

/// Two sessions, as the vendor app does (FUN_0044B900 then FUN_0044BA10).
pub fn apply<T: Transport + ?Sized>(
    t: &mut T,
    c: &PerKeyColors,
    brightness: u8,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let bank = encode_bank(c)?;
    let mode = mode_packet(brightness)?;
    write_blocks(t, 0, op::LIGHTING, 0, &[mode], timing)?;
    write_blocks(t, 0, op::RGB_BANK, 0, &blocks(&bank), timing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::MockTransport;

    #[test]
    fn fixture_wasd() {
        let mut c = PerKeyColors::default();
        c.keys.insert("W".into(), Rgb(255, 0, 0));
        c.keys.insert("A".into(), Rgb(0, 255, 0));
        c.keys.insert("S".into(), Rgb(0, 0, 255));
        c.keys.insert("D".into(), Rgb(255, 255, 0));
        let bank = encode_bank(&c).unwrap();
        assert_eq!(&bank[39 * 4..39 * 4 + 4], &[39, 255, 0, 0]);
        assert_eq!(&bank[56 * 4..56 * 4 + 4], &[56, 0, 255, 0]);
        assert_eq!(&bank[57 * 4..57 * 4 + 4], &[57, 0, 0, 255]);
        assert_eq!(&bank[58 * 4..58 * 4 + 4], &[58, 255, 255, 0]);
        // Unlit mapped key keeps its index, unmapped slots stay zero.
        assert_eq!(&bank[4..8], &[1, 0, 0, 0]);
        assert_eq!(&bank[14 * 4..15 * 4], &[0, 0, 0, 0]);
        assert_eq!(&bank[574..], &[0xAA, 0x55]);
    }

    #[test]
    fn fixture_custom_mode_packet() {
        let p = mode_packet(3).unwrap();
        assert_eq!(
            &p[..16],
            &[0x80, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0xAA, 0x55]
        );
        assert!(p[16..].iter().all(|&b| b == 0));
        assert!(mode_packet(6).is_err());
    }

    #[test]
    fn unknown_key_rejected() {
        let mut c = PerKeyColors::default();
        c.keys.insert("Numpad1".into(), Rgb(1, 1, 1));
        assert!(encode_bank(&c).is_err());
    }

    #[test]
    fn two_sessions_nine_raw_blocks() {
        let mut t = MockTransport::new();
        apply(
            &mut t,
            &PerKeyColors::filled(Rgb(1, 2, 3)),
            5,
            &Timing::default(),
        )
        .unwrap();
        assert_eq!(
            t.control_ops(),
            [
                op::START,
                op::LIGHTING,
                op::COMMIT,
                op::FINISH,
                op::START,
                op::RGB_BANK,
                op::COMMIT,
                op::FINISH
            ]
        );
        let sent = t.sent_features();
        assert_eq!(sent[0][8], 0, "START flag 0 for RGB");
        assert_eq!(sent[2][0], 0x80);
        assert_eq!(sent[2][9], 5);
        assert_eq!(sent[6][8], 9, "bank block count");
        assert_eq!(sent.len(), 4 + 3 + 9 + 2);
    }
}
