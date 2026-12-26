//! The AJAZZ AK33 RGB keyboard (`0C45:7903`), without I/O.
//!
//! Source: the code of the original "AJAZZ AK33 RGB Keyboard Driver" for
//! Windows, read and not run (2026-12-23). What is marked HYPOTHESIS below is
//! deduced and not stated by that code.
//!
//! The macros were read from the same code (2026-12-26) and not tried on a
//! keyboard yet.
//!
//! # Frames
//! 64-byte output reports with report ID `04` on the collection `FF1C:0092`;
//! the keyboard answers each with a 64-byte input report:
//!
//! | byte | |
//! |---|---|
//! | 0 | report ID `04` |
//! | 1–2 | sum of bytes 3–63, little endian |
//! | 3 | command (the answer repeats it) |
//! | 4 | length of the data |
//! | 5–6 | offset of the data, little endian |
//! | 7 | 0; in the answer `FE` or `FF` is an error |
//! | 8–63 | data |
//!
//! Changes to the configuration block, the keys, the macros and the colours go between
//! [`Command::Begin`] and [`Command::End`].
//!
//! The original also has a command that restarts the keyboard in firmware
//! update mode. It is left out on purpose and [`Command`] cannot express it.

use crate::ops::{Macro, MacroEvent};
use hub_i18n::tr;
use std::time::Duration;

pub const FRAME_LEN: usize = 64;
pub const DATA_LEN: usize = 56;
pub const REPORT_ID: u8 = 0x04;

/// Longest wait for an answer, tries, and pause between tries.
pub const TIMEOUT: Duration = Duration::from_millis(1000);
pub const TRIES: usize = 3;
pub const PAUSE: Duration = Duration::from_millis(10);

pub type Frame = [u8; FRAME_LEN];

/// Every command this project sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    Begin = 0x01,
    End = 0x02,
    ReadInfo = 0x03,
    WriteInfo = 0x04,
    ReadConfig = 0x05,
    WriteConfig = 0x06,
    ReadKeys = 0x07,
    WriteKeys = 0x08,
    ReadMacros = 0x09,
    WriteMacros = 0x0A,
    /// The factory key map.
    ReadDefaultKeys = 0x0F,
    ReadColors = 0x10,
    WriteColors = 0x11,
}

fn frame(command: Command, len: usize, offset: usize, data: &[u8]) -> Frame {
    debug_assert!(len <= DATA_LEN && data.len() <= DATA_LEN);
    let mut f = [0u8; FRAME_LEN];
    f[0] = REPORT_ID;
    f[3] = command as u8;
    f[4] = len as u8;
    f[5..7].copy_from_slice(&(offset as u16).to_le_bytes());
    f[8..8 + data.len()].copy_from_slice(data);
    let sum: u16 = f[3..].iter().map(|b| u16::from(*b)).sum();
    f[1..3].copy_from_slice(&sum.to_le_bytes());
    f
}

pub fn begin() -> Frame {
    frame(Command::Begin, 0, 0, &[])
}

pub fn end() -> Frame {
    frame(Command::End, 0, 0, &[])
}

/// Requests that read `total` bytes from `base`, `block` bytes at a time.
fn reads(command: Command, base: usize, total: usize, block: usize) -> Vec<Frame> {
    (0..total)
        .step_by(block)
        .map(|at| frame(command, block.min(total - at), base + at, &[]))
        .collect()
}

fn writes(command: Command, base: usize, data: &[u8], block: usize) -> Vec<Frame> {
    data.chunks(block)
        .enumerate()
        .map(|(i, c)| frame(command, c.len(), base + i * block, c))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReplyError {
    /// An answer to something else: keep waiting.
    #[error("answer to another command")]
    Other,
    #[error("the device refused the command")]
    Refused,
}

/// The data of the answer to `request`.
pub fn reply<'a>(request: &Frame, answer: &'a [u8]) -> Result<&'a [u8], ReplyError> {
    if answer.len() != FRAME_LEN || answer[0] != REPORT_ID || answer[3] != request[3] {
        return Err(ReplyError::Other);
    }
    if answer[7] >= 0xFE {
        return Err(ReplyError::Refused);
    }
    Ok(&answer[8..8 + usize::from(request[4])])
}

// --------------------------------------------------------------- info block

pub const INFO_LEN: usize = 0x2C;
pub const PROFILES: u8 = 3;
const ACTIVE_PROFILE: usize = 0x0A;
/// Room for the macros, in units of 128 bytes.
const MACRO_ROOM: usize = 0x0B;

/// The information block: read whole, written back whole with only the
/// active profile changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info([u8; INFO_LEN]);

impl Info {
    pub fn read() -> Vec<Frame> {
        reads(Command::ReadInfo, 0, INFO_LEN, INFO_LEN)
    }

    /// `None` when the block is not one the original would accept.
    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        let info = Self(data.try_into().ok()?);
        (info.0[ACTIVE_PROFILE] < PROFILES).then_some(info)
    }

    pub fn bytes(&self) -> &[u8; INFO_LEN] {
        &self.0
    }

    pub fn profile(&self) -> u8 {
        self.0[ACTIVE_PROFILE]
    }

    /// Bytes the keyboard has for its macros.
    pub fn macro_room(&self) -> usize {
        usize::from(self.0[MACRO_ROOM]) * 128
    }

    pub fn with_profile(mut self, profile: u8) -> Self {
        self.0[ACTIVE_PROFILE] = profile.min(PROFILES - 1);
        self
    }

    pub fn write(&self) -> Vec<Frame> {
        writes(Command::WriteInfo, 0, &self.0, INFO_LEN)
    }
}

// ------------------------------------------------------ configuration block

/// Each profile has its own block, one after the other. The original only
/// writes the first; the other two were read on the hardware (2026-12-23),
/// followed by the key maps.
pub const CONFIG_LEN: usize = 0x2A;
/// Brightness and speed have the positions 0–5.
pub const LEVEL_MAX: u8 = 5;

