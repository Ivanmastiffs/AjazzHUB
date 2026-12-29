//! AJAZZ AJ179 PRO mouse (RongYuan PAN1080, `3151:4026`), without I/O.
//!
//! Every byte layout here was captured from the original AJAZZ Driver (R)
//! 3.2.20 talking to the user's mouse over the cable (2026-12-19), and read
//! in the app's code (class `CommonMsPan1080`). Offsets count from 0 in the
//! 64-byte payload of feature report 0 on interface 2 (usage page `0xFFFF`,
//! usage 2).
//!
//! - Header: `[cmd, b1..b6, checksum]`, checksum = `0xFF - sum(b0..b6)`;
//!   data from byte 8.
//! - A query is SET_FEATURE then GET_FEATURE, 10 ms before each; a write is
//!   SET_FEATURE alone, and nothing goes out for 100 ms after it (see
//!   [`QUERY_PAUSE`], [`WRITE_SETTLE`]).
//! - Onboard profiles: 8, each with its own keys and DPI table.

use crate::ops::macros::MacroEvent;
use std::time::Duration;

/// Payload of one feature report (the report ID is not counted).
pub const PAYLOAD_LEN: usize = 64;
pub type Report = [u8; PAYLOAD_LEN];

/// Wait before each SET_FEATURE and before each GET_FEATURE.
pub const QUERY_PAUSE: Duration = Duration::from_millis(10);
/// Quiet time after every write before the next command.
pub const WRITE_SETTLE: Duration = Duration::from_millis(100);

/// Onboard profiles ("Profile 1" … "Profile 8").
pub const PROFILES: u8 = 8;

/// Command bytes.
pub mod cmd {
    pub const FACTORY_RESET: u8 = 0x02;
    pub const SET_KEY_MATRIX: u8 = 0x09;
    pub const SET_MACRO: u8 = 0x16;
    pub const SET_KEY: u8 = 0x50;
    pub const SET_OPTIONS: u8 = 0x53;
    pub const SET_DPI: u8 = 0x54;
    pub const GET_FIRMWARE: u8 = 0x80;
    pub const GET_DEVICE_ID: u8 = 0x8F;
    pub const GET_KEYS: u8 = 0xD0;
    pub const GET_OPTIONS: u8 = 0xD3;
    pub const GET_DPI: u8 = 0xD4;
    pub const GET_BOOT: u8 = 0xF7;
}

/// A report with `header` at bytes 0..7, the checksum at byte 7 and `data`
/// from byte 8.
pub fn frame(header: &[u8], data: &[u8]) -> Report {
    let mut r = [0u8; PAYLOAD_LEN];
    let n = header.len().min(7);
    r[..n].copy_from_slice(&header[..n]);
    let m = data.len().min(PAYLOAD_LEN - 8);
    r[8..8 + m].copy_from_slice(&data[..m]);
    seal(&mut r);
    r
}

/// Writes the checksum of bytes 0..7 into byte 7.
fn seal(r: &mut Report) {
    let sum = r[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    r[7] = 0xFF - sum;
}

/// A query with only the command and, for per-profile reads, the profile.
pub fn query(command: u8, profile: Option<u8>) -> Report {
    match profile {
        Some(p) => frame(&[command, p], &[]),
        None => frame(&[command], &[]),
    }
}

// ------------------------------------------------------------------ device

/// The two AJ179 PRO models, told apart by the id `0x8F` returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant {
    pub id: u32,
    pub sensor: &'static str,
    pub dpi_slots: usize,
    pub dpi_min: u16,
    pub dpi_max: u16,
    /// DPI from which the step doubles (50 → 100).
    pub dpi_double_from: u16,
    /// Silent height (lift-off) options, in mm; option byte 52 is the index.
    pub lift_off: &'static [&'static str],
    pub default_dpi: &'static [u16],
    pub default_current: u8,
}

pub const PAW3395: Variant = Variant {
    id: 1851,
    sensor: "PAW3395",
    dpi_slots: 8,
    dpi_min: 50,
    dpi_max: 32_000,
    dpi_double_from: 16_000,
    lift_off: &["1", "2"],
    default_dpi: &[400, 800, 1200, 1600, 2400, 3200, 0, 0],
    default_current: 1,
};

pub const PAW3950: Variant = Variant {
    id: 3766,
    sensor: "PAW3950",
    dpi_slots: 6,
    dpi_min: 50,
    dpi_max: 42_000,
    dpi_double_from: 21_000,
    lift_off: &["0.7", "1", "2"],
    default_dpi: &[400, 800, 1200, 1600, 2400, 3200],
    default_current: 1,
};

/// The model with this device id.
pub fn variant(id: u32) -> Option<&'static Variant> {
    [&PAW3395, &PAW3950].into_iter().find(|v| v.id == id)
}

/// Device id from the reply to `0x8F` (u32 LE at bytes 1..4).
pub fn device_id(reply: &Report) -> Option<u32> {
    (reply[0] == cmd::GET_DEVICE_ID)
        .then(|| u32::from_le_bytes([reply[1], reply[2], reply[3], reply[4]]))
        .filter(|id| *id != u32::MAX)
}

/// Firmware version from the reply to `0x80` (u16 LE at bytes 1..2).
pub fn firmware(reply: &Report) -> Option<u16> {
    (reply[0] == cmd::GET_FIRMWARE)
        .then(|| u16::from_le_bytes([reply[1], reply[2]]))
        .filter(|v| *v != 0)
}

/// The mouse is in its bootloader (reply to `0xF7`): never touch it then.
pub fn in_bootloader(reply: &Report) -> bool {
    reply[7] == 1 && reply[8] == 1
}

/// Factory reset (`02 00 00 00 00 00 00 FD`).
pub fn factory_reset() -> Report {
    frame(&[cmd::FACTORY_RESET], &[])
}

// ----------------------------------------------------------------- options

/// Polling rate. Over the cable the original offers 125–1000 Hz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReportRate {
    Hz125,
    Hz250,
    Hz500,
    Hz1000,
    Hz2000,
    Hz4000,
    Hz8000,
}

