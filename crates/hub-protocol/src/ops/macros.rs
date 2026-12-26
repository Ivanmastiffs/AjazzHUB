//! Macros (04 19 + 04 15), as sent by the original AJAZZ app V1.0.0.5.
//!
//! Captured on 2026-12-09 from the original app (logging `hid.dll` proxy next to
//! a copy of DeviceDriver.exe, 0C45:8009 FW 1.14), macro "X" saved from the
//! Macro Manager:
//! - sequence `04 19`, `04 15` with the block count, the blocks, `04 02`;
//!   no START (`04 18`) and no FINISH (`04 F0`);
//! - index: 100 × 4 B, bytes 0–1 = u16 LE offset of the macro, bytes 2–3 = 0;
//! - at the offset, an 8-byte header: event count (u16 LE) + 6 zero bytes;
//! - events of 4 B `[delay_lo, delay_hi, code, flags]`: key events carry delay 0,
//!   each pause is its own `50` event (`00 00 1b b0`, `5a 00 00 50`,
//!   `00 00 1b 30`, `0a 00 00 50`);
//! - payload padded to whole blocks plus one, `AA 55` in the last two bytes
//!   (424 B of data → 8 blocks) [the "+1 block" rule for other sizes: HYPOTHESIS,
//!   seen once].

use crate::frame::{PAYLOAD_LEN, TRAILER, blocks, op};
use crate::session::{ProtocolError, Timing, command, data};
use crate::transport::Transport;
use serde::{Deserialize, Serialize};

pub const MAX_MACROS: usize = 100;
pub const INDEX_LEN: usize = MAX_MACROS * 4;
pub const HEADER_LEN: usize = 8;
pub const MIN_DELAY_MS: u16 = 10;

const KEY_DOWN: u8 = 0xB0;
const KEY_UP: u8 = 0x30;
const MOUSE_DOWN: u8 = 0x90; // from static analysis, not captured
const MOUSE_UP: u8 = 0x10; // from static analysis, not captured
const DELAY: u8 = 0x50;

/// A recorded step. `delay_ms` is the pause after the step (at least 10 ms, as
/// the original app writes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroEvent {
    KeyDown {
        usage: u8,
        delay_ms: u16,
    },
    KeyUp {
        usage: u8,
        delay_ms: u16,
    },
    MouseDown {
        button: u8,
        delay_ms: u16,
    },
    MouseUp {
        button: u8,
        delay_ms: u16,
    },
    Delay {
        ms: u16,
    },
    /// A step read from an AK33 RGB that is neither a key nor a pause, kept
    /// as it is; the other devices play its pause only.
    Other {
        kind: u8,
        value: u16,
        down: bool,
        delay_ms: u16,
    },
}

fn record(delay: u16, code: u8, flags: u8) -> [u8; 4] {
    let d = delay.to_le_bytes();
    [d[0], d[1], code, flags]
}