mod at {
    pub const EFFECT: usize = 0;
    pub const BRIGHTNESS: usize = 1;
    /// 0 is the fastest.
    pub const DELAY: usize = 2;
    pub const DIRECTION: usize = 3;
    pub const MULTICOLOUR: usize = 4;
    pub const COLOUR: usize = 5;
    pub const TEAM: usize = 0x11;
}

/// The configuration block. Bytes this project does not know are never
/// written: [`Config::changes`] sends only the ones that differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config([u8; CONFIG_LEN]);

impl Config {
    fn base(profile: u8) -> usize {
        usize::from(profile.min(PROFILES - 1)) * CONFIG_LEN
    }

    pub fn read(profile: u8) -> Vec<Frame> {
        reads(
            Command::ReadConfig,
            Self::base(profile),
            CONFIG_LEN,
            DATA_LEN,
        )
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        Some(Self(data.try_into().ok()?))
    }

    pub fn bytes(&self) -> &[u8; CONFIG_LEN] {
        &self.0
    }

    /// `None` for a number the original does not list.
    pub fn effect(&self) -> Option<Effect> {
        Effect::from_number(self.0[at::EFFECT])
    }

    pub fn set_effect(&mut self, e: Effect) {
        self.0[at::EFFECT] = e.number();
    }

    pub fn brightness(&self) -> u8 {
        self.0[at::BRIGHTNESS].min(LEVEL_MAX)
    }

    pub fn set_brightness(&mut self, v: u8) {
        self.0[at::BRIGHTNESS] = v.min(LEVEL_MAX);
    }

    /// 0 (slow) to [`LEVEL_MAX`] (fast).
    pub fn speed(&self) -> u8 {
        LEVEL_MAX - self.0[at::DELAY].min(LEVEL_MAX)
    }

    pub fn set_speed(&mut self, v: u8) {
        self.0[at::DELAY] = LEVEL_MAX - v.min(LEVEL_MAX);
    }

    pub fn direction(&self) -> Direction {
        if self.0[at::DIRECTION] == 0 {
            Direction::Second
        } else {
            Direction::First
        }
    }

    pub fn set_direction(&mut self, d: Direction) {
        self.0[at::DIRECTION] = match d {
            Direction::First => 1,
            Direction::Second => 0,
        };
    }

    pub fn multicolour(&self) -> bool {
        self.0[at::MULTICOLOUR] != 0
    }

    pub fn set_multicolour(&mut self, on: bool) {
        self.0[at::MULTICOLOUR] = u8::from(on);
    }

    pub fn colour(&self) -> [u8; 3] {
        [
            self.0[at::COLOUR],
            self.0[at::COLOUR + 1],
            self.0[at::COLOUR + 2],
        ]
    }

    pub fn set_colour(&mut self, rgb: [u8; 3]) {
        self.0[at::COLOUR..at::COLOUR + 3].copy_from_slice(&rgb);
    }

    pub fn team(&self) -> TeamColour {
        TeamColour::ALL[usize::from(self.0[at::TEAM].min(3))]
    }

    pub fn set_team(&mut self, c: TeamColour) {
        self.0[at::TEAM] = c as u8;
    }

    /// The original's factory lighting (the bytes known here).
    pub fn reset_lighting(&mut self) {
        self.set_effect(Effect::Drift);
        self.set_brightness(4);
        self.set_speed(4);
        self.set_direction(Direction::First);
        self.set_multicolour(true);
        self.set_colour([0xFF; 3]);
    }

    /// Writes of the bytes that differ from `before`, one per run of bytes.
    /// They go between [`begin`] and [`end`].
    pub fn changes(&self, before: &Config, profile: u8) -> Vec<Frame> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < CONFIG_LEN {
            if self.0[i] == before.0[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < CONFIG_LEN && self.0[i] != before.0[i] {
                i += 1;
            }
            out.push(frame(
                Command::WriteConfig,
                i - start,
                Self::base(profile) + start,
                &self.0[start..i],
            ));
        }
        out
    }
}

/// The two directions of an effect. The original draws them as two arrows
/// whose meaning depends on the effect, so they are only told apart here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// The factory one.
    First,
    Second,
}

/// The colour of effect 17: one of four.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TeamColour {
    Red = 0,
    Yellow = 1,
    Green = 2,
    Blue = 3,
}

impl TeamColour {
    pub const ALL: [Self; 4] = [Self::Red, Self::Yellow, Self::Green, Self::Blue];

    pub fn name(self) -> &'static str {
        match self {
            Self::Red => tr("Rosso", "Red"),
            Self::Yellow => tr("Giallo", "Yellow"),
            Self::Green => tr("Verde", "Green"),
            Self::Blue => tr("Blu", "Blue"),
        }
    }
}

/// An on-board effect, in the original's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Effect {
    Drift = 1,
    Clouds = 2,
    Winding = 3,
    Judgement = 4,
    Breathing = 5,
    Static = 6,
    Footprints = 7,
    Ripples = 8,
    Rush = 9,
    Snow = 10,
    Blossom = 11,
    Meteors = 12,
    Wings = 13,
    BuildUp = 14,
    Digital = 15,
    SideToSide = 16,
    Unity = 17,
    Passion = 18,
    Off = 19,
    /// The colours of [`Colors`].
    PerKey = 20,
}

impl Effect {
    pub const ALL: [Self; 20] = [
        Self::Drift,
        Self::Clouds,
        Self::Winding,
        Self::Judgement,
        Self::Breathing,
        Self::Static,
        Self::Footprints,
        Self::Ripples,
        Self::Rush,
        Self::Snow,
        Self::Blossom,
        Self::Meteors,
        Self::Wings,
        Self::BuildUp,
        Self::Digital,
        Self::SideToSide,
        Self::Unity,
        Self::Passion,
        Self::Off,
        Self::PerKey,
    ];

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn from_number(n: u8) -> Option<Self> {
        Self::ALL.get(usize::from(n).checked_sub(1)?).copied()
    }

