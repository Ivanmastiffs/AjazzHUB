//! Battery of the Logitech G435 headset, asked through its receiver.
//!
//! The receiver has no direct way to ask: its USB chip has to be put in a
//! mode in which it passes messages to the radio, and sound and microphone
//! stop for about half a second. So it is better done in silence.
//!
//! Messages and voltage curve: `logitech-g435-battery` (MIT, Copyright (c)
//! 2026 deddroid), after the research of endes. Rules learnt there:
//! - the mode is always left, on errors too;
//! - the battery is never the first question: that can leave the receiver
//!   answering nothing until it is plugged in again;
//! - other commands of the same family write the firmware: none is here.

use hub_hid::{FeatureChannel, FeatureError, HidInterface, ReportChannel, ReportError};
use std::time::{Duration, Instant};

const VENDOR_ID: u16 = 0x046D;
const PRODUCT_ID: u16 = 0x0ACB;
const USAGE_PAGE: u16 = 0xFFC0;
const REPORT: u8 = 6;
/// Whole output report, its ID included.
const REPORT_LEN: usize = 515;

const ENTER: [u8; 2] = [0x01, 0x03];
const LEAVE: [u8; 2] = [0x08, 0x03];
const PASS: [u8; 2] = [0x04, 0x03];
const DONE: u8 = 0x5A;
const ALREADY: u8 = 0xFE;

const ACK_WAIT: Duration = Duration::from_millis(800);
const REPLY_WAIT: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("receiver not found")]
    NotFound,
    /// The headset is off, or not linked to the receiver.
    #[error("headset off")]
    Off,
    #[error("no answer")]
    NoAnswer,
    #[error("{0}")]
    Io(String),
}

impl From<ReportError> for Error {
    fn from(e: ReportError) -> Self {
        match e {
            ReportError::Timeout => Error::NoAnswer,
            e => Error::Io(e.to_string()),
        }
    }
}

impl From<FeatureError> for Error {
    fn from(e: FeatureError) -> Self {
        Error::Io(e.to_string())
    }
}

/// The only questions ever put to the radio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// Is the headset linked?
    Linked,
    /// Its battery, in millivolts.
    Battery,
    /// Pass the next questions on to the headset: the receiver answers the
    /// battery itself, wrongly, until this is asked.
    Reach,
}

impl Ask {
    /// The body of the message that carries it, numbered `seq`.
    fn body(self, seq: u8) -> Vec<u8> {
        let command: &[u8] = match self {
            Ask::Linked => &[0x0E, seq, 1, 0xE3],
            Ask::Battery => &[0x06, seq, 1, 0x00, 0x31],
            Ask::Reach => &[0x0E, seq, 2, 0xE1, 0x01],
        };
        let mut body = ((command.len() + 2) as u16).to_le_bytes().to_vec();
        body.extend(*b"PA");
        body.extend(command);
        body
    }

    /// The value in a reply, if it is the reply to this.
    fn value(self, reply: &[u8]) -> Option<u16> {
        match self {
            Ask::Linked => reply
                .windows(4)
                .find(|w| w[..3] == [2, 0, 0xE3])
                .map(|w| u16::from(w[3])),
            Ask::Battery => reply
                .windows(7)
                .find(|w| w[..3] == [7, 0, 6] && w[3] & 0x80 != 0 && w[4] == 0)
                .map(|w| u16::from_le_bytes([w[5], w[6]])),
            Ask::Reach => Some(0),
        }
    }
}

/// How the messages reach the receiver.
trait Wire {
    fn send(&mut self, report: &[u8]) -> Result<(), Error>;
    /// The answer to a message: `None` for a report about something else.
    fn ack(&mut self, wait: Duration) -> Result<Option<u8>, Error>;
    /// What the radio answered; `None` while there is nothing.
    fn reply(&mut self) -> Result<Option<Vec<u8>>, Error>;
}

struct Usb {
    reports: ReportChannel,
    features: FeatureChannel,
}

impl Usb {
    fn open(iface: &HidInterface) -> Result<Self, Error> {
        Ok(Self {
            reports: ReportChannel::open(iface)?,
            features: FeatureChannel::open(iface)?,
        })
    }
}

impl Wire for Usb {
    fn send(&mut self, report: &[u8]) -> Result<(), Error> {
        Ok(self.reports.write_numbered(report, ACK_WAIT)?)
    }

    fn ack(&mut self, wait: Duration) -> Result<Option<u8>, Error> {
        let report = self.reports.read_numbered(wait)?;
        Ok(match report[..] {
            [REPORT, ack, ..] => Some(ack),
            _ => None,
        })
    }