impl MacroEvent {
    /// The 4-byte records of this step: the action with delay 0, then its pause.
    pub fn encode(self) -> Vec<[u8; 4]> {
        let (code, flags, delay) = match self {
            MacroEvent::KeyDown { usage, delay_ms } => (usage, KEY_DOWN, delay_ms),
            MacroEvent::KeyUp { usage, delay_ms } => (usage, KEY_UP, delay_ms),
            MacroEvent::MouseDown { button, delay_ms } => (button, MOUSE_DOWN, delay_ms),
            MacroEvent::MouseUp { button, delay_ms } => (button, MOUSE_UP, delay_ms),
            MacroEvent::Delay { ms } | MacroEvent::Other { delay_ms: ms, .. } => {
                return vec![record(ms.max(MIN_DELAY_MS), 0, DELAY)];
            }
        };
        vec![
            record(0, code, flags),
            record(delay.max(MIN_DELAY_MS), 0, DELAY),
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Macro {
    pub name: String,
    pub events: Vec<MacroEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MacroSet {
    pub macros: Vec<Macro>,
}

pub fn encode(set: &MacroSet) -> Result<Vec<u8>, ProtocolError> {
    let too_long = || ProtocolError::Invalid("macro troppo lunghe".into());
    let mut out = encode_data(set)?;
    // Whole blocks plus one, trailer at the very end.
    let len = (out.len().div_ceil(PAYLOAD_LEN) + 1) * PAYLOAD_LEN;
    if len > u16::MAX as usize {
        return Err(too_long());
    }
    out.resize(len, 0);
    out[len - 2..].copy_from_slice(&TRAILER);
    Ok(out)
}

/// Index, headers and events, without padding or trailer.
pub fn encode_data(set: &MacroSet) -> Result<Vec<u8>, ProtocolError> {
    if set.macros.len() > MAX_MACROS {
        return Err(ProtocolError::Invalid(format!(
            "massimo {MAX_MACROS} macro"
        )));
    }
    let too_long = || ProtocolError::Invalid("macro troppo lunghe".into());
    let mut out = vec![0u8; INDEX_LEN];
    for (i, m) in set.macros.iter().enumerate() {
        if m.events.is_empty() {
            continue;
        }
        let offset = u16::try_from(out.len()).map_err(|_| too_long())?;
        out[i * 4..i * 4 + 2].copy_from_slice(&offset.to_le_bytes());
        let records: Vec<[u8; 4]> = m.events.iter().flat_map(|e| e.encode()).collect();
        let count = u16::try_from(records.len()).map_err(|_| too_long())?;
        let mut header = [0u8; HEADER_LEN];
        header[..2].copy_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&header);
        for r in records {
            out.extend_from_slice(&r);
        }
    }
    Ok(out)
}

/// `04 19`, `04 15` with the block count, the blocks, COMMIT (no START/FINISH).
pub fn apply<T: Transport + ?Sized>(
    t: &mut T,
    set: &MacroSet,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let payload = blocks(&encode(set)?);
    let count = u16::try_from(payload.len())
        .map_err(|_| ProtocolError::Invalid("troppi blocchi".into()))?;
    command(t, op::MACRO_OPEN, 0, 0, timing)?;
    command(t, op::MACRO_DATA, 0, count, timing)?;
    data(t, &payload, timing)?;
    command(t, op::COMMIT, 0, 0, timing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::control;
    use crate::transport::MockTransport;

    /// Macro "X" exactly as captured from the original app (2026-12-09).
    fn captured_x() -> MacroSet {
        MacroSet {
            macros: vec![Macro {
                name: "X".into(),
                events: vec![
                    MacroEvent::KeyDown {
                        usage: 0x1B,
                        delay_ms: 90,
                    },
                    MacroEvent::KeyUp {
                        usage: 0x1B,
                        delay_ms: 0,
                    },
                ],
            }],
        }
    }

    #[test]
    fn matches_original_app_capture() {
        let b = encode(&captured_x()).unwrap();
        assert_eq!(b.len(), 8 * 64);
        assert_eq!(&b[..4], &[0x90, 0x01, 0x00, 0x00]);
        assert_eq!(&b[400..408], &[4, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            &b[408..424],
            &[
                0x00, 0x00, 0x1B, 0xB0, 0x5A, 0x00, 0x00, 0x50, 0x00, 0x00, 0x1B, 0x30, 0x0A, 0x00,
                0x00, 0x50
            ]
        );
        assert!(b[424..510].iter().all(|&x| x == 0));
        assert_eq!(&b[510..], &[0xAA, 0x55]);
    }

    #[test]
    fn exchange_matches_original_app() {
        let mut t = MockTransport::new();
        apply(&mut t, &captured_x(), &Timing::default()).unwrap();
        assert_eq!(
            t.control_ops(),
            [op::MACRO_OPEN, op::MACRO_DATA, op::COMMIT],
            "no START / FINISH"
        );
        let sent = t.sent_features();
        assert_eq!(sent[0], control(op::MACRO_OPEN, 0, 0));
        assert_eq!(sent[1], control(op::MACRO_DATA, 0, 8));
        assert_eq!(sent.len(), 2 + 8 + 1);
        assert_eq!(&sent[9][62..], &[0xAA, 0x55]);
    }

    #[test]
    fn delay_has_minimum() {
        assert_eq!(MacroEvent::Delay { ms: 1 }.encode(), vec![[10, 0, 0, 0x50]]);
    }

    #[test]
    fn too_many_macros() {
        let set = MacroSet {
            macros: vec![Macro::default(); 101],
        };
        assert!(encode(&set).is_err());
    }
}