    /// Named after what the keyboard shows (recorded on the hardware,
    /// 2026-12-25), each language in its own words. The original has poetic
    /// Chinese names only, which do not say what an effect does.
    pub fn name(self) -> &'static str {
        match self {
            Self::Drift => tr("Onda arcobaleno", "Rainbow wave"),
            Self::Clouds => tr("Onda lenta", "Slow wave"),
            Self::Winding => tr("Girandola", "Pinwheel"),
            Self::Judgement => tr("Cambio colore", "Colour cycle"),
            Self::Breathing => tr("Respiro", "Breathing"),
            Self::Static => tr("Colore fisso", "Solid colour"),
            Self::Footprints => tr("Tasto premuto", "Single key"),
            Self::Ripples => tr("Onda dal tasto", "Key ripple"),
            Self::Rush => tr("Fila del tasto", "Key row"),
            Self::Snow => tr("Colori casuali", "Random colours"),
            Self::Blossom => tr("Mosaico", "Mosaic"),
            Self::Meteors => tr("Arcobaleno che sale", "Rising rainbow"),
            Self::Wings => tr("Onde su e giù", "Up and down waves"),
            Self::BuildUp => tr("Esplosione", "Burst"),
            Self::Digital => tr("Pioggia di luci", "Light rain"),
            Self::SideToSide => tr("Avanti e indietro", "Back and forth"),
            Self::Unity => tr("Colore di squadra", "Team colour"),
            Self::Passion => tr("Anelli arcobaleno", "Rainbow rings"),
            Self::Off => tr("Spento", "Off"),
            Self::PerKey => tr("Colori per tasto", "Per-key colours"),
        }
    }

    /// The controls the original shows for each effect.
    pub fn has_brightness(self) -> bool {
        self != Self::Off
    }

    pub fn has_speed(self) -> bool {
        matches!(self.number(), 1..=5 | 7..=15)
    }

    pub fn has_direction(self) -> bool {
        matches!(self.number(), 1..=3 | 12 | 18)
    }

    /// Choice between one colour and many. The original does not show it for
    /// [`Self::SideToSide`], but the keyboard follows it there too and ignores
    /// the colour when it is on many (seen on the hardware, 2026-12-25).
    pub fn has_multicolour(self) -> bool {
        matches!(self.number(), 1..=3 | 5 | 7..=9 | 13..=16)
    }

    /// Takes a colour (with [`Self::has_multicolour`], when it is off).
    pub fn has_colour(self) -> bool {
        self.has_multicolour() || self == Self::Static
    }

    /// Dark until a key is pressed (seen on the hardware, 2026-12-25).
    pub fn answers_to_keys(self) -> bool {
        matches!(self, Self::Footprints | Self::Ripples | Self::Rush)
    }

    pub fn has_team(self) -> bool {
        self == Self::Unity
    }
}

// ------------------------------------------------------------------- slots

/// Positions of the key map and of the colour table. The two number the
/// keys differently.
pub const SLOTS: usize = 126;
const TABLE_LEN: usize = SLOTS * 3;
/// Positions of the key map that hold keys; the last 14 are for a number
/// pad, which this keyboard does not have. In the third profile the keyboard
/// keeps data of its own there and changes it when an effect is chosen (seen
/// on the hardware, 2026-12-23; HYPOTHESIS: 14 bytes for each profile), so
/// they are never written.
const KEY_SLOTS: usize = 112;
/// The original reads colours 18 keys at a time.
const COLOUR_BLOCK: usize = 18 * 3;

/// The colour of every key, for [`Effect::PerKey`]: one table for all the
/// profiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colors(Vec<[u8; 3]>);

fn triples(data: &[u8]) -> Option<Vec<[u8; 3]>> {
    (data.len() == TABLE_LEN).then(|| data.as_chunks().0.to_vec())
}

impl Colors {
    pub fn read() -> Vec<Frame> {
        reads(Command::ReadColors, 0, TABLE_LEN, COLOUR_BLOCK)
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        triples(data).map(Self)
    }

    pub fn get(&self, key: &Key) -> [u8; 3] {
        self.0[usize::from(key.led)]
    }

    pub fn set(&mut self, key: &Key, rgb: [u8; 3]) {
        self.0[usize::from(key.led)] = rgb;
    }

    /// One write for each key that differs from `before`, between [`begin`]
    /// and [`end`], as the original does when a key is clicked. Positions
    /// without a key are never written.
    pub fn changes(&self, before: &Colors) -> Vec<Frame> {
        KEYS.iter()
            .filter(|k| self.get(k) != before.get(k))
            .map(|k| {
                frame(
                    Command::WriteColors,
                    3,
                    usize::from(k.led) * 3,
                    &self.get(k),
                )
            })
            .collect()
    }
}

fn changed_blocks(
    command: Command,
    base: usize,
    now: &[[u8; 3]],
    before: &[[u8; 3]],
    block: usize,
) -> Vec<Frame> {
    let (now, before) = (now.concat(), before.concat());
    now.chunks(block)
        .zip(before.chunks(block))
        .enumerate()
        .filter(|(_, (n, b))| n != b)
        .map(|(i, (n, _))| frame(command, n.len(), base + i * block, n))
        .collect()
}

/// What each position does, for one profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyMap(Vec<[u8; 3]>);

impl KeyMap {
    pub fn read(profile: u8) -> Vec<Frame> {
        let base = usize::from(profile.min(PROFILES - 1)) * TABLE_LEN;
        reads(Command::ReadKeys, base, TABLE_LEN, DATA_LEN)
    }

    pub fn read_default() -> Vec<Frame> {
        reads(Command::ReadDefaultKeys, 0, TABLE_LEN, DATA_LEN)
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        triples(data).map(Self)
    }

