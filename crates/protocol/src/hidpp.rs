//! Logitech HID++ 2.0: name, model, battery, DPI, buttons, wheel, and the
//! computers a device goes between.
//!
//! A request names a device behind the receiver (1 to 6, or `0xFF` for one
//! connected by itself), a feature by its place in the device's own table,
//! and a function. [`Query`] is the closed list of what can be asked: none of
//! these functions changes the device. [`Order`] is the closed list of what
//! can be changed; nothing of it is written for good into the device, but
//! the DPI, which some keep. [`event`] reads what a device says by itself.
//!
//! Follows Logitech's published HID++ 2.0 documents, as libratbag does; the
//! wheel (0x2130), the wake-up notice (0x1D4B) and the computers (0x1814,
//! 0x1815) as Solaar describes them.

/// Long report: 20 bytes, its id included.
pub const LONG: u8 = 0x11;
pub const LEN: usize = 20;
/// Vendor collection that carries the long reports, on a receiver.
pub const USAGE_PAGE: u16 = 0xFF00;
pub const USAGE_LONG: u16 = 0x0002;
/// The short ones (7 bytes): the receiver's own errors come here.
pub const USAGE_SHORT: u16 = 0x0001;
pub const SHORT_LEN: usize = 7;
/// Over Bluetooth there are only long ones, in this collection. HYPOTHESIS:
/// as Linux describes these devices, not seen on a real one.
pub const BLUETOOTH_USAGE: (u16, u16) = (0xFF43, 0x0202);
/// The place of a device connected by itself.
pub const ALONE: u8 = 0xFF;
/// Marks the answers to this app among those to other programs (1 to 15).
const SOFTWARE: u8 = 0x0C;
const PING: u8 = 0x5A;

pub type Report = [u8; LEN];

/// Features of the devices, by their public number.
pub mod feature {
    pub const DEVICE_INFO: u16 = 0x0003;
    pub const DEVICE_NAME: u16 = 0x0005;
    pub const BATTERY_STATUS: u16 = 0x1000;
    pub const UNIFIED_BATTERY: u16 = 0x1004;
    pub const ADJUSTABLE_DPI: u16 = 0x2201;
    /// Buttons whose work a program can take over.
    pub const CONTROLS: u16 = 0x1B04;
    /// The device woke up, or came back from another computer.
    pub const WIRELESS_STATUS: u16 = 0x1D4B;
    pub const CHANGE_HOST: u16 = 0x1814;
    pub const HOSTS_INFO: u16 = 0x1815;
    /// A wheel with notches.
    pub const RATCHET_WHEEL: u16 = 0x2130;
}

/// What can be asked. `at` is the feature's place in the device's table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    /// Is it there, and which protocol does it speak?
    Ping,
    /// The place of a feature; 0 when the device has not got it.
    Feature(u16),
    Info {
        at: u8,
    },
    NameLength {
        at: u8,
    },
    Name {
        at: u8,
        from: u8,
    },
    BatteryStatus {
        at: u8,
    },
    UnifiedBattery {
        at: u8,
    },
    /// Of the first sensor, as the next two.
    DpiList {
        at: u8,
    },
    Dpi {
        at: u8,
    },
    /// Who does the work of a button.
    Reporting {
        at: u8,
        control: u16,
    },
    Wheel {
        at: u8,
    },
    /// The parts of the firmware: how many, then each one.
    FirmwareCount {
        at: u8,
    },
    Firmware {
        at: u8,
        part: u8,
    },
    /// How many computers it can go between, and which one this is.
    Hosts {
        at: u8,
    },
    HostInfo {
        at: u8,
        host: u8,
    },
    HostName {
        at: u8,
        host: u8,
        from: u8,
    },
}

/// What can be changed. `at` as in [`Query`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Of the first sensor.
    Dpi { at: u8, dpi: u16 },
    /// Whether the presses of a button come here instead of doing their
    /// work, and with them the movements while it is held. Until the device
    /// is switched off.
    Divert {
        at: u8,
        control: u16,
        presses: bool,
        movement: bool,
    },
    /// Whether the turns of the wheel come here. Until it is switched off.
    DivertWheel { at: u8, on: bool },
    /// Go to another computer, as with its own button. Not answered.
    GoTo { at: u8, host: u8 },
}

