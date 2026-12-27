//! The Elgato Stream Decks, over USB HID: keys with a screen each, and what
//! some of them add (dials, a touch strip, sensors, pedals).
//!
//! The reports are those Elgato documents (docs.elgato.com/streamdeck/hid).
//! What is not there (the first model, the Studio, the Pedal) comes from
//! python-elgato-streamdeck, which has the MIT licence. Keys are read;
//! pictures, brightness and the maker's logo are sent. Nothing else is: no
//! firmware update, no change to what the device stores.
//!
//! Only the Mini was tried on a real device.

use hub_hid::{FeatureChannel, HidInterface, ReportChannel, ReportError};
use std::time::Duration;

/// What a slot is the number of: a key; then, for each dial, its turn to
/// the left, its press and its turn to the right; then the sensors.
pub const MOST_SLOTS: usize = 54;

const VID: u16 = 0x0FD9;
const WRITE: Duration = Duration::from_millis(500);
const BMP_HEADER: usize = 54;
/// A quick turn is not more steps than these.
const STEPS: u8 = 8;

/// Elgato's own program, which wants the device for itself.
const ELGATO: &str = "StreamDeck.exe";

/// How a model is spoken to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Speech {
    /// The first one, of 2017.
    First,
    /// The Mini in all its runs.
    Mini,
    /// All the others.
    Common,
}

/// How the screens are mounted: what is done to an upright picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mount {
    Upright,
    UpsideDown,
    /// A quarter turn to the left.
    OnItsSide,
    /// Rows for columns, as the Mini wants its files.
    Swapped,
}

/// A model.
#[derive(Debug, PartialEq, Eq)]
pub struct Kind {
    /// In the names of files.
    pub id: &'static str,
    pub name: &'static str,
    products: &'static [u16],
    /// The number Elgato gives to the model when it talks to plugins.
    pub number: u8,
    pub columns: usize,
    pub rows: usize,
    /// The screen of a key, in points.
    pub screen: Option<(usize, usize)>,
    mount: Mount,
    speech: Speech,
    pub dials: usize,
    /// The screen one can touch, above the dials.
    pub strip: Option<(usize, usize)>,
    /// Two of them, beside `bar`.
    pub sensors: usize,
    /// A screen that is only looked at.
    pub bar: Option<(usize, usize)>,
}

const PLAIN: Kind = Kind {
    id: "",
    name: "",
    products: &[],
    number: 0,
    columns: 5,
    rows: 3,
    screen: Some((72, 72)),
    mount: Mount::UpsideDown,
    speech: Speech::Common,
    dials: 0,
    strip: None,
    sensors: 0,
    bar: None,
};

pub static KINDS: [Kind; 9] = [
    Kind {
        id: "mini",
        name: "Stream Deck Mini",
        // The first one is the one tried.
        products: &[0x0063, 0x0090, 0x00B3, 0x00B8],
        number: 1,
        columns: 3,
        rows: 2,
        screen: Some((80, 80)),
        mount: Mount::Swapped,
        speech: Speech::Mini,
        ..PLAIN
    },
    Kind {
        id: "original",
        name: "Stream Deck",
        products: &[0x0060],
        speech: Speech::First,
        ..PLAIN
    },
    Kind {
        id: "mk2",
        name: "Stream Deck",
        products: &[0x006D, 0x0080, 0x00A5, 0x00B9],
        ..PLAIN
    },
    Kind {
        id: "xl",
        name: "Stream Deck XL",
        products: &[0x006C, 0x008F, 0x00BA],
        number: 2,
        columns: 8,
        rows: 4,
        screen: Some((96, 96)),
        ..PLAIN
    },
    Kind {
        id: "neo",
        name: "Stream Deck Neo",
        products: &[0x009A],
        number: 9,
        columns: 4,
        rows: 2,
        screen: Some((96, 96)),
        sensors: 2,
        bar: Some((248, 58)),
        ..PLAIN
    },
    Kind {
        id: "plus",
        name: "Stream Deck +",
        products: &[0x0084],
        number: 7,
        columns: 4,
        rows: 2,
        screen: Some((120, 120)),
        mount: Mount::Upright,
        dials: 4,
        strip: Some((800, 100)),
        ..PLAIN
    },
    Kind {
        id: "plus-xl",
        name: "Stream Deck + XL",
        products: &[0x00C6],
        number: 13,
        columns: 9,
        rows: 4,
        screen: Some((112, 112)),
        mount: Mount::OnItsSide,
        dials: 6,
        strip: Some((1200, 100)),
        ..PLAIN
    },
    Kind {
        id: "studio",
        name: "Stream Deck Studio",
        products: &[0x00AA],
        number: 10,
        columns: 16,
        rows: 2,
        screen: Some((80, 120)),
        mount: Mount::Upright,
        dials: 2,
        ..PLAIN
    },
    Kind {
        id: "pedal",
        name: "Stream Deck Pedal",
        products: &[0x0086],
        number: 5,
        columns: 3,
        rows: 1,
        screen: None,
        ..PLAIN
    },
];

