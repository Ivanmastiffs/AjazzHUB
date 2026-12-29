//! Device detection for Cygnus.
//!
//! - [`group`] turns the flat list of HID collections into physical devices;
//! - [`registry::recognize`] decides what a physical device is and what Cygnus may do with it;
//! - [`catalog`] names devices of other makers, not supported yet;
//! - [`telemetry`] adds firmware version, Bluetooth data kept by Windows and interface health;
//! - [`Detector`] keeps an up-to-date [`Snapshot`] using hot-plug notifications;
//! - [`write`] is the only module that sends data to a keyboard, after its checks;
//! - [`mouse`] the only one that talks to the AJ179 PRO mouse;
//! - [`ak33`] the only one that talks to the AK33 RGB keyboard;
//! - [`g435`] the only one that talks to the receiver of the G435 headset;
//! - [`hidpp`] the only one that talks to Logitech's mice and their receiver;
//! - [`streamdeck`] the only one that talks to the Stream Deck Mini.
//!
//! Everything else than [`hidpp`], [`write`], [`mouse`], [`ak33`], [`g435`] and
//! [`streamdeck`] is read-only: no report is sent to or read from a device.

pub mod ak33;
pub mod catalog;
mod detector;
pub mod g435;
pub mod hidpp;
pub mod link;
mod model;
pub mod mouse;
pub mod registry;
pub mod streamdeck;
pub mod telemetry;
pub mod write;

pub use detector::{Detector, Snapshot, scan};
pub use hid::{
    BleDeviceInfo, Bus, DriverInfo, HidInterface, LocalTime, ProcessInfo, bluetooth_battery,
    local_time, usb_driver,
};
pub use model::{PhysicalDevice, group};
pub use registry::{
    Connection, DetectedDevice, Model, ProtocolFamily, Recognition, Support, Unsupported, ask_for,
};
pub use telemetry::{FirmwareComponent, FirmwareVersion, HealthCheck, Telemetry};