impl Order {
    pub fn report(self, device: u8) -> Report {
        let (at, function, data) = match self {
            Order::Dpi { at, dpi } => {
                let [high, low] = dpi.to_be_bytes();
                (at, 3, [0, high, low])
            }
            Order::Divert {
                at,
                control,
                presses,
                movement,
            } => {
                let [high, low] = control.to_be_bytes();
                // Each value with the bit that says it is to be changed. The
                // lasting ones are left alone, and so is what it is mapped
                // to (the two zeros that follow).
                let flags = 0x02 | u8::from(presses) | 0x20 | u8::from(movement) << 4;
                (at, 3, [high, low, flags])
            }
            Order::DivertWheel { at, on } => (at, 1, [u8::from(on), 0, 0]),
            Order::GoTo { at, host } => (at, 1, [host, 0, 0]),
        };
        request(device, at, function, data)
    }
}

fn request(device: u8, at: u8, function: u8, data: [u8; 3]) -> Report {
    let mut out = [0; LEN];
    out[..4].copy_from_slice(&[LONG, device, at, function << 4 | SOFTWARE]);
    out[4..7].copy_from_slice(&data);
    out
}

impl Query {
    pub fn report(self, device: u8) -> Report {
        let (at, function, data) = match self {
            Query::Feature(id) => {
                let [high, low] = id.to_be_bytes();
                (0, 0, [high, low, 0])
            }
            Query::Ping => (0, 1, [0, 0, PING]),
            Query::Info { at }
            | Query::NameLength { at }
            | Query::BatteryStatus { at }
            | Query::Wheel { at }
            | Query::FirmwareCount { at }
            | Query::Hosts { at } => (at, 0, [0; 3]),
            Query::Name { at, from } => (at, 1, [from, 0, 0]),
            Query::UnifiedBattery { at } | Query::DpiList { at } => (at, 1, [0; 3]),
            Query::Dpi { at } => (at, 2, [0; 3]),
            Query::Reporting { at, control } => {
                let [high, low] = control.to_be_bytes();
                (at, 2, [high, low, 0])
            }
            Query::Firmware { at, part } => (at, 1, [part, 0, 0]),
            Query::HostInfo { at, host } => (at, 1, [host, 0, 0]),
            Query::HostName { at, host, from } => (at, 3, [host, from, 0]),
        };
        request(device, at, function, data)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer<'a> {
    Data(&'a [u8]),
    /// The device refused, with this code.
    Refused(u8),
    /// An event, or the answer to someone else.
    Other,
}

pub fn answer<'a>(request: &Report, got: &'a [u8]) -> Answer<'a> {
    if got.len() != LEN || got[..2] != request[..2] {
        return Answer::Other;
    }
    if got[2] == 0xFF && got[3..5] == request[2..4] {
        return Answer::Refused(got[5]);
    }
    if got[2..4] == request[2..4] {
        Answer::Data(&got[4..])
    } else {
        Answer::Other
    }
}

/// Whether `got`, a short report, is the receiver saying that no device is
/// paired at the place `request` was for (captured on a Unifying receiver,
/// 2026-12-29: `10 02 8F 00 1C 09 00`).
pub fn nobody_there(request: &Report, got: &[u8]) -> bool {
    got.len() == SHORT_LEN
        && got[..3] == [0x10, request[1], 0x8F]
        && got[3..5] == request[2..4]
        && got[5] == 0x09
}

/// Major and minor version, from the answer to [`Query::Ping`].
pub fn version(data: &[u8]) -> Option<(u8, u8)> {
    (*data.get(2)? == PING).then_some((data[0], data[1]))
}

/// The product ids the model has on each of its connections, from
/// [`Query::Info`]. The unit's own number, in the same answer, is left out.
pub fn product_ids(data: &[u8]) -> Vec<u16> {
    data.get(7..13)
        .into_iter()
        .flat_map(|d| d.as_chunks::<2>().0)
        .map(|p| u16::from_be_bytes(*p))
        .filter(|p| *p != 0)
        .collect()
}

/// Charge from 1 to 100, from [`Query::BatteryStatus`] or
/// [`Query::UnifiedBattery`]; none when the device does not know it (while
/// charging, some say 0).
pub fn battery(data: &[u8]) -> Option<u8> {
    data.first().copied().filter(|p| (1..=100).contains(p))
}

