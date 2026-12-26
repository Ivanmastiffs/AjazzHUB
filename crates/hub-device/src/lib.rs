//! Device detection for AJAZZ HUB.
//!
//! - [`group`] turns the flat list of HID collections into physical devices;
//! - [`registry::recognize`] decides what a physical device is and what AJAZZ HUB may do with it;
//! - [`telemetry`] adds firmware version, Bluetooth data kept by Windows and interface health;
//! - [`Detector`] keeps an up-to-date [`Snapshot`] using hot-plug notifications;
//! - [`write`] is the only module that sends data to a keyboard, after its checks;
//! - [`mouse`] the only one that talks to the AJ179 PRO mouse;
//! - [`ak33`] the only one that talks to the AK33 RGB keyboard.
//!
//! Everything except [`write`], [`mouse`] and [`ak33`] is read-only: no
//! report is sent to or read from a device.

pub mod ak33;
mod detector;
pub mod link;
mod model;
pub mod mouse;
pub mod registry;
pub mod telemetry;
pub mod write;

pub use detector::{Detector, Snapshot, scan};
pub use hub_hid::{
    BleDeviceInfo, Bus, DriverInfo, HidInterface, LocalTime, ProcessInfo, local_time, usb_driver,
};
pub use model::{PhysicalDevice, group};
pub use registry::{Connection, DetectedDevice, Model, ProtocolFamily, Recognition, Support};
pub use telemetry::{FirmwareComponent, FirmwareVersion, HealthCheck, Telemetry};