    fn reply(&mut self) -> Result<Option<Vec<u8>>, Error> {
        let report = self.features.get_numbered(REPORT)?;
        Ok((report.get(1) != Some(&0xFF)).then_some(report))
    }
}

/// One message, and its answer.
fn message(wire: &mut dyn Wire, op: [u8; 2], body: &[u8]) -> Result<u8, Error> {
    let mut report = vec![0u8; REPORT_LEN];
    report[0] = REPORT;
    report[1..3].copy_from_slice(&op);
    report[3..3 + body.len()].copy_from_slice(body);
    wire.send(&report)?;
    let end = Instant::now() + ACK_WAIT;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Error::NoAnswer);
        }
        if let Some(ack) = wire.ack(left)? {
            return Ok(ack);
        }
    }
}

/// The time in which the receiver passes messages on: over when dropped.
struct Session<'a> {
    wire: &'a mut dyn Wire,
    seq: u8,
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        // Without this the headset stays silent: worth a second try.
        for _ in 0..2 {
            match message(self.wire, LEAVE, &[]) {
                Ok(_) => return,
                Err(e) => tracing::warn!(error = %e, "g435: leaving"),
            }
        }
    }
}

impl<'a> Session<'a> {
    fn enter(wire: &'a mut dyn Wire) -> Result<Self, Error> {
        // From here on: even if this message fails, it is left.
        let mut session = Self { wire, seq: 0 };
        let ack = message(session.wire, ENTER, &[])?;
        if ack != DONE && ack != ALREADY {
            return Err(Error::NoAnswer);
        }
        // Answers left from before.
        for _ in 0..16 {
            if session.wire.reply()?.is_none() {
                break;
            }
        }
        session.seq = 0;
        Ok(session)
    }

    fn ask(&mut self, ask: Ask) -> Result<u16, Error> {
        self.seq += 1;
        message(self.wire, PASS, &ask.body(self.seq))?;
        let end = Instant::now() + REPLY_WAIT;
        // One answer can come in two reports: what follows the report ID, up
        // to the filling, is a stream.
        let mut answer = Vec::new();
        while Instant::now() < end {
            match self.wire.reply()? {
                Some(reply) => {
                    let used = reply.iter().rposition(|b| *b != 0xFF).unwrap_or(0);
                    answer.extend_from_slice(&reply[1..used.max(1) + 1]);
                    if let Some(value) = ask.value(&answer) {
                        return Ok(value);
                    }
                }
                None => std::thread::sleep(Duration::from_millis(30)),
            }
        }
        Err(Error::NoAnswer)
    }
}

/// A voltage the battery can have; the receiver's own answer is not one.
fn plausible(millivolts: u16) -> bool {
    (2500..=4600).contains(&millivolts)
}

fn millivolts(wire: &mut dyn Wire) -> Result<u16, Error> {
    let mut session = Session::enter(wire)?;
    // Without an answer here the battery is not asked: it would be the
    // first question.
    if session.ask(Ask::Linked)? == 0 {
        return Err(Error::Off);
    }
    let first = session.ask(Ask::Battery)?;
    if plausible(first) {
        return Ok(first);
    }
    session.ask(Ask::Reach)?;
    let second = session.ask(Ask::Battery)?;
    plausible(second).then_some(second).ok_or(Error::NoAnswer)
}

/// Charge left, estimated from the voltage of the battery at rest.
fn percent(millivolts: u16) -> u8 {
    const CURVE: [(u16, u8); 16] = [
        (3400, 0),
        (3500, 5),
        (3550, 10),
        (3600, 15),
        (3650, 25),
        (3700, 35),
        (3750, 45),
        (3800, 55),
        (3850, 62),
        (3900, 70),
        (3950, 75),
        (4000, 80),
        (4050, 85),
        (4100, 90),
        (4150, 95),
        (4200, 100),
    ];
    let above = CURVE.partition_point(|(mv, _)| *mv <= millivolts);
    if above == 0 {
        return 0;
    }
    let (low, from) = CURVE[above - 1];
    let Some(&(high, to)) = CURVE.get(above) else {
        return 100;
    };
    let part = f32::from(millivolts - low) / f32::from(high - low);
    (f32::from(from) + part * f32::from(to - from)).round() as u8
}

/// What the voltage tells about the battery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Charge {
    /// An estimate.
    pub percent: u8,
    pub charging: bool,
}

