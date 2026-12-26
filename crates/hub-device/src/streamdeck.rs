//! The Elgato Stream Deck Mini: six keys with a screen each, over USB HID.
//!
//! The reports are those Elgato documents
//! (docs.elgato.com/streamdeck/hid/module-6): keys are read, pictures,
//! brightness and the maker's logo are sent. Nothing else is: no firmware
//! update, no change to what the device stores.

use hub_hid::{FeatureChannel, HidInterface, ReportChannel, ReportError};
use std::time::Duration;

pub const KEYS: usize = 6;
/// Side of a key's screen, in points.
pub const SIDE: usize = 80;

const VID: u16 = 0x0FD9;
/// The first one is tested; the others are later runs of the same model,
/// which speak the same way.
const PIDS: [u16; 3] = [0x0063, 0x0090, 0x00B3];

/// One picture report, its ID included, and its share of the picture.
const REPORT: usize = 1024;
const HEADER: usize = 16;
const BMP_HEADER: usize = 54;
const WRITE: Duration = Duration::from_millis(500);

/// Elgato's own program, which wants the device for itself.
const ELGATO: &str = "StreamDeck.exe";

pub fn find() -> Result<Option<HidInterface>, String> {
    let all = hub_hid::enumerate().map_err(|e| e.to_string())?;
    Ok(all
        .interfaces
        .into_iter()
        .find(|i| i.vendor_id == VID && PIDS.contains(&i.product_id)))
}

/// Calls `changed` whenever a HID device comes or goes, until dropped.
pub fn watch(changed: impl Fn() + Send + Sync + 'static) -> Option<hub_hid::HotplugWatcher> {
    hub_hid::watch(move |_| changed())
        .inspect_err(|e| tracing::warn!(error = %e, "stream deck: no hot-plug notices"))
        .ok()
}

/// The processes of Elgato's program.
pub fn elgato_program() -> Vec<u32> {
    let found = hub_hid::find_processes(&[ELGATO]);
    found.into_iter().map(|p| p.pid).collect()
}

/// Which of these programs, by the name of their file, are running.
pub fn running(names: &[&str]) -> Vec<String> {
    let found = hub_hid::find_processes(names);
    let is = |n: &&&str| found.iter().any(|p| p.name.eq_ignore_ascii_case(n));
    names.iter().filter(is).map(|n| (*n).to_owned()).collect()
}

/// What is sent to the device.
pub struct Deck {
    pictures: ReportChannel,
    settings: FeatureChannel,
}

impl Deck {
    pub fn open(iface: &HidInterface) -> Result<Self, String> {
        let mut deck = Self {
            pictures: ReportChannel::open(iface).map_err(|e| e.to_string())?,
            settings: FeatureChannel::open(iface).map_err(|e| e.to_string())?,
        };
        // A picture another program left half sent would swallow ours.
        let mut blank = vec![0; REPORT];
        blank[0] = 0x02;
        deck.send(&blank)?;
        Ok(deck)
    }

    fn send(&mut self, report: &[u8]) -> Result<(), String> {
        self.pictures
            .write_numbered(report, WRITE)
            .map_err(|e| e.to_string())
    }

    /// 0 (dark) to 100.
    pub fn brightness(&mut self, percent: u8) -> Result<(), String> {
        self.settings
            .set_numbered(&brightness(percent))
            .map_err(|e| e.to_string())
    }

    /// The maker's logo across the keys, as when it is plugged in.
    pub fn show_logo(&mut self) -> Result<(), String> {
        self.settings
            .set_numbered(&[0x0B, 0x63])
            .map_err(|e| e.to_string())
    }

    /// `None` if it does not say.
    pub fn firmware(&mut self) -> Option<String> {
        let report = self.settings.get_numbered(0x04).ok()?;
        text(report.get(5..)?)
    }

    /// Shows `file`, made by [`bitmap`], on the key `key` (from the top
    /// left, row by row).
    pub fn picture(&mut self, key: usize, file: &[u8]) -> Result<(), String> {
        for report in reports(key, file) {
            self.send(&report)?;
        }
        Ok(())
    }
}

/// The keys, read on their own: they are listened to while pictures go out.
pub struct Keys(ReportChannel);

impl Keys {
    pub fn open(iface: &HidInterface) -> Result<Self, String> {
        ReportChannel::open(iface)
            .map(Self)
            .map_err(|e| e.to_string())
    }