impl Default for &'static Kind {
    fn default() -> Self {
        &KINDS[0]
    }
}

/// What a slot of a dial stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dial {
    Left,
    Press,
    Right,
}

/// What a slot is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Column and row.
    Key(usize, usize),
    Dial(usize, Dial),
    Sensor(usize),
}

/// A picture as the device wants it: three bytes a point, from the top left.
#[derive(Debug, PartialEq, Eq)]
pub struct Points {
    pub size: (usize, usize),
    pub rgb: Vec<u8>,
}

/// What the user did on the device.
#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    /// Slots that are down, or not.
    Slots(Vec<(usize, bool)>),
    /// A finger passed over the strip: to the next page, or to the one before.
    Pages(isize),
}

impl Kind {
    pub fn with_id(id: &str) -> Option<&'static Self> {
        KINDS.iter().find(|k| k.id == id)
    }

    pub fn keys(&self) -> usize {
        self.columns * self.rows
    }

    pub fn slots(&self) -> usize {
        self.keys() + self.dials * 3 + self.sensors
    }

    pub fn slot(&self, slot: usize) -> Slot {
        let Some(extra) = slot.checked_sub(self.keys()) else {
            return Slot::Key(slot % self.columns, slot / self.columns);
        };
        match extra.checked_sub(self.dials * 3) {
            Some(sensor) => Slot::Sensor(sensor),
            None => {
                let part = [Dial::Left, Dial::Press, Dial::Right][extra % 3];
                Slot::Dial(extra / 3, part)
            }
        }
    }

    /// The number of a slot, if there is such a one here.
    pub fn number_of(&self, slot: Slot) -> Option<usize> {
        let (there, number) = match slot {
            Slot::Key(column, row) => (
                column < self.columns && row < self.rows,
                row * self.columns + column,
            ),
            Slot::Dial(dial, part) => (dial < self.dials, self.dial(dial) + part as usize),
            Slot::Sensor(i) => (i < self.sensors, self.keys() + self.dials * 3 + i),
        };
        there.then_some(number)
    }

    /// The first slot of a dial.
    fn dial(&self, dial: usize) -> usize {
        self.keys() + dial * 3
    }

    /// Columns and rows as the user sees them, after quarter turns to the
    /// right.
    pub fn grid(&self, turns: u8) -> (usize, usize) {
        if turns.is_multiple_of(2) {
            (self.columns, self.rows)
        } else {
            (self.rows, self.columns)
        }
    }

    /// Column and row of a key as the user sees them.
    pub fn seen_at(&self, key: usize, turns: u8) -> (usize, usize) {
        let (column, row) = (key % self.columns, key / self.columns);
        match turns {
            1 => (self.rows - 1 - row, column),
            2 => (self.columns - 1 - column, self.rows - 1 - row),
            3 => (row, self.columns - 1 - column),
            _ => (column, row),
        }
    }

    /// An upright picture for one of the screens, as they are mounted.
    pub fn mounted(&self, rgb: &[u8], (w, h): (usize, usize)) -> Points {
        assert_eq!(rgb.len(), w * h * 3, "a whole picture");
        let size = match self.mount {
            Mount::Upright | Mount::UpsideDown => (w, h),
            Mount::OnItsSide | Mount::Swapped => (h, w),
        };
        let mut out = Vec::with_capacity(rgb.len());
        for row in 0..size.1 {
            for column in 0..size.0 {
                let (x, y) = match self.mount {
                    Mount::Upright => (column, row),
                    Mount::UpsideDown => (w - 1 - column, h - 1 - row),
                    Mount::OnItsSide => (w - 1 - row, column),
                    Mount::Swapped => (row, column),
                };
                let at = (y * w + x) * 3;
                out.extend_from_slice(&rgb[at..at + 3]);
            }
        }
        Points { size, rgb: out }
    }

    /// It wants BMP files, made by [`bitmap`]; the others want JPEG ones.
    pub fn wants_bitmaps(&self) -> bool {
        self.speech != Speech::Common
    }

    /// The first model counts the keys of a row from the right.
    fn wired(&self, key: usize) -> usize {
        match self.speech {
            Speech::First => key - key % self.columns + self.columns - 1 - key % self.columns,
            _ => key,
        }
    }

    fn report(&self) -> usize {
        match self.speech {
            Speech::First => 8191,
            _ => 1024,
        }
    }

    fn key_reports(&self, key: usize, file: &[u8]) -> Vec<Vec<u8>> {
        let wired = self.wired(key) as u8;
        let old = |part: usize, last: bool| {
            let mut head = vec![0x02, 0x01, part as u8, 0x00, u8::from(last), wired + 1];
            head.resize(16, 0);
            head
        };
        let length = self.report();
        match self.speech {
            // In two halves.
            Speech::First => reports(file, 7803, length, |i, last, _| old(i + 1, last)),
            Speech::Mini => reports(file, length - 16, length, |i, last, _| old(i, last)),
            Speech::Common => reports(file, length - 8, length, |i, last, len| {
                let ([a, b], [c, d]) = (short(len), short(i));
                vec![0x02, 0x07, wired, u8::from(last), a, b, c, d]
            }),
        }
    }

    /// A part of the strip, `x` points from its left.
    fn strip_reports(&self, x: usize, (w, h): (usize, usize), file: &[u8]) -> Vec<Vec<u8>> {
        let length = self.report();
        reports(file, length - 16, length, |i, last, len| {
            let mut head = vec![0x02, 0x0C];
            for number in [x, 0, w, h] {
                head.extend(short(number));
            }
            head.push(u8::from(last));
            head.extend(short(i));
            head.extend(short(len));
            head.push(0);
            head
        })
    }

    fn bar_reports(&self, file: &[u8]) -> Vec<Vec<u8>> {
        let length = self.report();
        reports(file, length - 8, length, |i, last, len| {
            let ([a, b], [c, d]) = (short(len), short(i));
            vec![0x02, 0x0B, 0x00, u8::from(last), a, b, c, d]
        })
    }

    fn brightness(&self, percent: u8) -> Vec<u8> {
        let percent = percent.min(100);
        match self.speech {
            Speech::Common => vec![0x03, 0x08, percent],
            _ => vec![0x05, 0x55, 0xAA, 0xD1, 0x01, percent],
        }
    }

    fn logo(&self) -> [u8; 2] {
        match self.speech {
            Speech::Common => [0x03, 0x02],
            _ => [0x0B, 0x63],
        }
    }

    /// What a report of the device says.
    fn read(&self, report: &[u8]) -> Option<Input> {
        let (id, rest) = report.split_first()?;
        if *id != 0x01 {
            return None;
        }
        if self.speech != Speech::Common {
            let keys = rest.get(..self.keys())?;
            let key = |i: usize| (i, keys[self.wired(i)] != 0);
            return Some(Input::Slots((0..keys.len()).map(key).collect()));
        }
        let said = rest.get(3..)?;
        match rest[0] {
            0x00 => {
                let down = said.get(..self.keys() + self.sensors)?;
                // The sensors come right after the keys; their slots, last.
                let slot = |i: usize| i + if i < self.keys() { 0 } else { self.dials * 3 };
                let down = down.iter().enumerate().map(|(i, d)| (slot(i), *d != 0));
                Some(Input::Slots(down.collect()))
            }
            0x02 => self.touched(said),
            0x03 => self.turned(said),
            _ => None,
        }
    }

    fn touched(&self, said: &[u8]) -> Option<Input> {
        const FLICK: u8 = 0x03;
        let at = |i: usize| {
            let pair = [*said.get(i)?, *said.get(i + 1)?];
            Some(usize::from(u16::from_le_bytes(pair)))
        };
        let x = at(2)?;
        if said[0] == FLICK {
            let end = at(6)?;
            return (end != x).then_some(Input::Pages(if end < x { 1 } else { -1 }));
        }
        let dial = x * self.dials / self.strip?.0;
        let press = self.number_of(Slot::Dial(dial, Dial::Press))?;
        Some(Input::Slots(vec![(press, true), (press, false)]))
    }

    fn turned(&self, said: &[u8]) -> Option<Input> {
        let (how, dials) = said.split_first()?;
        let dials = dials.get(..self.dials)?.iter().enumerate();
        let slot = |dial, part| self.dial(dial) + part as usize;
        let mut out = Vec::new();
        match how {
            0x00 => out.extend(dials.map(|(i, d)| (slot(i, Dial::Press), *d != 0))),
            0x01 => {
                for (i, by) in dials {
                    let by = *by as i8;
                    let part = if by < 0 { Dial::Left } else { Dial::Right };
                    for _ in 0..by.unsigned_abs().min(STEPS) {
                        out.extend([(slot(i, part), true), (slot(i, part), false)]);
                    }
                }
            }
            _ => return None,
        }
        Some(Input::Slots(out))
    }
}