/// Whether it is on the cable, from [`Query::BatteryStatus`]: charging,
/// almost charged, charged, charging slowly.
pub fn charging(data: &[u8]) -> bool {
    matches!(data.get(2), Some(1..=4))
}

/// Whether the presses of a button come to programs, and the movements too,
/// from [`Query::Reporting`].
pub fn diverted(data: &[u8]) -> Option<(bool, bool)> {
    data.get(2).map(|f| (f & 0x01 != 0, f & 0x10 != 0))
}

/// "MPM16.00.B0009" of the main part, from [`Query::Firmware`]; none for the
/// other parts.
pub fn firmware(data: &[u8]) -> Option<String> {
    let d = data.get(..8)?;
    let name = std::str::from_utf8(&d[1..4]).ok()?.trim();
    (d[0] & 0x0F == 0).then(|| format!("{name}{:02X}.{:02X}.B{:02X}{:02X}", d[4], d[5], d[6], d[7]))
}

/// How many computers, and which is this one, from [`Query::Hosts`].
pub fn hosts(data: &[u8]) -> Option<(u8, u8)> {
    let (count, now) = (*data.first()?, *data.get(1)?);
    (now < count).then_some((count, now))
}

/// Whether a computer is paired there and how long its name is, from
/// [`Query::HostInfo`].
pub fn host_info(data: &[u8]) -> Option<(bool, u8)> {
    Some((*data.get(1)? == 1, *data.get(4)?))
}

/// What a device says without being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The buttons held now, of those diverted; zeros after the last.
    Held([u16; 4]),
    /// Movement while a button diverted with it is held: right, down.
    Moved(i16, i16),
    /// Notches of the diverted wheel, away from the hand if positive.
    Turned(i8),
    Battery {
        percent: Option<u8>,
        charging: bool,
    },
    /// It woke up, and has forgotten what was diverted.
    Awake,
}

/// Places of the features whose events are read; 0 for one it has not got.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Places {
    pub controls: u8,
    pub wheel: u8,
    pub battery: u8,
    pub wireless: u8,
}

/// Reads a report the device at `device` sent by itself: those have no
/// software number.
pub fn event(device: u8, places: &Places, got: &[u8]) -> Option<Event> {
    if got.len() < SHORT_LEN || got[1] != device || got[3] & 0x0F != 0 || got[2] == 0 {
        return None;
    }
    let (at, kind) = (got[2], got[3] >> 4);
    let mut data = [0; 16];
    data[..got.len().min(LEN) - 4].copy_from_slice(&got[4..got.len().min(LEN)]);
    let word = |i: usize| u16::from_be_bytes([data[i], data[i + 1]]);
    match kind {
        0 if at == places.controls => Some(Event::Held([word(0), word(2), word(4), word(6)])),
        1 if at == places.controls => Some(Event::Moved(word(0) as i16, word(2) as i16)),
        0 if at == places.wheel => Some(Event::Turned(data[0] as i8)),
        0 if at == places.battery => Some(Event::Battery {
            percent: battery(&data),
            charging: charging(&data),
        }),
        0 if at == places.wireless => Some(Event::Awake),
        _ => None,
    }
}