impl ReportRate {
    /// The rates the original offers over the cable.
    pub const CABLE: [Self; 4] = [Self::Hz125, Self::Hz250, Self::Hz500, Self::Hz1000];
    /// Every rate, slowest first (8000 Hz only through an 8K receiver).
    pub const ALL: [Self; 7] = [
        Self::Hz125,
        Self::Hz250,
        Self::Hz500,
        Self::Hz1000,
        Self::Hz2000,
        Self::Hz4000,
        Self::Hz8000,
    ];

    pub fn hz(self) -> u32 {
        match self {
            Self::Hz125 => 125,
            Self::Hz250 => 250,
            Self::Hz500 => 500,
            Self::Hz1000 => 1000,
            Self::Hz2000 => 2000,
            Self::Hz4000 => 4000,
            Self::Hz8000 => 8000,
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::Hz125 => 8,
            Self::Hz250 => 4,
            Self::Hz500 => 2,
            Self::Hz1000 => 1,
            Self::Hz2000 => 0x84,
            Self::Hz4000 => 0x82,
            Self::Hz8000 => 0x81,
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.code() == code)
    }
}

/// Option block (`0xD3` read, `0x53` write): profile, polling rate,
/// debounce, corrections, sleep. Kept whole as read, so that a write
/// changes only what was edited, as the original does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    raw: Report,
}

const RIPPLE_BIT: u8 = 0x04;

impl Options {
    pub fn from_reply(reply: Report) -> Self {
        Self { raw: reply }
    }

    /// Active onboard profile, 0-based.
    pub fn profile(&self) -> u8 {
        self.raw[8].min(PROFILES - 1)
    }
    pub fn set_profile(&mut self, p: u8) {
        self.raw[8] = p.min(PROFILES - 1);
    }

    /// `None` for a code the original does not know (it shows 125 Hz).
    pub fn report_rate(&self) -> Option<ReportRate> {
        ReportRate::from_code(self.raw[9])
    }
    pub fn set_report_rate(&mut self, r: ReportRate) {
        self.raw[9] = r.code();
    }

    /// Key debounce, 1..10 (ms).
    pub fn debounce(&self) -> u8 {
        self.raw[10]
    }
    pub fn set_debounce(&mut self, v: u8) {
        self.raw[10] = v.clamp(1, 10);
    }

    /// Ripple correction (flags bit 2).
    pub fn ripple(&self) -> bool {
        self.raw[12] & RIPPLE_BIT != 0
    }
    pub fn set_ripple(&mut self, on: bool) {
        if on {
            self.raw[12] |= RIPPLE_BIT;
        } else {
            self.raw[12] &= !RIPPLE_BIT;
        }
    }

    /// Scroll emulation, 1..255 (ms).
    pub fn scroll_emulation(&self) -> u8 {
        self.raw[15]
    }
    pub fn set_scroll_emulation(&mut self, v: u8) {
        self.raw[15] = v.max(1);
    }

    /// Bluetooth standby, seconds; 0 = never.
    pub fn sleep_bluetooth(&self) -> u16 {
        u16::from_le_bytes([self.raw[40], self.raw[41]])
    }
    pub fn set_sleep_bluetooth(&mut self, s: u16) {
        self.raw[40..42].copy_from_slice(&s.to_le_bytes());
    }

    /// 2.4 GHz standby, seconds; 0 = never.
    pub fn sleep_wireless(&self) -> u16 {
        u16::from_le_bytes([self.raw[44], self.raw[45]])
    }
    pub fn set_sleep_wireless(&mut self, s: u16) {
        self.raw[44..46].copy_from_slice(&s.to_le_bytes());
    }

    /// Silent height: index into [`Variant::lift_off`].
    pub fn lift_off(&self) -> u8 {
        self.raw[52]
    }
    pub fn set_lift_off(&mut self, i: u8) {
        self.raw[52] = i;
    }

    /// Straight correction (angle snapping).
    pub fn angle_snap(&self) -> bool {
        self.raw[53] == 1
    }
    pub fn set_angle_snap(&mut self, on: bool) {
        self.raw[53] = u8::from(on);
    }

    /// The `0x53` write of this block: the read bytes with the header, the
    /// two constants the original always writes (bytes 17–18 = `FF 08`) and
    /// its zeroed ranges. Bytes 32..40 were zero in that capture (firmware
    /// 0x0301) but not on firmware 0x0303, which stores what is written
    /// there: they go back as read, as their meaning is unknown.
    pub fn write_report(&self) -> Report {
        let mut r = self.raw;
        r[..8].fill(0);
        r[0] = cmd::SET_OPTIONS;
        r[11] = 0;
        r[17] = 0xFF;
        r[18] = 0x08;
        r[19..24].fill(0);
        r[48..50].fill(0);
        r[61..].fill(0);
        seal(&mut r);
        r
    }
}

// --------------------------------------------------------------------- DPI

/// One DPI level. Off when `x == 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiLevel {
    pub x: u16,
    pub y: u16,
    pub color: [u8; 3],
}

impl DpiLevel {
    pub fn enabled(&self) -> bool {
        self.x != 0
    }
}

/// DPI table of one profile (`0xD4` read, `0x54` write).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DpiTable {
    /// Level in use, 0-based.
    pub current: u8,
    pub levels: Vec<DpiLevel>,
}

impl DpiTable {
    pub fn from_reply(reply: &Report) -> Self {
        let count = usize::from(reply[3]).min(8);
        let current = if reply[2] > 8 { 0 } else { reply[2] };
        let levels = (0..count)
            .map(|i| DpiLevel {
                x: u16::from_le_bytes([reply[8 + i * 2], reply[9 + i * 2]]),
                y: u16::from_le_bytes([reply[24 + i * 2], reply[25 + i * 2]]),
                color: [reply[40 + i * 3], reply[41 + i * 3], reply[42 + i * 3]],
            })
            .collect();
        Self { current, levels }
    }