/// Follows the voltage: the headset does not say whether it is charging,
/// but its battery stands higher then. Measured on one, almost full:
/// 4191 to 4197 mV on the cable, 4131 at once and then 4104 to 4125 off it.
/// Nearly full, the cable alone does not start the charge again: 4095 to
/// 4101 with it and 4092 to 4095 without, too close to tell apart. A little
/// lower it does: 4083 before, 4197 while charging, 4089 after.
#[derive(Debug, Default)]
pub struct Gauge {
    charging: bool,
    /// When it was last read, and the voltage furthest from a change: the
    /// lowest off the cable, the highest on it.
    last: Option<(Instant, u16)>,
}

impl Gauge {
    /// No battery off the cable stands as high.
    const ONLY_CHARGING: u16 = 4170;
    /// A change of the cable; without one the voltage moves by less.
    const JUMP: u16 = 35;
    /// How much higher it stands while charging (108 to 114 measured).
    const LIFT: u16 = 110;
    /// After longer than this what was known is old.
    const OLD: Duration = Duration::from_secs(40 * 60);

    pub fn add(&mut self, millivolts: u16, now: Instant) -> Charge {
        if let Some((at, _)) = self.last
            && now.saturating_duration_since(at) > Self::OLD
        {
            *self = Self::default();
        }
        let far = self.last.map_or(millivolts, |(_, far)| far);
        if millivolts >= Self::ONLY_CHARGING {
            self.charging = true;
        } else if self.charging {
            self.charging = millivolts + Self::JUMP > far;
        } else {
            self.charging = millivolts >= far + Self::JUMP;
        }
        let far = if self.charging {
            far.max(millivolts)
        } else {
            far.min(millivolts)
        };
        self.last = Some((now, far));
        let rest = if self.charging {
            millivolts - Self::LIFT
        } else {
            millivolts
        };
        Charge {
            percent: percent(rest),
            charging: self.charging,
        }
    }

    /// The headset was off: anything may have happened meanwhile.
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

/// The voltage of the headset's battery, in millivolts. Sound and
/// microphone stop for about half a second.
pub fn read_battery() -> Result<u16, Error> {
    let found = hub_hid::enumerate().map_err(|e| Error::Io(e.to_string()))?;
    let iface = found
        .interfaces
        .iter()
        .find(|i| {
            i.vendor_id == VENDOR_ID && i.product_id == PRODUCT_ID && i.usage_page == USAGE_PAGE
        })
        .ok_or(Error::NotFound)?;
    millivolts(&mut Usb::open(iface)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A receiver that answers from a list and notes what it was sent.
    #[derive(Default)]
    struct Fake {
        sent: Vec<Vec<u8>>,
        replies: VecDeque<Vec<u8>>,
        waiting: VecDeque<Vec<u8>>,
        /// Where every answer is split in two reports.
        cut: Option<usize>,
    }

    impl Fake {
        fn with(replies: &[&[u8]]) -> Self {
            Self {
                replies: replies.iter().map(|r| r.to_vec()).collect(),
                ..Self::default()
            }
        }
    }

    impl Wire for Fake {
        fn send(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!((report.len(), report[0]), (REPORT_LEN, REPORT));
            let end = report.iter().rposition(|b| *b != 0).unwrap_or(0);
            self.sent.push(report[1..=end].to_vec());
            if report[1..3] == PASS {
                self.waiting = self.replies.pop_front().into_iter().collect();
                if let Some(at) = self.cut
                    && let Some(rest) = self.waiting.front_mut().map(|r| r.split_off(at))
                {
                    self.waiting[0].extend([0xFF; 4]);
                    self.waiting.push_back([&[REPORT], &rest[..]].concat());
                }
            }
            Ok(())
        }

        fn ack(&mut self, _: Duration) -> Result<Option<u8>, Error> {
            Ok(Some(DONE))
        }

        fn reply(&mut self) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.waiting.pop_front())
        }
    }

    const IN: &[u8] = &[1, 3];
    const OUT: &[u8] = &[8, 3];
    const LINKED: &[u8] = &[4, 3, 6, 0, 0x50, 0x41, 0x0E, 1, 1, 0xE3];
    const BATTERY: &[u8] = &[4, 3, 7, 0, 0x50, 0x41, 6, 2, 1, 0, 0x31];

    // Replies of a real receiver, from the notes of the project above.
    const YES: &[u8] = &[6, 0x50, 0x49, 0x0E, 0xC2, 0, 0, 0, 0, 2, 0, 0xE3, 1, 0xFF];
    const NO: &[u8] = &[6, 0x50, 0x49, 0x0E, 0xC2, 0, 0, 0, 0, 2, 0, 0xE3, 0, 0xFF];
    const MV_4146: &[u8] = &[
        6, 0x50, 0x49, 1, 0xC8, 0x75, 0x48, 0x0D, 0, 7, 0, 6, 0x82, 0, 0x32, 0x10, 0, 0, 0xFF,
    ];
    const MV_210: &[u8] = &[
        6, 0x50, 0x49, 1, 0xC0, 0xD6, 0x43, 0, 0, 7, 0, 6, 0x82, 0, 0xD2, 0, 0, 0, 0xFF,
    ];