fn short(number: usize) -> [u8; 2] {
    (number as u16).to_le_bytes()
}

/// `file` in parts of `share` bytes, each after what `head` says of it: its
/// number, whether it is the last one, its length.
fn reports(
    file: &[u8],
    share: usize,
    length: usize,
    head: impl Fn(usize, bool, usize) -> Vec<u8>,
) -> Vec<Vec<u8>> {
    let parts = file.chunks(share);
    let n = parts.len();
    let one = |(i, part): (usize, &[u8])| {
        let mut report = head(i, i + 1 == n, part.len());
        report.extend_from_slice(part);
        report.resize(length, 0);
        report
    };
    parts.enumerate().map(one).collect()
}

/// The Stream Decks plugged in.
pub fn find() -> Result<Vec<(HidInterface, &'static Kind)>, String> {
    let all = hub_hid::enumerate().map_err(|e| e.to_string())?;
    let ours = all.interfaces.into_iter().filter(|i| i.vendor_id == VID);
    let known = ours.filter_map(|i| {
        let kind = KINDS.iter().find(|k| k.products.contains(&i.product_id))?;
        // Not some other part of the same device.
        let fits = kind.screen.is_none() || usize::from(i.output_len) >= kind.report();
        fits.then_some((i, kind))
    });
    Ok(known.collect())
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
    kind: &'static Kind,
    /// None for the one without screens.
    pictures: Option<ReportChannel>,
    /// How long Windows wants each report.
    length: usize,
    settings: FeatureChannel,
}

