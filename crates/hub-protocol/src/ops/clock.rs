//! TFT clock synchronisation (04 28).

use crate::frame::{Packet, TRAILER, op};
use crate::session::{ProtocolError, Timing, write_blocks};
use crate::transport::Transport;
use hub_i18n::tr;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClockTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => {
            29
        }
        2 => 28,
        _ => 0,
    }
}

/// Day of the week as Windows counts it (`SYSTEMTIME.wDayOfWeek`): Sunday 0
/// to Saturday 6.
///
/// Byte 10 of the clock block. The original app sent `03` in every capture,
/// all taken on Wednesday 2026-12-09 (USB and 2.4 GHz); AJAZZ HUB used to send
/// a fixed `04` from an external source. Wednesday = 3 fits both Windows' and
/// ISO counting; Sunday = 0 follows Windows [hypothesis: not captured].
pub fn weekday(year: u16, month: u8, day: u8) -> u8 {
    // Sakamoto's method.
    const T: [u16; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    ((y + y / 4 - y / 100 + y / 400 + T[usize::from(month - 1)] + u16::from(day)) % 7) as u8
}

/// `00 01 5A YY MM DD hh mm ss 00 WD … AA 55` (trailer at 62..63), WD =
/// [`weekday`].
pub fn encode(t: &ClockTime) -> Result<Packet, ProtocolError> {
    let valid = (2000..=2099).contains(&t.year)
        && (1..=12).contains(&t.month)
        && (1..=days_in_month(t.year, t.month)).contains(&t.day)
        && t.hour < 24
        && t.minute < 60
        && t.second < 60;
    if !valid {
        return Err(ProtocolError::Invalid(
            tr("data o ora non valida", "invalid date or time").into(),
        ));
    }
    let mut p = [0u8; 64];
    p[..9].copy_from_slice(&[
        0x00,
        0x01,
        0x5A,
        (t.year - 2000) as u8,
        t.month,
        t.day,
        t.hour,
        t.minute,
        t.second,
    ]);
    p[10] = weekday(t.year, t.month, t.day);
    p[62..].copy_from_slice(&TRAILER);
    Ok(p)
}

pub fn apply<T: Transport + ?Sized>(
    t: &mut T,
    c: &ClockTime,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let block = encode(c)?;
    write_blocks(t, 1, op::CLOCK, 0, &[block], timing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture() {
        let p = encode(&ClockTime {
            year: 2026,
            month: 12,
            day: 7,
            hour: 18,
            minute: 30,
            second: 5,
        })
        .unwrap();
        // 2026-12-07 is a Monday.
        assert_eq!(&p[..11], &[0, 1, 0x5A, 26, 12, 7, 18, 30, 5, 0, 1]);
        assert!(p[11..62].iter().all(|&b| b == 0));
        assert_eq!(&p[62..], &[0xAA, 0x55]);
    }

    /// The original app at 2026-12-09 18:38:12, a Wednesday
    /// (docs/captures/2026-12-09-original-app-lighting-effects.txt).
    #[test]
    fn fixture_original_app() {
        let p = encode(&ClockTime {
            year: 2026,
            month: 12,
            day: 9,
            hour: 0x12,
            minute: 0x26,
            second: 0x0C,
        })
        .unwrap();
        assert_eq!(
            &p[..11],
            &[0, 1, 0x5A, 0x1A, 0x0C, 0x09, 0x12, 0x26, 0x0C, 0, 0x03]
        );
    }

    #[test]
    fn weekdays_count_from_sunday() {
        assert_eq!(weekday(2026, 12, 6), 0, "Sunday");
        assert_eq!(weekday(2026, 12, 9), 3, "Wednesday");
        assert_eq!(weekday(2026, 12, 12), 6, "Saturday");
        assert_eq!(weekday(2024, 2, 29), 4, "Thursday, leap day");
        assert_eq!(weekday(2000, 1, 1), 6, "Saturday");
    }

    #[test]
    fn full_exchange() {
        use crate::frame::{control, op};
        use crate::transport::MockTransport;
        let c = ClockTime {
            year: 2026,
            month: 12,
            day: 7,
            hour: 18,
            minute: 30,
            second: 5,
        };
        let mut t = MockTransport::new();
        apply(&mut t, &c, &Timing::default()).unwrap();
        assert_eq!(
            t.control_ops(),
            [op::START, op::CLOCK, op::COMMIT, op::FINISH]
        );
        let sent = t.sent_features();
        assert_eq!(sent[0], control(op::START, 0, 1));
        assert_eq!(sent[1], control(op::CLOCK, 0, 1));
        assert_eq!(sent[2], encode(&c).unwrap());
        assert_eq!(sent[3], control(op::COMMIT, 0, 0));
    }

    #[test]
    fn calendar_validation() {
        let mut c = ClockTime {
            year: 2028,
            month: 2,
            day: 29,
            hour: 0,
            minute: 0,
            second: 0,
        };
        assert!(encode(&c).is_ok(), "leap day");
        c.year = 2027;
        assert!(encode(&c).is_err());
        c.day = 1;
        c.hour = 24;
        assert!(encode(&c).is_err());
    }
}