    /// Fits the table to a model with `slots` levels. The mouse may report
    /// fewer (6 on the PAW3395 with firmware 0x0303, 8 with 0x0301): its
    /// own count is kept, and only an empty table is filled, with levels off.
    pub fn fit(&mut self, slots: usize) {
        if self.levels.is_empty() {
            let off = DpiLevel {
                x: 0,
                y: 0,
                color: [0xFF; 3],
            };
            self.levels.resize(slots, off);
        }
        self.levels.truncate(slots);
        if usize::from(self.current) >= self.levels.len() {
            self.current = 0;
        }
    }
    pub fn write_report(&self, profile: u8) -> Report {
        let mut r = [0u8; PAYLOAD_LEN];
        r[0] = cmd::SET_DPI;
        r[1] = profile;
        r[2] = if self.current > 8 { 0 } else { self.current };
        let n = self.levels.len().min(8);
        r[3] = n as u8;
        for (i, l) in self.levels.iter().take(n).enumerate() {
            r[8 + i * 2..10 + i * 2].copy_from_slice(&l.x.to_le_bytes());
            r[24 + i * 2..26 + i * 2].copy_from_slice(&l.y.to_le_bytes());
            r[40 + i * 3..43 + i * 3].copy_from_slice(&l.color);
        }
        seal(&mut r);
        r
    }
}

/// Colours of the levels as the mouse ships.
pub const DEFAULT_DPI_COLORS: [[u8; 3]; 8] = [
    [0xFF, 0x00, 0x00],
    [0x00, 0xFF, 0x00],
    [0x00, 0x00, 0xFF],
    [0x00, 0xFF, 0xFF],
    [0xFF, 0xFF, 0x00],
    [0xFF, 0x00, 0xFF],
    [0xFF, 0xFF, 0x00],
    [0xFF, 0xFF, 0xFF],
];

// -------------------------------------------------------------------- keys

/// The buttons that can be remapped, in the original's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Left,
    Right,
    WheelUp,
    WheelDown,
    Middle,
    Forward,
    Back,
}

impl Button {
    pub const ALL: [Self; 7] = [
        Self::Left,
        Self::Right,
        Self::WheelUp,
        Self::WheelDown,
        Self::Middle,
        Self::Forward,
        Self::Back,
    ];

    /// Slot of the 16-slot key matrix.
    pub fn slot(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Right => 1,
            Self::Middle => 2,
            Self::Forward => 3,
            Self::Back => 4,
            Self::WheelUp => 14,
            Self::WheelDown => 15,
        }
    }

    pub fn default_action(self) -> Action {
        Action::Mouse(match self {
            Self::Left => MouseFn::Left,
            Self::Right => MouseFn::Right,
            Self::Middle => MouseFn::Middle,
            Self::Forward => MouseFn::Forward,
            Self::Back => MouseFn::Back,
            Self::WheelUp => MouseFn::WheelUp,
            Self::WheelDown => MouseFn::WheelDown,
        })
    }

    /// The left and the right button. The mouse lets them be remapped, the
    /// app does not: nobody should be left without clicks.
    pub fn is_click(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// "Press" playback is not allowed on the wheel.
    pub fn is_wheel(self) -> bool {
        matches!(self, Self::WheelUp | Self::WheelDown)
    }
}

/// Mouse functions a button can perform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseFn {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    WheelUp,
    WheelDown,
}

impl MouseFn {
    pub const ALL: [Self; 7] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::WheelUp,
        Self::WheelDown,
        Self::Forward,
        Self::Back,
    ];

    fn bytes(self) -> [u8; 4] {
        match self {
            Self::Left => [1, 0, 0xF0, 0],
            Self::Right => [1, 0, 0xF1, 0],
            Self::Middle => [1, 0, 0xF2, 0],
            Self::Back => [1, 0, 0xF3, 0],
            Self::Forward => [1, 0, 0xF4, 0],
            Self::WheelUp => [1, 0, 0xF5, 1],
            Self::WheelDown => [1, 0, 0xF5, 0xFF],
        }
    }

    /// Code of the button in rapid fire and macros (`F0`…`F4`).
    pub fn button_code(self) -> Option<u8> {
        match self {
            Self::WheelUp | Self::WheelDown => None,
            other => Some(other.bytes()[2]),
        }
    }
}

/// Functions of the original's "Functions" list for this mouse, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Function {
    Fn,
    PreviousTrack,
    NextTrack,
    Stop,
    Mute,
    VolumeUp,
    VolumeDown,
    MediaPlayer,
    Calculator,
    Email,
    MyComputer,
    Search,
    Home,
    BrightnessUp,
    BrightnessDown,
    Refresh,
    ZoomIn,
    ZoomOut,
    DpiUp,
    DpiDown,
    DpiCycle,
    ProfileUp,
    ProfileDown,
    ProfileCycle,
}

impl Function {
    pub const ALL: [Self; 24] = [
        Self::Fn,
        Self::PreviousTrack,
        Self::NextTrack,
        Self::Stop,
        Self::Mute,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::MediaPlayer,
        Self::Calculator,
        Self::Email,
        Self::MyComputer,
        Self::Search,
        Self::Home,
        Self::BrightnessUp,
        Self::BrightnessDown,
        Self::Refresh,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::DpiUp,
        Self::DpiDown,
        Self::DpiCycle,
        Self::ProfileUp,
        Self::ProfileDown,
        Self::ProfileCycle,
    ];