    /// Which keys are down, once one of them moves; `None` after `timeout`.
    pub fn read(&mut self, timeout: Duration) -> Result<Option<[bool; KEYS]>, String> {
        match self.0.read_numbered(timeout) {
            Ok(report) => Ok(pressed(&report)),
            Err(ReportError::Timeout) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn brightness(percent: u8) -> [u8; 6] {
    [0x05, 0x55, 0xAA, 0xD1, 0x01, percent.min(100)]
}

fn pressed(report: &[u8]) -> Option<[bool; KEYS]> {
    let (id, rest) = report.split_first()?;
    let keys: [u8; KEYS] = rest.get(..KEYS)?.try_into().ok()?;
    (*id == 0x01).then(|| keys.map(|k| k != 0))
}

fn text(bytes: &[u8]) -> Option<String> {
    let printed = bytes.iter().take_while(|b| b.is_ascii_graphic());
    let text: String = printed.map(|b| char::from(*b)).collect();
    (!text.is_empty()).then_some(text)
}

fn reports(key: usize, file: &[u8]) -> impl Iterator<Item = Vec<u8>> {
    let parts = file.chunks(REPORT - HEADER);
    let last = parts.len() - 1;
    parts.enumerate().map(move |(i, part)| {
        let mut report = vec![0; REPORT];
        report[..6].copy_from_slice(&[
            0x02,
            0x01,
            i as u8,
            0x00,
            u8::from(i == last),
            key as u8 + 1,
        ]);
        report[HEADER..HEADER + part.len()].copy_from_slice(part);
        report
    })
}

/// The BMP file of a key: `rgb` is the upright picture, from the top left,
/// three bytes a point. The screens are mounted on their side.
pub fn bitmap(rgb: &[u8]) -> Vec<u8> {
    assert_eq!(rgb.len(), SIDE * SIDE * 3, "a whole key");
    let data = SIDE * SIDE * 3;
    let mut out = Vec::with_capacity(BMP_HEADER + data);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((BMP_HEADER + data) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(BMP_HEADER as u32).to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(SIDE as i32).to_le_bytes());
    out.extend_from_slice(&(SIDE as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(data as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    // Rows go from the bottom up in the file.
    for row in 0..SIDE {
        for column in 0..SIDE {
            let (x, y) = (SIDE - 1 - row, column);
            let at = (y * SIDE + x) * 3;
            out.extend_from_slice(&[rgb[at + 2], rgb[at + 1], rgb[at]]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_goes_out_in_numbered_parts() {
        let file = bitmap(&[7; SIDE * SIDE * 3]);
        assert_eq!(file.len(), 19_254);
        let out: Vec<_> = reports(2, &file).collect();
        assert_eq!(out.len(), 20);
        assert!(out.iter().all(|r| r.len() == REPORT));
        assert_eq!(out[0][..7], [2, 1, 0, 0, 0, 3, 0]);
        assert_eq!(out[0][16..18], *b"BM");
        assert_eq!(out[19][..7], [2, 1, 19, 0, 1, 3, 0]);
        let back: Vec<u8> = out.iter().flat_map(|r| r[16..].to_vec()).collect();
        assert_eq!(back[..file.len()], file[..]);
    }

    #[test]
    fn the_picture_is_turned_as_the_screens_are() {
        let mut rgb = vec![0; SIDE * SIDE * 3];
        // Top right point, red.
        rgb[(SIDE - 1) * 3] = 255;
        let file = bitmap(&rgb);
        assert_eq!(file[BMP_HEADER..BMP_HEADER + 3], [0, 0, 255]);
        assert!(file[BMP_HEADER + 3..].iter().all(|b| *b == 0));
    }

    #[test]
    fn keys_and_words_are_read() {
        let mut report = vec![0; 65];
        report[0] = 1;
        report[6] = 1;
        let keys = pressed(&report).unwrap();
        assert_eq!(keys, [false, false, false, false, false, true]);
        assert_eq!(pressed(&[2, 1, 1, 1, 1, 1, 1]), None);
        assert_eq!(pressed(&[1, 1]), None);
        assert_eq!(text(b"2.02.001\0\0").as_deref(), Some("2.02.001"));
        assert_eq!(text(&[0; 4]), None);
        assert_eq!(brightness(130), [5, 0x55, 0xAA, 0xD1, 1, 100]);
    }
}