    #[test]
    fn the_battery_is_the_second_question() {
        let mut wire = Fake::with(&[YES, MV_4146]);
        assert_eq!(millivolts(&mut wire), Ok(4146));
        assert_eq!(wire.sent, [IN, LINKED, BATTERY, OUT]);
    }

    #[test]
    fn a_receiver_answering_for_itself_is_asked_again() {
        let mut wire = Fake::with(&[YES, MV_210, YES, MV_4146]);
        assert_eq!(millivolts(&mut wire), Ok(4146));
        let reach: &[u8] = &[4, 3, 7, 0, 0x50, 0x41, 0x0E, 3, 2, 0xE1, 1];
        let again: &[u8] = &[4, 3, 7, 0, 0x50, 0x41, 6, 4, 1, 0, 0x31];
        assert_eq!(wire.sent, [IN, LINKED, BATTERY, reach, again, OUT]);
    }

    #[test]
    fn it_is_always_left_and_a_silent_receiver_is_not_asked_more() {
        let mut off = Fake::with(&[NO]);
        assert_eq!(millivolts(&mut off), Err(Error::Off));
        assert_eq!(off.sent, [IN, LINKED, OUT]);
        let mut silent = Fake::default();
        assert_eq!(millivolts(&mut silent), Err(Error::NoAnswer));
        assert_eq!(silent.sent, [IN, LINKED, OUT]);
    }

    /// As a real receiver did once.
    #[test]
    fn an_answer_in_two_reports_is_put_together() {
        for cut in 2..14 {
            let mut wire = Fake::with(&[YES, MV_4146]);
            wire.cut = Some(cut);
            assert_eq!(millivolts(&mut wire), Ok(4146), "{cut}");
        }
    }

    /// The voltages of a real headset: on the cable, off it, on it again.
    #[test]
    fn the_cable_shows_in_the_voltage() {
        let start = Instant::now();
        let mut gauge = Gauge::default();
        let mut at = 0;
        let mut add = |mv| {
            at += 60;
            gauge.add(mv, start + Duration::from_secs(at)).charging
        };
        for mv in [4194, 4197, 4191] {
            assert!(add(mv), "{mv}");
        }
        for mv in [4131, 4125, 4116, 4125, 4104, 4113] {
            assert!(!add(mv), "{mv}");
        }
        assert!(add(4175));
        assert!(!add(4120));
        // Lower down only the jumps tell.
        assert!(!add(3700));
        assert!(!add(3715));
        assert!(add(3765));
        assert!(add(3780));
        assert!(!add(3712));
    }

    /// As the app read them, a minute apart: the level must not jump.
    #[test]
    fn the_level_does_not_jump_with_the_cable() {
        let start = Instant::now();
        let mut gauge = Gauge::default();
        let read = [(4083, 0), (4197, 47), (4089, 107)].map(|(mv, at)| {
            let charge = gauge.add(mv, start + Duration::from_secs(at));
            (charge.percent, charge.charging)
        });
        assert_eq!(read, [(88, false), (89, true), (89, false)]);
    }

    #[test]
    fn what_was_known_gets_old() {
        let start = Instant::now();
        let mut gauge = Gauge::default();
        gauge.add(3700, start);
        let later = start + Duration::from_secs(3600);
        assert!(!gauge.add(4100, later).charging);
        gauge.forget();
        let charge = gauge.add(4194, later);
        assert_eq!((charge.percent, charge.charging), (88, true));
    }

    #[test]
    fn the_voltage_gives_the_charge() {
        let known = [(4300, 100), (4200, 100), (4146, 95), (3725, 40), (3300, 0)];
        for (mv, expected) in known {
            assert_eq!(percent(mv), expected, "{mv} mV");
        }
    }

    /// Sound stops for about half a second.
    #[test]
    #[ignore = "needs a G435 on its receiver; interrupts its sound"]
    fn real_device_battery() {
        println!("{:?}", read_battery());
    }

    /// Plug and unplug the cable while it runs, to see the voltage change.
    #[test]
    #[ignore = "needs a G435 on its receiver; interrupts its sound"]
    fn real_device_voltage_log() {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(50) {
            let read = read_battery();
            println!("{:>3} s {read:?}", start.elapsed().as_secs());
            std::thread::sleep(Duration::from_secs(4));
        }
    }
}