    pub fn bytes(self) -> [u8; 4] {
        match self {
            Self::Fn => [0x0A, 1, 0, 0],
            Self::PreviousTrack => [3, 0, 0xB6, 0],
            Self::NextTrack => [3, 0, 0xB5, 0],
            Self::Stop => [3, 0, 0xB7, 0],
            Self::Mute => [3, 0, 0xE2, 0],
            Self::VolumeUp => [3, 0, 0xE9, 0],
            Self::VolumeDown => [3, 0, 0xEA, 0],
            Self::MediaPlayer => [3, 0, 0x83, 1],
            Self::Calculator => [3, 0, 0x92, 1],
            Self::Email => [3, 0, 0x8A, 1],
            Self::MyComputer => [3, 0, 0x94, 1],
            Self::Search => [3, 0, 0x21, 2],
            Self::Home => [3, 0, 0x23, 2],
            Self::BrightnessUp => [3, 0, 0x6F, 0],
            Self::BrightnessDown => [3, 0, 0x70, 0],
            Self::Refresh => [3, 0, 0x27, 2],
            Self::ZoomIn => [0, 0, 0xE3, 0x2E],
            Self::ZoomOut => [0, 0, 0xE3, 0x2D],
            Self::DpiUp => [0x14, 0, 1, 0],
            Self::DpiDown => [0x14, 0, 2, 0],
            Self::DpiCycle => [0x14, 0, 0, 0],
            Self::ProfileUp => [8, 0, 1, 0],
            Self::ProfileDown => [8, 0, 2, 0],
            Self::ProfileCycle => [8, 0, 3, 0],
        }
    }
}

/// How a macro bound to a button plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MacroMode {
    /// The repeat count stored with the macro.
    Repeat,
    /// Press to start, press again to stop.
    Toggle,
    /// Plays while the button is held.
    Hold,
}

impl MacroMode {
    fn code(self) -> u8 {
        match self {
            Self::Repeat => 0,
            Self::Toggle => 1,
            Self::Hold => 2,
        }
    }
}

/// What a button does (the 4 bytes of its slot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Disabled,
    Mouse(MouseFn),
    /// Up to three HID keyboard usages pressed together, in order.
    Combo([u8; 3]),
    Function(Function),
    /// Clicks `key` (HID usage, or a mouse button `F0`…`F4`) every
    /// `interval` ms, `count` times.
    RapidFire {
        key: u8,
        interval: u8,
        count: u8,
    },
    Macro {
        mode: MacroMode,
        slot: u8,
    },
    /// Bytes this app does not name, kept as they are.
    Other([u8; 4]),
}

impl Action {
    pub fn encode(self) -> [u8; 4] {
        match self {
            Self::Disabled => [0; 4],
            Self::Mouse(m) => m.bytes(),
            Self::Combo([a, b, c]) => [0, a, b, c],
            Self::Function(f) => f.bytes(),
            Self::RapidFire {
                key,
                interval,
                count,
            } => [0x0B, key, interval.max(1), count.max(1)],
            Self::Macro { mode, slot } => [9, mode.code(), slot, 0],
            Self::Other(b) => b,
        }
    }

    pub fn decode(b: [u8; 4]) -> Self {
        if b == [0; 4] {
            return Self::Disabled;
        }
        if let Some(m) = MouseFn::ALL.into_iter().find(|m| m.bytes() == b) {
            return Self::Mouse(m);
        }
        if let Some(f) = Function::ALL.into_iter().find(|f| f.bytes() == b) {
            return Self::Function(f);
        }
        match b {
            [0, k1, k2, k3] if k1 != 0 => Self::Combo([k1, k2, k3]),
            [0x0B, key, interval, count] => Self::RapidFire {
                key,
                interval,
                count,
            },
            [9, mode @ 0..=2, slot, _] => Self::Macro {
                mode: match mode {
                    0 => MacroMode::Repeat,
                    1 => MacroMode::Toggle,
                    _ => MacroMode::Hold,
                },
                slot,
            },
            other => Self::Other(other),
        }
    }
}

/// The 16 slots of a `0xD0` reply (no echo header: the reply is the matrix).
pub fn key_matrix(reply: &Report) -> [[u8; 4]; 16] {
    let mut m = [[0u8; 4]; 16];
    for (i, slot) in m.iter_mut().enumerate() {
        slot.copy_from_slice(&reply[i * 4..i * 4 + 4]);
    }
    m
}

/// What `button` does in a key matrix.
pub fn action_of(matrix: &[[u8; 4]; 16], button: Button) -> Action {
    Action::decode(matrix[usize::from(button.slot())])
}

/// `0x50`: one button of one profile.
pub fn key_report(profile: u8, button: Button, action: Action) -> Report {
    frame(&[cmd::SET_KEY, profile, button.slot()], &action.encode())
}

// ------------------------------------------------------------------ macros

/// Macro slots on the mouse (shared by the profiles).
pub const MACRO_SLOTS: u8 = 50;
/// Size of a macro buffer, repeat count included.
pub const MACRO_LEN: usize = 256;
/// The original's editor limit: 1 per key, 1 per short and 3 per long pause.
pub const MACRO_UNITS: usize = 248;
/// Data bytes per `0x16` report.
const MACRO_CHUNK: usize = 56;

/// Why a macro cannot be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MacroError {
    #[error("macro vuota")]
    Empty,
    #[error("macro troppo lunga per il mouse")]
    TooLong,
}

/// One step as the mouse plays it: a key or button and the pause after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroStep {
    /// HID keyboard usage, or a mouse button `F0`…`F4`.
    pub code: u8,
    pub down: bool,
    pub delay_ms: u16,
}

/// The library's events as mouse steps: every pause joins the step before
/// it (the mouse plays action, pause, action, pause…).
pub fn steps(events: &[MacroEvent]) -> Vec<MacroStep> {
    let mut out: Vec<MacroStep> = Vec::new();
    for e in events {
        let (code, down, delay) = match *e {
            MacroEvent::KeyDown { usage, delay_ms } => (usage, true, delay_ms),
            MacroEvent::KeyUp { usage, delay_ms } => (usage, false, delay_ms),
            MacroEvent::MouseDown { button, delay_ms } => (mouse_code(button), true, delay_ms),
            MacroEvent::MouseUp { button, delay_ms } => (mouse_code(button), false, delay_ms),
            MacroEvent::Delay { ms } | MacroEvent::Other { delay_ms: ms, .. } => {
                if let Some(last) = out.last_mut() {
                    last.delay_ms = last.delay_ms.saturating_add(ms);
                }
                continue;
            }
        };
        out.push(MacroStep {
            code,
            down,
            delay_ms: delay.max(1),
        });
    }
    out
}