/// Whether a short report is the receiver telling that the device at
/// `device` came (true) or left (false).
pub fn link(device: u8, got: &[u8]) -> Option<bool> {
    (got.len() == SHORT_LEN && got[..3] == [0x10, device, 0x41]).then(|| got[4] & 0x40 == 0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DpiValues {
    List(Vec<u16>),
    Range { min: u16, max: u16, step: u16 },
}

/// From [`Query::DpiList`]: the sensor, then values up to a zero. One with
/// its three high bits set is the step between those beside it.
pub fn dpi_values(data: &[u8]) -> Option<DpiValues> {
    let values: Vec<u16> = data
        .get(1..)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| u16::from_be_bytes(*v))
        .take_while(|v| *v != 0)
        .collect();
    match values[..] {
        [] => None,
        [min, step, max] if step >> 13 == 0b111 => {
            let step = step & 0x1FFF;
            (step > 0 && min <= max).then_some(DpiValues::Range { min, max, step })
        }
        _ if values.iter().any(|v| v >> 13 == 0b111) => None,
        _ => Some(DpiValues::List(values)),
    }
}

/// From [`Query::Dpi`]: the one in use, or the default where it says 0.
pub fn dpi(data: &[u8]) -> Option<u16> {
    let at = |i: usize| Some(u16::from_be_bytes([*data.get(i)?, *data.get(i + 1)?]));
    at(1)
        .filter(|v| *v != 0)
        .or_else(|| at(3))
        .filter(|v| *v != 0)
}

impl DpiValues {
    pub fn limits(&self) -> (u16, u16) {
        match self {
            DpiValues::List(all) => (
                all.iter().copied().min().unwrap_or(0),
                all.iter().copied().max().unwrap_or(0),
            ),
            DpiValues::Range { min, max, .. } => (*min, *max),
        }
    }

    /// The nearest one the sensor has: no other is ever sent.
    pub fn nearest(&self, dpi: u16) -> u16 {
        match self {
            DpiValues::List(all) => {
                let near = all.iter().copied().min_by_key(|v| v.abs_diff(dpi));
                near.unwrap_or(dpi)
            }
            DpiValues::Range { min, max, step } => {
                let over = dpi.clamp(*min, *max) - min;
                (min + (over + step / 2) / step * step).min(*max)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders() {
        let dpi = Order::Dpi { at: 18, dpi: 1000 }.report(1);
        assert_eq!(dpi[..8], [0x11, 1, 18, 0x3C, 0, 0x03, 0xE8, 0]);
        let divert = |presses, movement| {
            let order = Order::Divert {
                at: 10,
                control: 0x00FD,
                presses,
                movement,
            };
            order.report(1)[..9].to_vec()
        };
        assert_eq!(
            divert(true, false),
            [0x11, 1, 10, 0x3C, 0, 0xFD, 0x23, 0, 0]
        );
        assert_eq!(divert(true, true)[6], 0x33);
        assert_eq!(divert(false, false)[6], 0x22);
        // The lasting ones are never touched.
        assert_eq!(divert(true, true)[6] & 0x0C, 0);
        let wheel = Order::DivertWheel { at: 17, on: true }.report(1);
        assert_eq!(wheel[..5], [0x11, 1, 17, 0x1C, 1]);
        let go = Order::GoTo { at: 12, host: 2 }.report(1);
        assert_eq!(go[..5], [0x11, 1, 12, 0x1C, 2]);
    }

    #[test]
    fn events() {
        let places = Places {
            controls: 10,
            wheel: 17,
            battery: 8,
            wireless: 4,
        };
        let of = |head: &[u8]| {
            let mut got = [0; LEN];
            got[0] = LONG;
            got[1..1 + head.len()].copy_from_slice(head);
            event(1, &places, &got)
        };
        assert_eq!(
            of(&[1, 10, 0, 0, 0x53, 0, 0x56]),
            Some(Event::Held([0x53, 0x56, 0, 0]))
        );
        assert_eq!(
            of(&[1, 10, 0x10, 0xFF, 0xFE, 0, 3]),
            Some(Event::Moved(-2, 3))
        );
        assert_eq!(of(&[1, 17, 0, 0xFF]), Some(Event::Turned(-1)));
        assert_eq!(
            of(&[1, 8, 0, 90, 50, 1]),
            Some(Event::Battery {
                percent: Some(90),
                charging: true
            })
        );
        assert_eq!(of(&[1, 4, 0, 1, 1, 1]), Some(Event::Awake));
        // Another device, an answer to a program, a feature not followed.
        assert_eq!(of(&[2, 10, 0, 0, 0x53]), None);
        assert_eq!(of(&[1, 10, 0x0A, 0, 0x53]), None);
        assert_eq!(of(&[1, 9, 0]), None);
        // One it has not got is at 0, where another feature is.
        assert_eq!(
            event(1, &Places::default(), &[0x11, 1, 0, 0, 1, 0, 0]),
            None
        );
        assert_eq!(event(1, &places, &[0x11, 1]), None);
        let status = |flags| link(1, &[0x10, 1, 0x41, 4, flags, 0x7B, 0x40]);
        assert_eq!((status(0x02), status(0x42)), (Some(true), Some(false)));
        assert_eq!(link(2, &[0x10, 1, 0x41, 4, 0, 0, 0]), None);
    }

    /// Read on an MX Vertical, 2026-12-29.
    #[test]
    fn what_an_mx_vertical_says() {
        assert_eq!(diverted(&[0, 0x53, 1, 0, 0x53]), Some((true, false)));
        assert_eq!(diverted(&[0, 0x52, 0, 0, 0x52]), Some((false, false)));
        assert_eq!(hosts(&[3, 0]), Some((3, 0)));
        assert_eq!(hosts(&[3, 3]), None);
        let main = [0x00, 0x4D, 0x50, 0x4D, 0x16, 0x00, 0x00, 0x09, 0x01];
        assert_eq!(firmware(&main).as_deref(), Some("MPM16.00.B0009"));
        let boot = [0x01, 0x42, 0x4F, 0x54, 0x78, 0x00, 0x00, 0x09, 0x00];
        assert_eq!(firmware(&boot), None);
        let list = [0x00, 0x01, 0x90, 0xE0, 0x64, 0x0F, 0xA0, 0x00, 0x00];
        let values = dpi_values(&list).unwrap();
        assert_eq!(values.limits(), (400, 4000));
        for (asked, given) in [(0, 400), (649, 600), (650, 700), (9000, 4000)] {
            assert_eq!(values.nearest(asked), given);
        }
        assert_eq!(DpiValues::List(vec![400, 800]).nearest(700), 800);
    }

    #[test]
    fn requests() {
        let r = Query::Feature(feature::ADJUSTABLE_DPI).report(2);
        assert_eq!(r[..7], [0x11, 2, 0, 0x0C, 0x22, 0x01, 0]);
        assert_eq!(Query::Ping.report(1)[..7], [0x11, 1, 0, 0x1C, 0, 0, 0x5A]);
        assert_eq!(Query::Dpi { at: 9 }.report(1)[..5], [0x11, 1, 9, 0x2C, 0]);
    }

    #[test]
    fn answers_of_others_are_not_ours() {
        let asked = Query::Dpi { at: 9 }.report(1);
        let mut got = asked;
        got[5] = 7;
        assert_eq!(answer(&asked, &got), Answer::Data(&got[4..]));
        // Another device, another program, a short report.
        for (i, v) in [(1, 2), (3, 0x2A)] {
            let mut other = got;
            other[i] = v;
            assert_eq!(answer(&asked, &other), Answer::Other);
        }
        assert_eq!(answer(&asked, &got[..7]), Answer::Other);
        let mut refused = [0; LEN];
        refused[..6].copy_from_slice(&[0x11, 1, 0xFF, 9, 0x2C, 5]);
        assert_eq!(answer(&asked, &refused), Answer::Refused(5));
    }

    #[test]
    fn an_empty_place_is_told_by_the_receiver() {
        let got = [0x10, 2, 0x8F, 0, 0x1C, 9, 0];
        assert!(nobody_there(&Query::Ping.report(2), &got));
        assert!(!nobody_there(&Query::Ping.report(1), &got));
        // Another reason, as for a device out of reach.
        let other = [0x10, 2, 0x8F, 0, 0x1C, 4, 0];
        assert!(!nobody_there(&Query::Ping.report(2), &other));
    }

    #[test]
    fn values() {
        assert_eq!(version(&[4, 5, 0x5A]), Some((4, 5)));
        assert_eq!(version(&[4, 5, 0]), None);
        let info = [3, 1, 2, 3, 4, 0, 7, 0xB0, 0x20, 0x40, 0x7B, 0, 0, 0];
        assert_eq!(product_ids(&info), [0xB020, 0x407B]);
        assert_eq!(
            (battery(&[80]), battery(&[0]), battery(&[])),
            (Some(80), None, None)
        );
        let range = [0, 0x01, 0x90, 0xE0, 0x32, 0x0F, 0xA0, 0, 0];
        let (min, max, step) = (400, 4000, 50);
        assert_eq!(
            dpi_values(&range),
            Some(DpiValues::Range { min, max, step })
        );
        let list = [0, 0x01, 0x90, 0x03, 0x20, 0, 0];
        assert_eq!(dpi_values(&list), Some(DpiValues::List(vec![400, 800])));
        assert_eq!(dpi_values(&[0, 0, 0]), None);
        assert_eq!(dpi(&[0, 0x03, 0xE8, 0x03, 0xE8]), Some(1000));
        assert_eq!(dpi(&[0, 0, 0, 0x03, 0xE8]), Some(1000));
    }
}