    pub fn slots(&self) -> &[[u8; 3]] {
        &self.0
    }

    /// The positions of `key`: as in the original, those whose factory entry
    /// is the key's own.
    fn positions<'a>(key: &'a Key, default: &'a KeyMap) -> impl Iterator<Item = usize> + 'a {
        let own = Action::Key(key.usage).entry();
        (0..KEY_SLOTS).filter(move |i| key.usage != 0 && default.0[*i] == own)
    }

    /// `None` when the keyboard's factory map does not have the key.
    pub fn action(&self, key: &Key, default: &KeyMap) -> Option<Action> {
        Self::positions(key, default)
            .next()
            .map(|i| Action::from_entry(self.0[i]))
    }

    pub fn set(&mut self, key: &Key, default: &KeyMap, action: Action) {
        let positions: Vec<usize> = Self::positions(key, default).collect();
        for i in positions {
            self.0[i] = action.entry();
        }
    }

    /// The blocks that differ from `before`, between [`begin`] and [`end`].
    pub fn changes(&self, before: &KeyMap, profile: u8) -> Vec<Frame> {
        let base = usize::from(profile.min(PROFILES - 1)) * TABLE_LEN;
        changed_blocks(
            Command::WriteKeys,
            base,
            &self.0[..KEY_SLOTS],
            &before.0[..KEY_SLOTS],
            DATA_LEN,
        )
    }

    /// Whether every key does the same as in `other`.
    pub fn same_keys(&self, other: &KeyMap) -> bool {
        self.0[..KEY_SLOTS] == other.0[..KEY_SLOTS]
    }
}

/// What a key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Disabled,
    /// A HID keyboard usage, modifiers (`E0`–`E7`) included.
    Key(u8),
    Media(Media),
    /// A macro stored on the keyboard, by its position in [`Macros`].
    Macro(u8),
    /// Anything else: kept as it is, never offered.
    Other([u8; 3]),
}

impl Action {
    pub fn from_entry(e: [u8; 3]) -> Self {
        match e {
            [0, 0, 0] => Self::Disabled,
            [2, 2, usage] if usage != 0 => Self::Key(usage),
            [2, 1, bit] if bit.is_power_of_two() => Self::Key(0xE0 + bit.trailing_zeros() as u8),
            [3, lo, hi] => {
                Media::from_usage(u16::from_le_bytes([lo, hi])).map_or(Self::Other(e), Self::Media)
            }
            [5, 1, n] => Self::Macro(n),
            _ => Self::Other(e),
        }
    }

    pub fn entry(self) -> [u8; 3] {
        match self {
            Self::Disabled => [0, 0, 0],
            Self::Key(usage @ 0xE0..=0xE7) => [2, 1, 1 << (usage - 0xE0)],
            Self::Key(usage) => [2, 2, usage],
            Self::Media(m) => {
                let [lo, hi] = m.usage().to_le_bytes();
                [3, lo, hi]
            }
            Self::Macro(n) => [5, 1, n],
            Self::Other(e) => e,
        }
    }
}

/// The multimedia functions of the original (HID consumer usages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Media {
    Player,
    PlayPause,
    Stop,
    Previous,
    Next,
    VolumeDown,
    VolumeUp,
    Mute,
    Home,
    Refresh,
    StopLoading,
    Back,
    Forward,
    Favourites,
    Search,
    Computer,
    Calculator,
    Mail,
}

impl Media {
    pub const ALL: [Self; 18] = [
        Self::PlayPause,
        Self::Stop,
        Self::Previous,
        Self::Next,
        Self::VolumeDown,
        Self::VolumeUp,
        Self::Mute,
        Self::Player,
        Self::Home,
        Self::Back,
        Self::Forward,
        Self::Refresh,
        Self::StopLoading,
        Self::Search,
        Self::Favourites,
        Self::Computer,
        Self::Calculator,
        Self::Mail,
    ];

    pub fn usage(self) -> u16 {
        match self {
            Self::Player => 0x0183,
            Self::PlayPause => 0x00CD,
            Self::Stop => 0x00B7,
            Self::Previous => 0x00B6,
            Self::Next => 0x00B5,
            Self::VolumeDown => 0x00EA,
            Self::VolumeUp => 0x00E9,
            Self::Mute => 0x00E2,
            Self::Home => 0x0223,
            Self::Refresh => 0x0227,
            Self::StopLoading => 0x0226,
            Self::Back => 0x0224,
            Self::Forward => 0x0225,
            Self::Favourites => 0x022A,
            Self::Search => 0x0221,
            Self::Computer => 0x0194,
            Self::Calculator => 0x0192,
            Self::Mail => 0x018A,
        }
    }

    pub fn from_usage(usage: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.usage() == usage)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Player => tr("Lettore multimediale", "Media player"),
            Self::PlayPause => tr("Riproduci / pausa", "Play / pause"),
            Self::Stop => tr("Stop", "Stop"),
            Self::Previous => tr("Brano precedente", "Previous track"),
            Self::Next => tr("Brano successivo", "Next track"),
            Self::VolumeDown => tr("Volume giù", "Volume down"),
            Self::VolumeUp => tr("Volume su", "Volume up"),
            Self::Mute => tr("Muto", "Mute"),
            Self::Home => tr("Pagina iniziale", "Home page"),
            Self::Refresh => tr("Aggiorna pagina", "Refresh page"),
            Self::StopLoading => tr("Interrompi caricamento", "Stop loading"),
            Self::Back => tr("Pagina indietro", "Page back"),
            Self::Forward => tr("Pagina avanti", "Page forward"),
            Self::Favourites => tr("Preferiti", "Favourites"),
            Self::Search => tr("Cerca", "Search"),
            Self::Computer => tr("Computer", "My computer"),
            Self::Calculator => tr("Calcolatrice", "Calculator"),
            Self::Mail => tr("Posta", "Mail"),
        }
    }
}

// -------------------------------------------------------------------- keys