/// The library's mouse buttons (1 left, 2 right, 4 middle, 8 back,
/// 16 forward) as the mouse's codes.
fn mouse_code(button: u8) -> u8 {
    match button {
        2 => 0xF1,
        4 => 0xF2,
        8 => 0xF3,
        16 => 0xF4,
        _ => 0xF0,
    }
}

/// Size of `steps` in the original editor's units.
pub fn macro_units(steps: &[MacroStep]) -> usize {
    steps
        .iter()
        .map(|s| 1 + if s.delay_ms <= 127 { 1 } else { 3 })
        .sum()
}

/// The 256-byte buffer: repeat count (u16 LE), then each step as
/// `code, down<<7 | delay` (delay ≤ 127 ms) or `code, down<<7, delay u16 LE`.
pub fn macro_buffer(repeat: u16, steps: &[MacroStep]) -> Result<[u8; MACRO_LEN], MacroError> {
    if steps.is_empty() {
        return Err(MacroError::Empty);
    }
    if macro_units(steps) > MACRO_UNITS {
        return Err(MacroError::TooLong);
    }
    let mut b = [0u8; MACRO_LEN];
    b[..2].copy_from_slice(&repeat.max(1).to_le_bytes());
    let mut at = 2;
    for s in steps {
        let down = if s.down { 0x80 } else { 0 };
        b[at] = s.code;
        if s.delay_ms <= 127 {
            b[at + 1] = down | s.delay_ms as u8;
            at += 2;
        } else {
            b[at + 1] = down;
            b[at + 2..at + 4].copy_from_slice(&s.delay_ms.to_le_bytes());
            at += 4;
        }
    }
    Ok(b)
}

/// The `0x16` reports of a macro buffer: `16 slot n 38 last 00 00 cks` and
/// 56 data bytes each, as many as there are chunks with data.
pub fn macro_reports(slot: u8, buffer: &[u8; MACRO_LEN]) -> Vec<Report> {
    let chunks: Vec<&[u8]> = buffer.chunks(MACRO_CHUNK).collect();
    let used = chunks.iter().filter(|c| c.iter().any(|b| *b != 0)).count();
    (0..used)
        .map(|n| {
            let last = u8::from(n + 1 == used);
            frame(
                &[cmd::SET_MACRO, slot, n as u8, MACRO_CHUNK as u8, last],
                chunks[n],
            )
        })
        .collect()
}

// ----------------------------------------------------------- notifications

/// What the mouse reports on its event collection (input reports, the
/// report id already removed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// `0F 01` / `0F 00`: the mouse is busy with a write / done.
    Busy(bool),
    /// `0C`: the DPI level was switched on the mouse; re-read `0xD4`.
    Dpi,
    /// `02`: the polling rate was switched; re-read `0xD3`.
    Rate,
    /// `01`: the onboard profile was switched; re-read `0xD3`, `0xD0`, `0xD4`.
    Profile,
    /// `0D`: a factory reset finished.
    Reset,
}

pub fn notice(payload: &[u8]) -> Option<Notice> {
    match payload {
        [0x0F, busy, ..] => Some(Notice::Busy(*busy != 0)),
        [0x0C, ..] => Some(Notice::Dpi),
        [0x02, ..] => Some(Notice::Rate),
        [0x01, ..] => Some(Notice::Profile),
        [0x0D, ..] => Some(Notice::Reset),
        _ => None,
    }
}

// ---------------------------------------------------------------- receiver

/// The 2.4 GHz receiver, read in the original's code (class `jM`,
/// 2026-12-21). The mouse's commands are the cable's, unchanged; the
/// receiver adds three raw reports of its own (no checksum):
///
/// - `F7`: status (who is paired, online, battery, ready to send or read);
/// - `F6 05`: the next command is for the mouse (`F6 0A` for a keyboard);
/// - `FC`: the next GET_FEATURE reads the mouse's reply.
///
/// Before each command the original asks the status up to 5 times, 100 ms
/// apart, until the receiver can send; before each reply, until it can
/// read. The receiver's status is asked every 2 s while idle.
pub mod receiver {
    use super::{PAYLOAD_LEN, Report, ReportRate};
    use std::time::Duration;

    pub const STATUS: u8 = 0xF7;
    pub const SELECT: u8 = 0xF6;
    pub const SELECT_MOUSE: u8 = 0x05;
    pub const NOTICE_READ: u8 = 0xFC;

    /// Tries of the status before giving up on a command or a reply.
    pub const TRIES: usize = 5;
    /// Wait before each status try.
    pub const TRY_PAUSE: Duration = Duration::from_millis(100);
    /// The receiver's own pause around its reports.
    pub const PAUSE: Duration = Duration::from_millis(10);
    /// Status poll while idle.
    pub const POLL: Duration = Duration::from_secs(2);
    /// After the mouse switched profile, before reading it again.
    pub const PROFILE_WAIT: Duration = Duration::from_millis(1500);
    /// After reading one profile's buttons.
    pub const KEYS_WAIT: Duration = Duration::from_millis(300);

    fn raw(bytes: &[u8]) -> Report {
        let mut r = [0u8; PAYLOAD_LEN];
        r[..bytes.len()].copy_from_slice(bytes);
        r
    }

    pub fn status_request() -> Report {
        raw(&[STATUS])
    }

    pub fn select_mouse() -> Report {
        raw(&[SELECT, SELECT_MOUSE])
    }

    pub fn notice_read() -> Report {
        raw(&[NOTICE_READ])
    }

