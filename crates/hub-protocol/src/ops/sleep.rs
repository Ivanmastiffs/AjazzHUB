//! Sleep timer (04 17). Code at byte 6, confirmed on the user's keyboard: see `catalog::SLEEP`.

use crate::frame::{TRAILER, control, op};
use crate::session::{ProtocolError, Timing, command, data, transaction};
use crate::transport::Transport;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SleepTimer {
    Never,
    OneMinute,
    FiveMinutes,
    ThirtyMinutes,
}

impl SleepTimer {
    pub const ALL: [SleepTimer; 4] = [
        Self::Never,
        Self::OneMinute,
        Self::FiveMinutes,
        Self::ThirtyMinutes,
    ];

    pub fn code(self) -> u8 {
        match self {
            Self::Never => 0,
            Self::OneMinute => 1,
            Self::FiveMinutes => 2,
            Self::ThirtyMinutes => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => "mai",
            Self::OneMinute => "1 minuto",
            Self::FiveMinutes => "5 minuti",
            Self::ThirtyMinutes => "30 minuti",
        }
    }
}

/// Where the timer code sits in the data block (the sources disagreed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SleepLayout {
    /// Byte 6 (ak820-center). Confirmed on 0C45:8009 FW 1.14 (2026-12-08):
    /// 1 minute → lights off over Bluetooth.
    #[default]
    CodeAtByte6,
    /// Byte 8 (ak820pro-modder). Acknowledged but without effect on the
    /// user's keyboard; kept only for research.
    CodeAtByte8,
}

impl SleepLayout {
    pub fn offset(self) -> usize {
        match self {
            Self::CodeAtByte8 => 8,
            Self::CodeAtByte6 => 6,
        }
    }
}

/// Zero block with the timer code at the layout's offset and `AA 55` at 62..63.
pub fn encode(s: SleepTimer, layout: SleepLayout) -> [u8; 64] {
    let mut p = [0u8; 64];
    p[layout.offset()] = s.code();
    p[62..].copy_from_slice(&TRAILER);
    p
}

/// The whole settings block as the original app sends it over the cable
/// (captured 2026-12-11): `00 01 00 00 00 01 <sleep 0..3> 00 <level 1..5>`,
/// zeros, `AA 55` at 62..63. Same layout as the 2.4 GHz frame
/// (`dongle::system`). Bytes 1 and 5 are always 1; meaning unknown.
pub fn encode_system(s: SleepTimer, response: u8) -> [u8; 64] {
    let mut p = [0u8; 64];
    p[1] = 1;
    p[5] = 1;
    p[6] = s.code();
    p[8] = response;
    p[62..].copy_from_slice(&TRAILER);
    p
}

/// Sends [`encode_system`] with the same command as the sleep timer (04 17).
pub fn apply_system<T: Transport + ?Sized>(
    t: &mut T,
    s: SleepTimer,
    response: u8,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let block = encode_system(s, response);
    transaction(t, 1, timing, |t| {
        command(t, op::SYSTEM, 1, 1, timing)?;
        data(t, &[block], timing)
    })
}

/// The command packet carries sub-command 1 in byte 2 (ak820pro-modder).
pub fn apply<T: Transport + ?Sized>(
    t: &mut T,
    s: SleepTimer,
    layout: SleepLayout,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let block = encode(s, layout);
    debug_assert_eq!(control(op::SYSTEM, 1, 1)[2], 1);
    transaction(t, 1, timing, |t| {
        command(t, op::SYSTEM, 1, 1, timing)?;
        data(t, &[block], timing)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::MockTransport;

    #[test]
    fn system_block_matches_the_capture() {
        // Captured 2026-12-11 over the cable: level 3, no sleep; 30 min, level 2.
        let level3 = encode_system(SleepTimer::Never, 3);
        assert_eq!(&level3[..9], &[0, 1, 0, 0, 0, 1, 0, 0, 3]);
        assert!(level3[9..62].iter().all(|b| *b == 0));
        assert_eq!(&level3[62..], &[0xAA, 0x55]);
        let sleep30 = encode_system(SleepTimer::ThirtyMinutes, 2);
        assert_eq!(&sleep30[..9], &[0, 1, 0, 0, 0, 1, 3, 0, 2]);
    }

    #[test]
    fn research_layout_byte8() {
        let p = encode(SleepTimer::ThirtyMinutes, SleepLayout::CodeAtByte8);
        assert_eq!(p[8], 3);
        assert_eq!(&p[62..], &[0xAA, 0x55]);
        assert_eq!(p.iter().filter(|&&b| b != 0).count(), 3);
    }

    #[test]
    /// Exact block sent on 2026-12-08 that made the lights go off after 1 minute.
    fn fixture_confirmed_one_minute() {
        assert_eq!(SleepLayout::default(), SleepLayout::CodeAtByte6);
        let p = encode(SleepTimer::OneMinute, SleepLayout::default());
        assert_eq!(&p[..10], &[0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(&p[62..], &[0xAA, 0x55]);
        assert_eq!(p.iter().filter(|&&b| b != 0).count(), 3);
    }

    #[test]
    fn command_packet_has_sub_one() {
        let mut t = MockTransport::new();
        apply(
            &mut t,
            SleepTimer::FiveMinutes,
            SleepLayout::default(),
            &Timing::default(),
        )
        .unwrap();
        let sent = t.sent_features();
        assert_eq!(&sent[1][..3], &[0x04, 0x17, 0x01]);
        assert_eq!(sent[2][6], 2);
    }
}