/// A physical key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// The id of `crate::layout` for the keys that layout has too.
    pub id: &'static str,
    /// HID usage it sends from the factory; 0 for Fn, which has none.
    pub usage: u8,
    /// Position in the colour table: row × 21 + column.
    pub led: u8,
}

const fn k(id: &'static str, usage: u8, led: u8) -> Key {
    Key { id, usage, led }
}

/// The 82 keys (ANSI).
#[rustfmt::skip]
pub const KEYS: [Key; 82] = [
    k("Esc", 0x29, 0),
    k("F1", 0x3A, 1), k("F2", 0x3B, 2), k("F3", 0x3C, 3), k("F4", 0x3D, 4),
    k("F5", 0x3E, 5), k("F6", 0x3F, 6), k("F7", 0x40, 7), k("F8", 0x41, 8),
    k("F9", 0x42, 9), k("F10", 0x43, 10), k("F11", 0x44, 11), k("F12", 0x45, 12),
    k("Fn", 0, 110), k("Delete", 0x4C, 56),
    k("Backquote", 0x35, 21),
    k("1", 0x1E, 22), k("2", 0x1F, 23), k("3", 0x20, 24), k("4", 0x21, 25),
    k("5", 0x22, 26), k("6", 0x23, 27), k("7", 0x24, 28), k("8", 0x25, 29),
    k("9", 0x26, 30), k("0", 0x27, 31), k("Minus", 0x2D, 32), k("Equal", 0x2E, 33),
    k("Backspace", 0x2A, 34), k("Home", 0x4A, 36),
    k("Tab", 0x2B, 42),
    k("Q", 0x14, 43), k("W", 0x1A, 44), k("E", 0x08, 45), k("R", 0x15, 46),
    k("T", 0x17, 47), k("Y", 0x1C, 48), k("U", 0x18, 49), k("I", 0x0C, 50),
    k("O", 0x12, 51), k("P", 0x13, 52), k("BracketLeft", 0x2F, 53),
    k("BracketRight", 0x30, 54), k("Backslash", 0x31, 55), k("PageUp", 0x4B, 37),
    k("CapsLock", 0x39, 63),
    k("A", 0x04, 64), k("S", 0x16, 65), k("D", 0x07, 66), k("F", 0x09, 67),
    k("G", 0x0A, 68), k("H", 0x0B, 69), k("J", 0x0D, 70), k("K", 0x0E, 71),
    k("L", 0x0F, 72), k("Semicolon", 0x33, 73), k("Quote", 0x34, 74),
    k("Enter", 0x28, 76), k("PageDown", 0x4E, 58),
    k("ShiftLeft", 0xE1, 84),
    k("Z", 0x1D, 86), k("X", 0x1B, 87), k("C", 0x06, 88), k("V", 0x19, 89),
    k("B", 0x05, 90), k("N", 0x11, 91), k("M", 0x10, 92), k("Comma", 0x36, 93),
    k("Period", 0x37, 94), k("Slash", 0x38, 95), k("ShiftRight", 0xE5, 97),
    k("ArrowUp", 0x52, 99), k("End", 0x4D, 57),
    k("ControlLeft", 0xE0, 105), k("MetaLeft", 0xE3, 106), k("AltLeft", 0xE2, 107),
    k("Space", 0x2C, 108), k("AltRight", 0xE6, 109), k("ControlRight", 0xE4, 113),
    k("ArrowLeft", 0x50, 119), k("ArrowDown", 0x51, 120), k("ArrowRight", 0x4F, 121),
];

pub fn key(id: &str) -> Option<&'static Key> {
    KEYS.iter().find(|k| k.id == id)
}

// ------------------------------------------------------------------ macros

/// Fixed part of the macro area: `AA 55`, size of the whole area, number of
/// macros, 1 when their names are stored, 8 unused bytes. The offset of each
/// macro follows (all u16 LE), then the macros: number of steps (u16), times
/// it is played, length of the name in UTF-16 units, the steps, the name.
///
/// A step is a u16 with the pause after it in 10 ms units (bits 0–11), its
/// kind (12–14) and whether it is a release (15), then two bytes: `1, bit`
/// for a modifier, `2, usage` for a key. That the pause comes after the step
/// and not before is a HYPOTHESIS, from how the original lists them.
const MACRO_HEAD: usize = 0x10;
const MACRO_MAGIC: u16 = 0x55AA;
const STEP_LEN: usize = 4;
const KEYBOARD: u8 = 2;
const RELEASE: u16 = 0x8000;
const PAUSE_UNITS: u16 = 0x0FFF;
/// Longest pause after a step.
pub const MACRO_PAUSE_MAX: u16 = PAUSE_UNITS * 10;
/// A key names its macro with one byte.
pub const MACROS_MAX: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMacro {
    /// Empty when the keyboard has no name for it.
    pub name: String,
    /// Times it is played for each press.
    pub times: u8,
    pub events: Vec<MacroEvent>,
}

impl StoredMacro {
    /// What the keyboard gives back for `m`: a loose pause joins the step
    /// before it, pauses are in tens of milliseconds.
    pub fn new(m: &Macro, times: u8) -> Self {
        let steps: Vec<[u8; STEP_LEN]> = steps(&m.events);
        Self {
            name: m.name.clone(),
            times: times.max(1),
            events: steps.into_iter().map(event).collect(),
        }
    }
}

/// `(kind, value, release, pause)` of an event; `None` for a loose pause.
fn parts(e: &MacroEvent) -> (Option<(u8, [u8; 2], bool)>, u16) {
    let key = |usage| {
        let [_, a, b] = Action::Key(usage).entry();
        [a, b]
    };
    match *e {
        MacroEvent::KeyDown { usage, delay_ms } => (Some((KEYBOARD, key(usage), false)), delay_ms),
        MacroEvent::KeyUp { usage, delay_ms } => (Some((KEYBOARD, key(usage), true)), delay_ms),
        MacroEvent::Other {
            kind,
            value,
            down,
            delay_ms,
        } => (Some((kind & 7, value.to_le_bytes(), !down)), delay_ms),
        // The library offers no mouse buttons for a keyboard.
        MacroEvent::MouseDown { delay_ms: ms, .. }
        | MacroEvent::MouseUp { delay_ms: ms, .. }
        | MacroEvent::Delay { ms } => (None, ms),
    }
}