impl Deck {
    pub fn open(iface: &HidInterface, kind: &'static Kind) -> Result<Self, String> {
        let pictures = kind.screen.map(|_| ReportChannel::open(iface));
        let mut deck = Self {
            kind,
            pictures: pictures.transpose().map_err(|e| e.to_string())?,
            length: iface.output_len.into(),
            settings: FeatureChannel::open(iface).map_err(|e| e.to_string())?,
        };
        // A picture another program left half sent would swallow ours.
        let mut blank = vec![0; kind.report()];
        blank[0] = 0x02;
        deck.send(vec![blank])?;
        Ok(deck)
    }

    fn send(&mut self, reports: Vec<Vec<u8>>) -> Result<(), String> {
        let Some(pictures) = &mut self.pictures else {
            return Ok(());
        };
        for mut report in reports {
            report.resize(self.length.max(report.len()), 0);
            pictures
                .write_numbered(&report, WRITE)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn set(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.pictures.is_none() {
            return Ok(());
        }
        self.settings.set_numbered(bytes).map_err(|e| e.to_string())
    }

    /// 0 (dark) to 100.
    pub fn brightness(&mut self, percent: u8) -> Result<(), String> {
        self.set(&self.kind.brightness(percent))
    }

    /// The maker's logo across the keys, as when it is plugged in.
    pub fn show_logo(&mut self) -> Result<(), String> {
        self.set(&self.kind.logo())
    }

    /// `None` if it does not say.
    pub fn firmware(&mut self) -> Option<String> {
        let (id, from) = match self.kind.speech {
            Speech::Common => (0x05, 6),
            _ => (0x04, 5),
        };
        let report = self.settings.get_numbered(id).ok()?;
        text(report.get(from..)?)
    }

    /// Shows `file` on the key `key` (from the top left, row by row).
    pub fn picture(&mut self, key: usize, file: &[u8]) -> Result<(), String> {
        self.send(self.kind.key_reports(key, file))
    }

    /// Shows `file`, `size` points large, on the strip.
    pub fn strip(&mut self, x: usize, size: (usize, usize), file: &[u8]) -> Result<(), String> {
        self.send(self.kind.strip_reports(x, size, file))
    }

    /// Shows `file` on the bar.
    pub fn bar(&mut self, file: &[u8]) -> Result<(), String> {
        self.send(self.kind.bar_reports(file))
    }
}

/// The keys, read on their own: they are listened to while pictures go out.
pub struct Keys(ReportChannel, &'static Kind);

impl Keys {
    pub fn open(iface: &HidInterface, kind: &'static Kind) -> Result<Self, String> {
        let open = if kind.screen.is_some() {
            ReportChannel::open
        } else {
            ReportChannel::open_input
        };
        let channel = open(iface).map_err(|e| e.to_string())?;
        Ok(Self(channel, kind))
    }

    /// What happened, once something does; `None` after `timeout`.
    pub fn read(&mut self, timeout: Duration) -> Result<Option<Input>, String> {
        match self.0.read_numbered(timeout) {
            Ok(report) => Ok(self.1.read(&report)),
            Err(ReportError::Timeout) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn text(bytes: &[u8]) -> Option<String> {
    let printed = bytes.iter().take_while(|b| b.is_ascii_graphic());
    let text: String = printed.map(|b| char::from(*b)).collect();
    (!text.is_empty()).then_some(text)
}

/// The BMP file of a picture.
pub fn bitmap(points: &Points) -> Vec<u8> {
    let (w, h) = points.size;
    // The rows of all of them are whole numbers of four bytes.
    assert_eq!(w % 4, 0, "no room is left at the end of a row");
    let data = w * h * 3;
    let mut out = Vec::with_capacity(BMP_HEADER + data);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((BMP_HEADER + data) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(BMP_HEADER as u32).to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(data as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    // Rows go from the bottom up in the file.
    for row in points.rgb.chunks(w * 3).rev() {
        for p in row.chunks(3) {
            out.extend_from_slice(&[p[2], p[1], p[0]]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(id: &str) -> &'static Kind {
        Kind::with_id(id).unwrap()
    }

    /// Black, with one red point.
    fn point(x: usize, y: usize, (w, h): (usize, usize)) -> Vec<u8> {
        let mut rgb = vec![0; w * h * 3];
        rgb[(y * w + x) * 3] = 255;
        rgb
    }

    fn red(points: &Points) -> (usize, usize) {
        let at = points.rgb.iter().position(|b| *b == 255).unwrap() / 3;
        (at % points.size.0, at / points.size.0)
    }

    #[test]
    fn every_model_is_told_apart() {
        let mut all: Vec<u16> = KINDS.iter().flat_map(|k| k.products).copied().collect();
        assert_eq!(all.len(), 17);
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 17);
        assert_eq!(KINDS.iter().map(Kind::slots).max(), Some(MOST_SLOTS));
        assert_eq!(<&Kind>::default().id, "mini");
        for kind in &KINDS {
            assert_eq!(Kind::with_id(kind.id), Some(kind));
            for slot in 0..kind.slots() {
                assert_eq!(kind.number_of(kind.slot(slot)), Some(slot), "{}", kind.name);
            }
        }
        assert_eq!(kind("mini").number_of(Slot::Key(3, 0)), None);
        assert_eq!(kind("xl").number_of(Slot::Dial(0, Dial::Left)), None);
        assert_eq!(kind("plus").slot(12), Slot::Dial(1, Dial::Press));
    }

    #[test]
    fn a_picture_goes_out_in_numbered_parts() {
        let mini = kind("mini");
        let file = bitmap(&mini.mounted(&[7; 80 * 80 * 3], (80, 80)));
        assert_eq!(file.len(), 19_254);
        let out = mini.key_reports(2, &file);
        assert_eq!(out.len(), 20);
        assert!(out.iter().all(|r| r.len() == 1024));
        assert_eq!(out[0][..7], [2, 1, 0, 0, 0, 3, 0]);
        assert_eq!(out[0][16..18], *b"BM");
        assert_eq!(out[19][..7], [2, 1, 19, 0, 1, 3, 0]);
        let back: Vec<u8> = out.iter().flat_map(|r| r[16..].to_vec()).collect();
        assert_eq!(back[..file.len()], file[..]);
    }

    #[test]
    fn the_first_model_has_its_own_way() {
        let first = kind("original");
        let file = bitmap(&first.mounted(&[7; 72 * 72 * 3], (72, 72)));
        let out = first.key_reports(5, &file);
        assert_eq!((file.len(), out.len()), (15_606, 2));
        assert!(out.iter().all(|r| r.len() == 8191));
        // The first of the second row is the tenth there.
        assert_eq!(out[0][..7], [2, 1, 1, 0, 0, 10, 0]);
        assert_eq!(out[1][..7], [2, 1, 2, 0, 1, 10, 0]);
        assert_eq!(out[1][16..16 + 7803], file[7803..]);
        let mut report = vec![0; 17];
        (report[0], report[10]) = (1, 1);
        let Some(Input::Slots(keys)) = first.read(&report) else {
            panic!("keys");
        };
        let down: Vec<_> = keys.into_iter().filter(|(_, down)| *down).collect();
        assert_eq!(down, [(5, true)]);
    }

    #[test]
    fn the_others_share_theirs() {
        let out = kind("xl").key_reports(31, &[9; 1500]);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|r| r.len() == 1024));
        assert_eq!(out[0][..9], [2, 7, 31, 0, 0xF8, 3, 0, 0, 9]);
        assert_eq!(out[1][..9], [2, 7, 31, 1, 0xE4, 1, 1, 0, 9]);
        let out = kind("plus").strip_reports(600, (200, 100), &[9; 1010]);
        let head = [2, 0x0C, 0x58, 2, 0, 0, 200, 0, 100, 0, 0, 0, 0, 0xF0, 3, 0];
        assert_eq!(out[0][..16], head);
        assert_eq!(out[1][10..18], [1, 1, 0, 2, 0, 0, 9, 9]);
        let out = kind("neo").bar_reports(&[9; 10]);
        assert_eq!(out[0][..9], [2, 0x0B, 0, 1, 10, 0, 0, 0, 9]);
        assert_eq!(kind("xl").brightness(130), [3, 8, 100]);
        assert_eq!(kind("mini").brightness(130), [5, 0x55, 0xAA, 0xD1, 1, 100]);
        assert_eq!(kind("neo").logo(), [3, 2]);
    }

    #[test]
    fn a_picture_is_turned_as_the_screens_are() {
        let top_right = |id: &str, size: (usize, usize)| {
            red(&kind(id).mounted(&point(size.0 - 1, 0, size), size))
        };
        assert_eq!(top_right("xl", (96, 96)), (0, 95));
        assert_eq!(top_right("plus", (120, 120)), (119, 0));
        assert_eq!(top_right("plus-xl", (112, 112)), (0, 0));
        assert_eq!(top_right("studio", (80, 120)), (79, 0));
        let strip = kind("plus-xl").mounted(&point(0, 0, (200, 100)), (200, 100));
        assert_eq!((strip.size, red(&strip)), ((100, 200), (0, 199)));

        let file = bitmap(&kind("mini").mounted(&point(79, 0, (80, 80)), (80, 80)));
        assert_eq!(file[BMP_HEADER..BMP_HEADER + 3], [0, 0, 255]);
        assert!(file[BMP_HEADER + 3..].iter().all(|b| *b == 0));
        // The point under it is beside it in the file.
        let file = bitmap(&kind("mini").mounted(&point(79, 1, (80, 80)), (80, 80)));
        assert_eq!(file[BMP_HEADER + 3..BMP_HEADER + 6], [0, 0, 255]);
    }

    #[test]
    fn keys_and_words_are_read() {
        let mini = kind("mini");
        let mut report = vec![0; 65];
        (report[0], report[6]) = (1, 1);
        let Some(Input::Slots(keys)) = mini.read(&report) else {
            panic!("keys");
        };
        assert_eq!(keys.len(), 6);
        assert!(keys.iter().all(|(slot, down)| *down == (*slot == 5)));
        assert_eq!(mini.read(&[2, 1, 1, 1, 1, 1, 1]), None);
        assert_eq!(mini.read(&[1, 1]), None);
        assert_eq!(text(b"2.02.001\0\0").as_deref(), Some("2.02.001"));
        assert_eq!(text(&[0; 4]), None);

        // The sensors of the Neo are its last slots.
        let mut report = [1, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        let Some(Input::Slots(keys)) = kind("neo").read(&report) else {
            panic!("keys");
        };
        assert_eq!((keys.len(), keys[9]), (10, (9, true)));
        report[0] = 2;
        assert_eq!(kind("neo").read(&report), None);
        let pedal = kind("pedal").read(&[1, 0, 3, 0, 0, 1, 0]);
        assert_eq!(
            pedal,
            Some(Input::Slots(vec![(0, false), (1, true), (2, false)]))
        );
    }

    #[test]
    fn dials_and_the_strip_are_read() {
        let plus = kind("plus");
        let turn = plus.read(&[1, 3, 5, 0, 1, 0, 0xFE, 1, 0]);
        let left = plus.number_of(Slot::Dial(1, Dial::Left)).unwrap();
        let right = plus.number_of(Slot::Dial(2, Dial::Right)).unwrap();
        let steps = [left, left, right]
            .map(|s| [(s, true), (s, false)])
            .concat();
        assert_eq!(turn, Some(Input::Slots(steps)));
        let press = plus.number_of(Slot::Dial(3, Dial::Press)).unwrap();
        let Some(Input::Slots(dials)) = plus.read(&[1, 3, 5, 0, 0, 0, 0, 0, 1]) else {
            panic!("dials");
        };
        assert_eq!((dials.len(), dials[3]), (4, (press, true)));
        // 650 points from the left: over the last one.
        let tap = plus.read(&[1, 2, 10, 0, 1, 0, 0x8A, 2, 50, 0]);
        assert_eq!(tap, Some(Input::Slots(vec![(press, true), (press, false)])));
        let flick = plus.read(&[1, 2, 14, 0, 3, 0, 0x8A, 2, 50, 0, 10, 0, 50, 0]);
        assert_eq!(flick, Some(Input::Pages(1)));
        // Cut short, or of who knows where.
        assert_eq!(plus.read(&[1, 2, 14, 0, 3, 0, 0x8A, 2, 50, 0, 10]), None);
        assert_eq!(plus.read(&[1, 2, 10, 0, 1, 0, 0xFF]), None);
        assert_eq!(plus.read(&[1, 2, 10, 0, 1, 0, 0xFF, 0xFF, 0, 0]), None);
        assert_eq!(plus.read(&[1]), None);
        assert_eq!(plus.read(&[1, 3, 5, 0]), None);
    }

    #[test]
    fn turned_keys_fill_the_grid() {
        for kind in &KINDS {
            for turns in 0..4 {
                let (columns, rows) = kind.grid(turns);
                let keys = (0..kind.keys()).map(|k| kind.seen_at(k, turns));
                let mut seen: Vec<_> = keys.collect();
                assert!(seen.iter().all(|(c, r)| *c < columns && *r < rows));
                seen.sort_unstable();
                seen.dedup();
                assert_eq!(seen.len(), kind.keys());
            }
        }
        assert_eq!(kind("mini").seen_at(0, 1), (1, 0));
    }
}
