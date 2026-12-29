//! Logitech HID++ 2.0, reading only: name, model, battery and DPI.
//!
//! A request names a device behind the receiver (1 to 6, or `0xFF` for one
//! connected by itself), a feature by its place in the device's own table,
//! and a function. [`Query`] is the closed list of what can be asked: none of
//! these functions changes the device.
//!
//! Follows Logitech's published HID++ 2.0 documents, as libratbag does.

/// Long report: 20 bytes, its id included.
pub const LONG: u8 = 0x11;
pub const LEN: usize = 20;
/// Vendor collection that carries the long reports, on a receiver.
pub const USAGE_PAGE: u16 = 0xFF00;
pub const USAGE_LONG: u16 = 0x0002;
/// The short ones (7 bytes): the receiver's own errors come here.
pub const USAGE_SHORT: u16 = 0x0001;
pub const SHORT_LEN: usize = 7;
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
}

impl Query {
    pub fn report(self, device: u8) -> Report {
        let (at, function, data) = match self {
            Query::Feature(id) => {
                let [high, low] = id.to_be_bytes();
                (0, 0, [high, low, 0])
            }
            Query::Ping => (0, 1, [0, 0, PING]),
            Query::Info { at } | Query::NameLength { at } | Query::BatteryStatus { at } => {
                (at, 0, [0; 3])
            }
            Query::Name { at, from } => (at, 1, [from, 0, 0]),
            Query::UnifiedBattery { at } | Query::DpiList { at } => (at, 1, [0; 3]),
            Query::Dpi { at } => (at, 2, [0; 3]),
        };
        let mut out = [0; LEN];
        out[..4].copy_from_slice(&[LONG, device, at, function << 4 | SOFTWARE]);
        out[4..7].copy_from_slice(&data);
        out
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

#[cfg(test)]
mod tests {
    use super::*;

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