fn steps(events: &[MacroEvent]) -> Vec<[u8; STEP_LEN]> {
    let mut out: Vec<(u8, [u8; 2], bool, u16)> = Vec::new();
    for e in events {
        match parts(e) {
            (Some((kind, value, release)), pause) => out.push((kind, value, release, pause)),
            (None, pause) => {
                if let Some(last) = out.last_mut() {
                    last.3 = last.3.saturating_add(pause);
                }
            }
        }
    }
    out.into_iter()
        .map(|(kind, [a, b], release, pause)| {
            let word = (pause / 10).min(PAUSE_UNITS)
                | u16::from(kind) << 12
                | if release { RELEASE } else { 0 };
            let [lo, hi] = word.to_le_bytes();
            [lo, hi, a, b]
        })
        .collect()
}

fn event([lo, hi, a, b]: [u8; STEP_LEN]) -> MacroEvent {
    let word = u16::from_le_bytes([lo, hi]);
    let delay_ms = (word & PAUSE_UNITS) * 10;
    let down = word & RELEASE == 0;
    let kind = (word >> 12 & 7) as u8;
    let key = match Action::from_entry([2, a, b]) {
        Action::Key(usage) if kind == KEYBOARD => Some(usage),
        _ => None,
    };
    match (key, down) {
        (Some(usage), true) => MacroEvent::KeyDown { usage, delay_ms },
        (Some(usage), false) => MacroEvent::KeyUp { usage, delay_ms },
        (None, _) => MacroEvent::Other {
            kind,
            value: u16::from_le_bytes([a, b]),
            down,
            delay_ms,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the macros do not fit in the device's memory")]
pub struct NoRoom;

/// Every macro on the keyboard, shared by the profiles.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Macros(pub Vec<StoredMacro>);

impl Macros {
    pub fn read_head() -> Vec<Frame> {
        Self::read(MACRO_HEAD)
    }

    /// The first `size` bytes of the area.
    pub fn read(size: usize) -> Vec<Frame> {
        reads(Command::ReadMacros, 0, size, DATA_LEN)
    }

    /// Size of the area from its fixed part; `None` when no macros were ever
    /// written, or the area cannot be one.
    pub fn size(head: &[u8], room: usize) -> Option<usize> {
        let size = usize::from(word(head, 2)?);
        (word(head, 0)? == MACRO_MAGIC && (MACRO_HEAD..=room).contains(&size)).then_some(size)
    }

    /// `None` when the area is damaged.
    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        if word(data, 0)? != MACRO_MAGIC {
            return None;
        }
        let named = word(data, 6)? == 1;
        (0..usize::from(word(data, 4)?))
            .map(|i| {
                let at = usize::from(word(data, MACRO_HEAD + i * 2)?);
                let end = at + STEP_LEN + usize::from(word(data, at)?) * STEP_LEN;
                let events = data
                    .get(at + STEP_LEN..end)?
                    .as_chunks::<STEP_LEN>()
                    .0
                    .iter()
                    .map(|s| event(*s))
                    .collect();
                let units = if named { usize::from(data[at + 3]) } else { 0 };
                let name: Vec<u16> = (0..units)
                    .map(|n| word(data, end + n * 2))
                    .collect::<Option<_>>()?;
                Some(StoredMacro {
                    name: String::from_utf16_lossy(&name),
                    times: data[at + 2].max(1),
                    events,
                })
            })
            .collect::<Option<_>>()
            .map(Self)
    }

    fn build(&self, named: bool, room: usize) -> Option<Vec<u8>> {
        let named = named && self.0.iter().any(|m| !m.name.is_empty());
        let mut out = vec![0u8; MACRO_HEAD + self.0.len() * 2];
        for (i, m) in self.0.iter().enumerate() {
            let at = u16::try_from(out.len()).ok()?.to_le_bytes();
            out[MACRO_HEAD + i * 2..][..2].copy_from_slice(&at);
            let steps = steps(&m.events);
            let name: Vec<u16> = if named {
                m.name.encode_utf16().take(255).collect()
            } else {
                Vec::new()
            };
            out.extend(u16::try_from(steps.len()).ok()?.to_le_bytes());
            out.extend([m.times.max(1), name.len() as u8]);
            out.extend(steps.concat());
            out.extend(name.iter().flat_map(|u| u.to_le_bytes()));
        }
        let size = u16::try_from(out.len()).ok()?;
        if out.len() > room || self.0.len() > MACROS_MAX {
            return None;
        }
        for (at, v) in [
            (0, MACRO_MAGIC),
            (2, size),
            (4, self.0.len() as u16),
            (6, named.into()),
        ] {
            out[at..at + 2].copy_from_slice(&v.to_le_bytes());
        }
        Some(out)
    }

    /// The area. As in the original, the names are left out when only they
    /// do not fit.
    pub fn bytes(&self, room: usize) -> Result<Vec<u8>, NoRoom> {
        self.build(true, room)
            .or_else(|| self.build(false, room))
            .ok_or(NoRoom)
    }

    /// Whether the names fit too.
    pub fn names_fit(&self, room: usize) -> bool {
        self.build(true, room).is_some()
    }

    /// The whole area, between [`begin`] and [`end`]; in the original the
    /// key maps follow it.
    pub fn write(&self, room: usize) -> Result<Vec<Frame>, NoRoom> {
        Ok(writes(
            Command::WriteMacros,
            0,
            &self.bytes(room)?,
            DATA_LEN,
        ))
    }
}

fn word(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: usize = 1024;

    /// The macro of the original's tutorial: Q and A pressed and released.
    fn qa() -> StoredMacro {
        StoredMacro {
            name: "Qà".into(),
            times: 1,
            events: vec![
                MacroEvent::KeyDown {
                    usage: 0x14,
                    delay_ms: 50,
                },
                MacroEvent::KeyUp {
                    usage: 0x14,
                    delay_ms: 50,
                },
                MacroEvent::KeyDown {
                    usage: 0xE1,
                    delay_ms: 50,
                },
                MacroEvent::KeyUp {
                    usage: 0xE1,
                    delay_ms: 0,
                },
            ],
        }
    }

    #[test]
    fn the_macro_area_is_the_original_s() {
        let bytes = Macros(vec![qa()]).bytes(ROOM).unwrap();
        let expected = [
            &[0xAA, 0x55, 0x2A, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0][..],
            &[0x12, 0],
            &[4, 0, 1, 2],
            &[5, 0x20, 2, 0x14],
            &[5, 0xA0, 2, 0x14],
            &[5, 0x20, 1, 2],
            &[0, 0xA0, 1, 2],
            &[b'Q', 0, 0xE0, 0],
        ]
        .concat();
        assert_eq!(bytes, expected);
    }

    #[test]
    fn macros_come_back_as_written() {
        let odd = StoredMacro {
            name: String::new(),
            times: 200,
            events: vec![MacroEvent::Other {
                kind: 4,
                value: 0x81,
                down: false,
                delay_ms: MACRO_PAUSE_MAX,
            }],
        };
        let empty = StoredMacro {
            name: "vuota".into(),
            times: 1,
            events: vec![],
        };
        let all = Macros(vec![qa(), odd, empty]);
        let bytes = all.bytes(ROOM).unwrap();
        assert_eq!(Macros::size(&bytes[..MACRO_HEAD], ROOM), Some(bytes.len()));
        assert_eq!(Macros::from_bytes(&bytes), Some(all));
    }

    #[test]
    fn names_go_first_when_there_is_no_room() {
        let all = Macros(vec![qa()]);
        assert!(all.names_fit(42) && !all.names_fit(41));
        let bare = all.bytes(41).unwrap();
        assert_eq!(bare.len(), 38);
        let back = Macros::from_bytes(&bare).unwrap();
        assert_eq!(
            (back.0[0].name.as_str(), &back.0[0].events),
            ("", &qa().events)
        );
        assert_eq!(all.bytes(37), Err(NoRoom));
    }

    #[test]
    fn a_loose_pause_joins_the_step_before() {
        let m = Macro {
            name: "x".into(),
            events: vec![
                MacroEvent::Delay { ms: 500 },
                MacroEvent::KeyDown {
                    usage: 4,
                    delay_ms: 35,
                },
                MacroEvent::Delay { ms: 100 },
            ],
        };
        assert_eq!(
            StoredMacro::new(&m, 0),
            StoredMacro {
                name: "x".into(),
                times: 1,
                events: vec![MacroEvent::KeyDown {
                    usage: 4,
                    delay_ms: 130
                }],
            }
        );
    }

    #[test]
    fn a_damaged_macro_area_is_not_believed() {
        let good = Macros(vec![qa()]).bytes(ROOM).unwrap();
        assert_eq!(Macros::size(&[0xFF; MACRO_HEAD], ROOM), None);
        assert_eq!(Macros::size(&good, good.len() - 1), None);
        for n in 0..good.len() {
            assert_eq!(Macros::from_bytes(&good[..n]), None, "{n}");
        }
        for (at, v) in [(4, 9), (0x10, 0xFF), (0x13, 0xFF)] {
            let mut bad = good.clone();
            bad[at] = v;
            assert_eq!(Macros::from_bytes(&bad), None, "{at}");
        }
    }

    fn default_map() -> KeyMap {
        let mut slots = vec![[0u8; 3]; SLOTS];
        for (i, k) in KEYS.iter().filter(|k| k.usage != 0).enumerate() {
            slots[8 + i] = Action::Key(k.usage).entry();
        }
        KeyMap(slots)
    }

    #[test]
    fn every_effect_has_its_own_name() {
        let names: std::collections::HashSet<_> = Effect::ALL.map(Effect::name).into();
        assert_eq!(names.len(), Effect::ALL.len());
    }

    #[test]
    fn frames_carry_the_sum_of_what_follows_it() {
        let b = begin();
        assert_eq!(b[..8], [4, 1, 0, 1, 0, 0, 0, 0]);
        let r = &Config::read(1)[0];
        assert_eq!(r[..8], [4, 0x59, 0, 5, 0x2A, 0x2A, 0, 0]);
        // A sum over one byte.
        let f = frame(Command::WriteConfig, 3, 0x105, &[0xFF, 0xFF, 0xFF]);
        assert_eq!(u16::from_le_bytes([f[1], f[2]]), 6 + 3 + 5 + 1 + 3 * 0xFF);
        assert_eq!(f[5..11], [5, 1, 0, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn answers_are_matched_and_checked() {
        let request = Info::read()[0];
        let mut answer = request;
        answer[8 + ACTIVE_PROFILE] = 2;
        let data = reply(&request, &answer).unwrap();
        assert_eq!(data.len(), INFO_LEN);
        assert_eq!(Info::from_bytes(data).unwrap().profile(), 2);
        answer[7] = 0xFF;
        assert_eq!(reply(&request, &answer), Err(ReplyError::Refused));
        assert_eq!(reply(&begin(), &answer), Err(ReplyError::Other));
        assert_eq!(reply(&request, &answer[1..]), Err(ReplyError::Other));
    }

    #[test]
    fn tables_are_read_whole() {
        for frames in [KeyMap::read(2), KeyMap::read_default(), Colors::read()] {
            assert_eq!(frames.len(), 7);
            let n: usize = frames.iter().map(|f| usize::from(f[4])).sum();
            assert_eq!(n, TABLE_LEN);
        }
        let last = KeyMap::read(2)[6];
        assert_eq!(
            usize::from(u16::from_le_bytes([last[5], last[6]])),
            2 * 0x17A + 6 * 0x38
        );
        assert_eq!(last[4], 0x2A);
    }

    #[test]
    fn only_changed_bytes_are_written() {
        let before = Config([0; CONFIG_LEN]);
        let mut c = before;
        assert!(c.changes(&before, 0).is_empty());
        c.set_effect(Effect::Static);
        c.set_colour([1, 2, 3]);
        let w = c.changes(&before, 2);
        assert_eq!(w[0][5], 0x54);
        let w = c.changes(&before, 0);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0][3..9], [6, 1, 0, 0, 0, 6]);
        assert_eq!(w[1][3..11], [6, 3, 5, 0, 0, 1, 2, 3]);
    }

    #[test]
    fn colours_are_written_one_key_at_a_time() {
        let before = Colors(vec![[0; 3]; SLOTS]);
        let mut c = before.clone();
        // A position without a key is never sent.
        c.0[125] = [9; 3];
        assert!(c.changes(&before).is_empty());
        c.set(key("Space").unwrap(), [1, 2, 3]);
        let w = c.changes(&before);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0][3..11], [0x11, 3, 0x44, 1, 0, 1, 2, 3]);
    }

    #[test]
    fn factory_lighting_is_the_original_s() {
        let mut c = Config([0; CONFIG_LEN]);
        c.reset_lighting();
        assert_eq!(c.bytes()[..8], [1, 4, 1, 1, 1, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn the_keyboard_s_own_data_is_never_written() {
        let before = default_map();
        let mut now = before.clone();
        now.0[KEY_SLOTS] = [8, 2, 0x5A];
        assert!(now.changes(&before, 2).is_empty());
        assert!(now.same_keys(&before));
        now.set(key("F12").unwrap(), &before, Action::Disabled);
        assert_eq!(now.changes(&before, 2).len(), 1);
        assert!(!now.same_keys(&before));
    }

    #[test]
    fn speed_is_stored_as_a_delay() {
        let mut c = Config([0; CONFIG_LEN]);
        assert_eq!(c.speed(), LEVEL_MAX);
        c.set_speed(0);
        assert_eq!(c.bytes()[at::DELAY], LEVEL_MAX);
        c.set_speed(2);
        assert_eq!((c.bytes()[at::DELAY], c.speed()), (3, 2));
    }

    #[test]
    fn effects_follow_their_numbers() {
        for (i, e) in Effect::ALL.iter().enumerate() {
            assert_eq!(usize::from(e.number()), i + 1);
            assert_eq!(Effect::from_number(e.number()), Some(*e));
        }
        assert_eq!(Effect::from_number(0), None);
        assert_eq!(Effect::from_number(21), None);
    }

    #[test]
    fn actions_round_trip() {
        for e in [
            [0, 0, 0],
            [2, 2, 0x04],
            [2, 1, 0x40],
            [3, 0xCD, 0],
            [3, 0x23, 2],
            [5, 1, 4],
            [5, 2, 2],
            [5, 0, 0],
            [3, 0x55, 5],
        ] {
            assert_eq!(Action::from_entry(e).entry(), e);
        }
        assert_eq!(Action::from_entry([2, 1, 0x40]), Action::Key(0xE6));
        for m in Media::ALL {
            assert_eq!(
                Action::from_entry(Action::Media(m).entry()),
                Action::Media(m)
            );
        }
    }

    #[test]
    fn a_key_is_found_by_its_factory_entry() {
        let default = default_map();
        let mut map = default.clone();
        let a = key("A").unwrap();
        map.set(a, &default, Action::Media(Media::Mute));
        assert_eq!(map.action(a, &default), Some(Action::Media(Media::Mute)));
        let w = map.changes(&default, 1);
        assert_eq!(w.len(), 1);
        assert!(usize::from(u16::from_le_bytes([w[0][5], w[0][6]])) >= 0x17A);
        // Fn is not in the map: never written.
        let fn_key = key("Fn").unwrap();
        map.set(fn_key, &default, Action::Disabled);
        assert_eq!(map.action(fn_key, &default), None);
        map.set(a, &default, Action::Key(a.usage));
        assert_eq!(map, default);
    }

    #[test]
    fn keys_are_distinct() {
        for (i, a) in KEYS.iter().enumerate() {
            assert!(usize::from(a.led) < SLOTS);
            for b in &KEYS[i + 1..] {
                assert!(a.id != b.id && a.led != b.led && a.usage != b.usage);
            }
            if let Some(l) = crate::layout::key(a.id) {
                assert_eq!(l.usage, a.usage, "{}", a.id);
            }
        }
    }

    #[test]
    fn nothing_but_known_commands_is_sent() {
        let mut other = Config([1; CONFIG_LEN]);
        other.set_effect(Effect::PerKey);
        let default = default_map();
        let black = Colors(vec![[0; 3]; SLOTS]);
        let white = Colors(vec![[255; 3]; SLOTS]);
        let info = Info([0; INFO_LEN]).with_profile(1);
        let all = [
            vec![begin(), end()],
            Info::read(),
            info.write(),
            Config::read(2),
            other.changes(&Config([0; CONFIG_LEN]), 2),
            KeyMap::read(0),
            KeyMap::read_default(),
            default.changes(&KeyMap(vec![[0; 3]; SLOTS]), 2),
            Macros::read(ROOM),
            Macros(vec![qa(); 9]).write(ROOM).unwrap(),
            Colors::read(),
            white.changes(&black),
        ]
        .concat();
        for f in all {
            assert!(matches!(f[3], 1..=0x0A | 0x0F..=0x11), "{:02X}", f[3]);
            assert!(usize::from(f[4]) <= DATA_LEN && f[7] == 0);
        }
    }
}