    /// The mouse as the receiver sees it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct Status {
        /// A mouse is paired with the receiver.
        pub paired: bool,
        pub online: bool,
        pub battery: u8,
        pub can_send: bool,
        pub can_read: bool,
        /// The mouse's radio is in its bootloader: never touch it then.
        pub rf_boot: bool,
    }

    /// The reply to `F7`. Byte 6 says who is paired (1 keyboard, 2 mouse,
    /// 3 both); the mouse's fields count only when it is.
    pub fn status(reply: &Report) -> Status {
        if !matches!(reply[6], 2 | 3) {
            return Status::default();
        }
        Status {
            paired: true,
            can_read: reply[0] == 1,
            battery: reply[2],
            online: reply[4] == 0,
            can_send: reply[5] == 1,
            rf_boot: reply[8] == 1,
        }
    }

    /// The receivers with VID `3151` the original drives (its list `M0`),
    /// with the fastest polling rate it offers through each (none listed:
    /// up to 1000 Hz, as the cable).
    pub const PRODUCTS: &[(u16, u32)] = &[
        (0x4011, 1000),
        (0x4014, 1000),
        (0x4017, 1000),
        (0x4021, 1000),
        (0x4027, 1000),
        (0x402D, 8000),
        (0x4038, 1000),
        (0x5006, 1000),
        (0x5007, 8000),
        (0x5008, 1000),
        (0x5020, 1000),
        (0x5026, 1000),
        (0x502B, 8000),
        (0x5031, 1000),
        (0x5037, 8000),
        (0x5038, 8000),
        (0x503D, 8000),
        (0x503F, 8000),
        (0x5040, 8000),
        (0x5042, 1000),
        (0x5045, 1000),
        (0x504B, 1000),
        (0x504E, 8000),
        (0x5050, 1000),
        (0x5055, 8000),
        (0x5052, 1000),
        (0x505A, 8000),
    ];

    /// Fastest rate through the receiver with this product id.
    pub fn max_rate(product_id: u16) -> Option<u32> {
        PRODUCTS
            .iter()
            .find(|(p, _)| *p == product_id)
            .map(|(_, hz)| *hz)
    }

    /// The rates offered up to `max_hz`, as the original's list.
    pub fn rates(max_hz: u32) -> Vec<ReportRate> {
        ReportRate::ALL
            .into_iter()
            .filter(|r| r.hz() <= max_hz)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_reports_match_the_original() {
        assert_eq!(&receiver::status_request()[..2], &[0xF7, 0]);
        assert_eq!(&receiver::select_mouse()[..3], &[0xF6, 0x05, 0]);
        assert_eq!(&receiver::notice_read()[..2], &[0xFC, 0]);
        assert!(receiver::status_request()[1..].iter().all(|b| *b == 0));
    }

    #[test]
    fn receiver_status() {
        let mut r = [0u8; PAYLOAD_LEN];
        // Keyboard only: the mouse fields do not count.
        r[..9].copy_from_slice(&[1, 80, 70, 0, 0, 1, 1, 0, 0]);
        assert_eq!(receiver::status(&r), receiver::Status::default());
        // Mouse paired, online, 70 %, ready both ways.
        r[6] = 2;
        let s = receiver::status(&r);
        assert!(s.paired && s.online && s.can_send && s.can_read && !s.rf_boot);
        assert_eq!(s.battery, 70);
        // Offline flag set.
        r[4] = 1;
        assert!(!receiver::status(&r).online);
    }

    #[test]
    fn receiver_rates() {
        assert_eq!(receiver::max_rate(0x5007), Some(8000));
        assert_eq!(receiver::max_rate(0x4026), None);
        assert_eq!(receiver::rates(1000), ReportRate::CABLE.to_vec());
        assert_eq!(receiver::rates(8000).len(), 7);
    }

    #[test]
    fn notices() {
        assert_eq!(notice(&[0x0F, 1, 0]), Some(Notice::Busy(true)));
        assert_eq!(notice(&[0x0F, 0, 0]), Some(Notice::Busy(false)));
        assert_eq!(notice(&[0x0C, 2, 0]), Some(Notice::Dpi));
        assert_eq!(notice(&[0x05, 0, 0]), None);
    }

    /// Hex string as a 64-byte payload.
    fn report(hex: &str) -> Report {
        let mut r = [0u8; PAYLOAD_LEN];
        for (i, b) in hex.split_whitespace().enumerate() {
            r[i] = u8::from_str_radix(b, 16).unwrap();
        }
        r
    }

    // Captured 2026-12-19 from AJAZZ Driver (R) 3.2.20 on the user's mouse.
    const OPTIONS_READ: &str = "d3 00 00 00 00 00 00 2c 00 01 02 00 00 00 0c 01 01 00 00 00 00 00 00 00 03 03 04 07 00 00 00 00 00 00 00 00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 64 64";
    const DPI_READ: &str = "d4 00 00 08 00 00 00 2b 90 01 20 03 b0 04 40 06 60 09 80 0c 00 00 00 00 90 01 20 03 b0 04 40 06 60 09 80 0c 00 00 00 00 ff 00 00 00 ff 00 00 00 ff 00 ff ff ff ff 00 ff 00 ff ff 00 ff ff ff ff";
    const KEYS_READ: &str = "01 00 f0 00 01 00 f1 00 01 00 f2 00 01 00 f4 00 01 00 f3 00 14 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 01 00 f9 01 01 00 f9 ff 01 00 f5 01 01 00 f5 ff";

    #[test]
    fn queries_match_the_original() {
        assert_eq!(
            query(cmd::GET_OPTIONS, None),
            report("d3 00 00 00 00 00 00 2c")
        );
        assert_eq!(
            query(cmd::GET_DPI, Some(1)),
            report("d4 01 00 00 00 00 00 2a")
        );
        assert_eq!(
            query(cmd::GET_KEYS, Some(1)),
            report("d0 01 00 00 00 00 00 2e")
        );
        assert_eq!(
            query(cmd::GET_DEVICE_ID, None),
            report("8f 00 00 00 00 00 00 70")
        );
        assert_eq!(factory_reset(), report("02 00 00 00 00 00 00 fd"));
    }

    #[test]
    fn device_reply_is_decoded() {
        let id = report("8f 3b 07 00 00 06 00 70");
        assert_eq!(device_id(&id), Some(1851));
        assert_eq!(variant(1851).unwrap().dpi_slots, 8);
        assert_eq!(firmware(&report("80 01 03 00 00 00 00 7f")), Some(0x0301));
    }

    /// Replies read on 2026-12-23 from an AJ179 PRO (PAW3395) through its 8K
    /// receiver (`3151:402D`), using the sequence in [`receiver`].
    #[test]
    fn receiver_replies_are_decoded() {
        // Before a command: ready to send, nothing to read yet.
        let s = receiver::status(&report("00 00 5d 01 00 01 02"));
        assert!(s.paired && s.online && s.can_send && !s.can_read && !s.rf_boot);
        assert_eq!(s.battery, 93);
        // Command on its way to the mouse.
        let s = receiver::status(&report("00 00 5d 01 00 00 02"));
        assert!(s.paired && s.online && !s.can_send && !s.can_read);
        // The mouse's reply is ready.
        assert!(receiver::status(&report("01 00 5d 01 00 01 02")).can_read);

        let id = device_id(&report("8f 3b 07 00 00 05 00 70"));
        assert_eq!(id.and_then(variant), Some(&PAW3395));
        assert_eq!(firmware(&report("80 03 03 00 00 00 00 7f")), Some(0x0303));
        assert_eq!(receiver::max_rate(0x402D), Some(8000));
    }

    #[test]
    fn options_are_decoded() {
        let o = Options::from_reply(report(OPTIONS_READ));
        assert_eq!(o.profile(), 0);
        assert_eq!(o.report_rate(), Some(ReportRate::Hz1000));
        assert_eq!(o.debounce(), 2);
        assert!(!o.ripple());
        assert_eq!(o.scroll_emulation(), 1);
        assert_eq!(o.sleep_bluetooth(), 20);
        assert_eq!(o.sleep_wireless(), 0);
        assert_eq!(o.lift_off(), 0);
        assert!(!o.angle_snap());
    }

    /// Each change written as the original wrote it.
    #[test]
    fn option_writes_match_the_capture() {
        let read = Options::from_reply(report(OPTIONS_READ));
        let base = "53 00 00 00 00 00 00 ac 00 01 02 00 00 00 0c 01 01 ff 08 00 00 00 00 00 03 03 04 07 00 00 00 00 00 00 00 00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 64 64";
        assert_eq!(read.write_report(), report(base));
        type Case = (fn(&mut Options), &'static str);
        let cases: [Case; 7] = [
            (
                |o| o.set_report_rate(ReportRate::Hz500),
                "53 00 00 00 00 00 00 ac 00 02 02 00 00 00 0c 01 01 ff 08 00 00 00 00 00 03 03 04 07 00 00 00 00 00 00 00 00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 64 64",
            ),
            (
                |o| o.set_lift_off(1),
                "53 00 00 00 00 00 00 ac 00 01 02 00 00 00 0c 01 01 ff 08 00 00 00 00 00 03 03 04 07 00 00 00 00 00 00 00 00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 64 64 01",
            ),
            (
                |o| o.set_angle_snap(true),
                "53 00 00 00 00 00 00 ac 00 01 02 00 00 00 0c 01 01 ff 08 00 00 00 00 00 03 03 04 07 00 00 00 00 00 00 00 00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 64 64 00 01",
            ),
            (
                |o| o.set_ripple(true),
                "53 00 00 00 00 00 00 ac 00 01 02 00 04 00 0c 01 01 ff 08 00 00 00 00 00 03 03 04 07 00 00 00 00 00 00 00 00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 64 64",
            ),
            (
                |o| o.set_sleep_wireless(300),
                "53 00 00 00 00 00 00 ac 00 01 02 00 00 00 0c 01 01 ff 08 00 00 00 00 00 03 03 04 07 00 00 00 00 00 00 00 00 00 00 00 00 14 00 00 00 2c 01 00 00 00 00 64 64",
            ),
            (
                |o| o.set_debounce(3),
                "53 00 00 00 00 00 00 ac 00 01 03 00 00 00 0c 01 01 ff 08 00 00 00 00 00 03 03 04 07 00 00 00 00 00 00 00 00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 64 64",
            ),
            (
                |o| o.set_scroll_emulation(65),
                "53 00 00 00 00 00 00 ac 00 01 02 00 00 00 0c 41 01 ff 08 00 00 00 00 00 03 03 04 07 00 00 00 00 00 00 00 00 00 00 00 00 14 00 00 00 00 00 00 00 00 00 64 64",
            ),
        ];
        for (change, expected) in cases {
            let mut o = read;
            change(&mut o);
            assert_eq!(o.write_report(), report(expected));
        }
        let mut o = read;
        o.set_sleep_bluetooth(0);
        assert_eq!(o.write_report()[40], 0);
        let mut o = read;
        o.set_profile(1);
        assert_eq!(o.write_report()[8], 1);
        assert_eq!(o.write_report()[7], 0xAC);
    }

    #[test]
    fn dpi_table_round_trips_as_captured() {
        let t = DpiTable::from_reply(&report(DPI_READ));
        assert_eq!(t.current, 0);
        assert_eq!(t.levels.len(), 8);
        assert_eq!(t.levels[5].x, 3200);
        assert!(!t.levels[6].enabled());
        assert_eq!(t.levels[3].color, [0, 0xFF, 0xFF]);
        let mut t2 = t.clone();
        t2.current = 1;
        assert_eq!(
            t2.write_report(0),
            report(
                "54 00 01 08 00 00 00 a2 90 01 20 03 b0 04 40 06 60 09 80 0c 00 00 00 00 90 01 20 03 b0 04 40 06 60 09 80 0c 00 00 00 00 ff 00 00 00 ff 00 00 00 ff 00 ff ff ff ff 00 ff 00 ff ff 00 ff ff ff ff"
            )
        );
        // A level switched on: 50 DPI, and made current.
        let mut t3 = t;
        t3.current = 6;
        t3.levels[6].x = 50;
        t3.levels[6].y = 50;
        assert_eq!(
            t3.write_report(0),
            report(
                "54 00 06 08 00 00 00 9d 90 01 20 03 b0 04 40 06 60 09 80 0c 32 00 00 00 90 01 20 03 b0 04 40 06 60 09 80 0c 32 00 00 00 ff 00 00 00 ff 00 00 00 ff 00 ff ff ff ff 00 ff 00 ff ff 00 ff ff ff ff"
            )
        );
    }

    // Read 2026-12-23 from an AJ179 PRO (PAW3395) with firmware 0x0303.
    const OPTIONS_READ_0303: &str = "d3 00 00 00 00 00 00 2c 00 01 02 00 00 00 0c 01 01 00 00 00 00 00 00 00 03 03 04 00 ff ff ff 00 01 00 00 00 ff ff ff 00 14 00 05 00 14 00 05 00 00 00 64 64";
    const DPI_READ_0303: &str = "d4 00 02 06 00 00 00 2b 90 01 20 03 b0 04 40 06 60 09 80 0c 00 00 00 00 90 01 20 03 b0 04 40 06 60 09 80 0c 00 00 00 00 ff 00 00 00 ff 00 00 00 ff 00 ff ff ff ff 00 ff 00 ff ff 00 ff ff ff ff";

    #[test]
    fn option_writes_keep_the_bytes_of_unknown_meaning() {
        let read = report(OPTIONS_READ_0303);
        let mut o = Options::from_reply(read);
        o.set_report_rate(ReportRate::Hz8000);
        let w = o.write_report();
        assert_eq!(w[9], 0x81);
        assert_eq!(w[32..40], read[32..40]);
    }

    #[test]
    fn dpi_table_keeps_the_count_the_mouse_reports() {
        let mut t = DpiTable::from_reply(&report(DPI_READ_0303));
        t.fit(PAW3395.dpi_slots);
        assert_eq!((t.levels.len(), t.current), (6, 2));
        assert_eq!(t.write_report(0)[3], 6);

        let mut t = DpiTable::from_reply(&report(DPI_READ));
        t.fit(PAW3395.dpi_slots);
        assert_eq!(t.levels.len(), 8);
        t.current = 7;
        t.fit(PAW3950.dpi_slots);
        assert_eq!((t.levels.len(), t.current), (6, 0));

        let mut empty = DpiTable {
            current: 0,
            levels: Vec::new(),
        };
        empty.fit(6);
        assert_eq!(empty.levels.len(), 6);
        assert!(empty.levels.iter().all(|l| !l.enabled()));
    }

    #[test]
    fn keys_decode_and_encode_as_captured() {
        let m = key_matrix(&report(KEYS_READ));
        for b in Button::ALL {
            assert_eq!(action_of(&m, b), b.default_action());
        }
        assert_eq!(Action::decode(m[5]), Action::Function(Function::DpiCycle));
        let back = |a| key_report(0, Button::Back, a);
        assert_eq!(
            back(Action::Function(Function::DpiUp)),
            report("50 00 04 00 00 00 00 ab 14 00 01 00")
        );
        assert_eq!(
            back(Action::Combo([0x04, 0, 0])),
            report("50 00 04 00 00 00 00 ab 00 04 00 00")
        );
        assert_eq!(
            back(Action::Function(Function::VolumeUp)),
            report("50 00 04 00 00 00 00 ab 03 00 e9 00")
        );
        assert_eq!(back(Action::Disabled), report("50 00 04 00 00 00 00 ab"));
        assert_eq!(
            back(Button::Back.default_action()),
            report("50 00 04 00 00 00 00 ab 01 00 f3 00")
        );
        let repeat = Action::Macro {
            mode: MacroMode::Repeat,
            slot: 0,
        };
        assert_eq!(back(repeat), report("50 00 04 00 00 00 00 ab 09 00 00 00"));
        let toggle = Action::Macro {
            mode: MacroMode::Toggle,
            slot: 0,
        };
        assert_eq!(back(toggle), report("50 00 04 00 00 00 00 ab 09 01 00 00"));
        for a in [
            repeat,
            toggle,
            Action::Combo([0xE0, 0x06, 0]),
            Action::RapidFire {
                key: 0xF0,
                interval: 50,
                count: 50,
            },
        ] {
            assert_eq!(Action::decode(a.encode()), a);
        }
    }

    #[test]
    fn macro_matches_the_capture() {
        // A down, 137 ms, A up, 313 ms, B down, 125 ms, B up, 50 ms.
        let events = [
            MacroEvent::KeyDown {
                usage: 4,
                delay_ms: 137,
            },
            MacroEvent::KeyUp {
                usage: 4,
                delay_ms: 313,
            },
            MacroEvent::KeyDown {
                usage: 5,
                delay_ms: 125,
            },
            MacroEvent::KeyUp {
                usage: 5,
                delay_ms: 50,
            },
        ];
        let buffer = macro_buffer(1, &steps(&events)).unwrap();
        let reports = macro_reports(0, &buffer);
        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0],
            report("16 00 00 38 01 00 00 b0 01 00 04 80 89 00 04 00 39 01 05 fd 05 32")
        );
    }

    #[test]
    fn pauses_join_the_step_before() {
        let events = [
            MacroEvent::Delay { ms: 40 },
            MacroEvent::KeyDown {
                usage: 4,
                delay_ms: 10,
            },
            MacroEvent::Delay { ms: 100 },
            MacroEvent::MouseUp {
                button: 1,
                delay_ms: 10,
            },
        ];
        let s = steps(&events);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].delay_ms, 110);
        assert_eq!(s[1].code, 0xF0);
    }

    #[test]
    fn long_macros_are_split_and_limited() {
        let step = MacroStep {
            code: 4,
            down: true,
            delay_ms: 300,
        };
        // 4 units each: 62 steps = 248 units, 248 bytes + 2 = 5 chunks.
        let buffer = macro_buffer(3, &[step; 62]).unwrap();
        let reports = macro_reports(7, &buffer);
        assert_eq!(reports.len(), 5);
        assert_eq!(&reports[4][..5], &[0x16, 7, 4, 0x38, 1]);
        assert_eq!(reports[0][4], 0);
        assert_eq!(macro_buffer(1, &[step; 63]), Err(MacroError::TooLong));
        assert_eq!(macro_buffer(1, &[]), Err(MacroError::Empty));
    }
}
