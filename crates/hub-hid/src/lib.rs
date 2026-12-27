//! HID access on Windows: read-only discovery, plus one explicit write channel.
//!
//! # Safety contract
//!
//! Enumeration, hot-plug and telemetry never change a device. Each interface
//! is opened with **desired access 0** ([`OPEN_ACCESS`]): Windows then allows
//! only metadata queries (attributes, capabilities, descriptor strings) and
//! refuses report reads and writes on that handle. The same method is used by
//! `docs/tools/hidcaps.ps1`.
//!
//! The only ways to send data are [`FeatureChannel`] (feature reports) and
//! [`ReportChannel`] (output/input reports), which the caller opens
//! explicitly on one interface. Deciding *whether* a write is allowed (device,
//! command, user consent) is not this crate's job: see `hub-device::write`.
//!
//! Besides HID enumeration the crate reads, also read-only, the PnP properties
//! Windows keeps for each device (driver, Bluetooth battery, connection state)
//! and the list of running processes.

#[cfg(windows)]
mod feature;
#[cfg(windows)]
mod pnp;
#[cfg(windows)]
mod process;
#[cfg(windows)]
mod report;
#[cfg(windows)]
mod win;

use std::fmt;
use std::time::Duration;
use std::time::SystemTime;

/// Desired-access mask used to open HID interfaces: no read, no write.
pub const OPEN_ACCESS: u32 = 0;

/// Transport the HID interface is reached through, deduced from its instance ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bus {
    Usb,
    /// HID over GATT (Bluetooth Low Energy).
    BluetoothLe,
    /// Bluetooth Classic HID profile.
    BluetoothClassic,
    Other,
}

impl fmt::Display for Bus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Bus::Usb => "USB",
            Bus::BluetoothLe => "Bluetooth LE",
            Bus::BluetoothClassic => "Bluetooth",
            Bus::Other => "altro",
        })
    }
}

/// One top-level HID collection as Windows exposes it (one device interface).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidInterface {
    /// Device interface path (`\\?\HID#...`).
    pub path: String,
    /// PnP instance ID of the HID collection (`HID\VID_...`).
    pub instance_id: String,
    /// Container ID shared by all interfaces of one physical device, as
    /// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`.
    pub container_id: Option<String>,
    pub vendor_id: u16,
    pub product_id: u16,
    /// `bcdDevice` (USB) or product version (Bluetooth).
    pub release: u16,
    pub usage_page: u16,
    pub usage: u16,
    /// Report lengths in bytes, including the report ID byte (0 = none).
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub bus: Bus,
    /// USB interface number (`MI_xx`), when the device is composite.
    pub interface_number: Option<u8>,
    /// Top-level collection index (`COLxx`), when the interface has several.
    pub collection: Option<u8>,
    /// Driver of the device node that exposes this collection
    /// (e.g. `HidUsb` for USB, `mshidumdf` for Bluetooth LE).
    pub function_driver: Option<DriverInfo>,
}

/// Driver bound to a device node, as recorded by Windows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DriverInfo {
    pub instance_id: String,
    pub service: Option<String>,
    /// INF file, e.g. `input.inf`; `oemNN.inf` means a third-party driver.
    pub inf: Option<String>,
    pub provider: Option<String>,
    /// Device Manager problem code; 0 = working.
    pub problem_code: Option<u32>,
}

impl DriverInfo {
    /// True when the driver ships with Windows (Microsoft provider, inbox INF).
    pub fn is_inbox(&self) -> bool {
        let microsoft = self
            .provider
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case("Microsoft"));
        let oem = self
            .inf
            .as_deref()
            .is_some_and(|i| i.to_ascii_lowercase().starts_with("oem"));
        microsoft && !oem
    }
}

/// Bluetooth LE device data that Windows keeps on the `BTHLE\DEV_<address>` node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BleDeviceInfo {
    pub instance_id: String,
    /// Name advertised by the device (e.g. `AK820 5.1-1`).
    pub name: Option<String>,
    pub address: Option<String>,
    /// Battery level reported by Windows (GATT Battery Service, read by Windows itself).
    pub battery_percent: Option<u8>,
    pub battery_updated: Option<SystemTime>,
    pub connected: Option<bool>,
}

/// A Bluetooth LE HID device paired with this PC (it may be switched off).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedBleDevice {
    pub vendor_id: u16,
    pub product_id: u16,
    pub release: u16,
    pub info: BleDeviceInfo,
}

/// Driver of the connected USB device with these ids, if there is one. The
/// device itself is not reached.
pub fn usb_driver(vendor: u16, product: u16) -> Option<DriverInfo> {
    #[cfg(windows)]
    {
        pnp::usb_driver(vendor, product)
    }
    #[cfg(not(windows))]
    {
        let _ = (vendor, product);
        None
    }
}

/// Paired Bluetooth LE HID devices, read from the device nodes Windows keeps
/// even while the device is off. No radio traffic is involved.
pub fn paired_ble_hid_devices() -> Vec<PairedBleDevice> {
    #[cfg(windows)]
    {
        pnp::paired_ble_hid()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Battery level Windows keeps for the Bluetooth device whose name contains
/// `name`, if it has one. No radio traffic is involved.
pub fn bluetooth_battery(name: &str) -> Option<u8> {
    #[cfg(windows)]
    {
        pnp::bluetooth_battery(name)
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        None
    }
}

/// Parses `BTHLEDEVICE\{00001812-...}_DEV_VID&010C45_PID&FEFE_REV&0138_<address>\...`
/// (HID-over-GATT service node) into `(vid, pid, rev)`.
pub fn parse_ble_service_id(instance_id: &str) -> Option<(u16, u16, u16)> {
    let id = instance_id.to_ascii_uppercase();
    let hw = id.split('\\').nth(1)?;
    if !hw.starts_with("{00001812-0000-1000-8000-00805F9B34FB}") {
        return None;
    }
    let field = |marker: &str, skip: usize| -> Option<u16> {
        let start = hw.find(marker)? + marker.len() + skip;
        u16::from_str_radix(hw.get(start..start + 4)?, 16).ok()
    };
    // `VID&` is followed by a 2-digit VID source, then the 4-digit VID.
    Some((field("_VID&", 2)?, field("_PID&", 0)?, field("_REV&", 0)?))
}

/// A running process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    /// Full image path, when the process can be queried.
    pub path: Option<String>,
}

/// Bluetooth LE data for the device that owns the given HID collection
/// (`HidInterface::instance_id`). `None` if it is not a Bluetooth LE device.
pub fn ble_device_info(collection_instance_id: &str) -> Option<BleDeviceInfo> {
    #[cfg(windows)]
    {
        pnp::ble_device_info(collection_instance_id)
    }
    #[cfg(not(windows))]
    {
        let _ = collection_instance_id;
        None
    }
}

/// Running processes whose executable name matches one of `names` (case-insensitive).
pub fn find_processes(names: &[&str]) -> Vec<ProcessInfo> {
    #[cfg(windows)]
    {
        process::find(names)
    }
    #[cfg(not(windows))]
    {
        let _ = names;
        Vec::new()
    }
}

/// An interface that is present but could not be inspected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

/// Result of one enumeration pass.
#[derive(Debug, Clone, Default)]
pub struct Enumeration {
    pub interfaces: Vec<HidInterface>,
    pub skipped: Vec<Skipped>,
}

/// Errors that stop an enumeration pass as a whole.
#[derive(Debug, thiserror::Error)]
pub enum HidError {
    #[error("{call} failed with CONFIGRET {code}")]
    ConfigManager { call: &'static str, code: u32 },
    #[error("HID enumeration is only available on Windows")]
    Unsupported,
}

/// Lists every HID interface currently present, read-only.
pub fn enumerate() -> Result<Enumeration, HidError> {
    #[cfg(windows)]
    {
        win::enumerate()
    }
    #[cfg(not(windows))]
    {
        Err(HidError::Unsupported)
    }
}

/// Errors of the feature-report channel.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FeatureError {
    #[error("{0}")]
    Os(String),
    #[error("payload of {got} B does not fit a {report_len} B feature report")]
    Length { got: usize, report_len: usize },
    #[error("HID feature reports are only available on Windows")]
    Unsupported,
}

/// Read/write handle on one HID collection, for feature reports only.
///
/// Opening it is the caller's explicit decision to talk to the device.
/// Reports use report ID `0x00`, which this type adds and strips.
pub struct FeatureChannel {
    #[cfg(windows)]
    handle: feature::Handle,
    /// Feature report length including the report ID byte.
    report_len: usize,
}

impl FeatureChannel {
    /// Opens `iface` for reading and writing. No report is exchanged here.
    pub fn open(iface: &HidInterface) -> Result<Self, FeatureError> {
        let report_len = usize::from(iface.feature_len);
        if report_len < 2 {
            return Err(FeatureError::Length { got: 0, report_len });
        }
        #[cfg(windows)]
        {
            Ok(Self {
                handle: feature::Handle::open(&iface.path).map_err(FeatureError::Os)?,
                report_len,
            })
        }
        #[cfg(not(windows))]
        {
            Err(FeatureError::Unsupported)
        }
    }

    /// Payload length (report length without the report ID).
    pub fn payload_len(&self) -> usize {
        self.report_len - 1
    }

    /// Sends one feature report; `payload` is zero-padded to the report length.
    pub fn set_feature(&mut self, payload: &[u8]) -> Result<(), FeatureError> {
        if payload.len() > self.payload_len() {
            return Err(FeatureError::Length {
                got: payload.len(),
                report_len: self.report_len,
            });
        }
        let mut report = vec![0u8; self.report_len];
        report[1..=payload.len()].copy_from_slice(payload);
        #[cfg(windows)]
        {
            self.handle
                .set_feature(&mut report)
                .map_err(FeatureError::Os)
        }
        #[cfg(not(windows))]
        {
            Err(FeatureError::Unsupported)
        }
    }

    /// Sends one feature report given with its report ID first; the rest of
    /// it is zero.
    pub fn set_numbered(&mut self, bytes: &[u8]) -> Result<(), FeatureError> {
        if bytes.len() > self.report_len {
            return Err(FeatureError::Length {
                got: bytes.len(),
                report_len: self.report_len,
            });
        }
        let mut report = vec![0u8; self.report_len];
        report[..bytes.len()].copy_from_slice(bytes);
        #[cfg(windows)]
        {
            self.handle
                .set_feature(&mut report)
                .map_err(FeatureError::Os)
        }
        #[cfg(not(windows))]
        {
            Err(FeatureError::Unsupported)
        }
    }

    /// Reads the feature report `id` whole, its ID first.
    pub fn get_numbered(&mut self, id: u8) -> Result<Vec<u8>, FeatureError> {
        let mut report = vec![0u8; self.report_len];
        report[0] = id;
        #[cfg(windows)]
        {
            self.handle
                .get_feature(&mut report)
                .map_err(FeatureError::Os)?;
            Ok(report)
        }
        #[cfg(not(windows))]
        {
            Err(FeatureError::Unsupported)
        }
    }

    /// Reads one feature report; returns the payload without the report ID.
    pub fn get_feature(&mut self) -> Result<Vec<u8>, FeatureError> {
        let mut report = vec![0u8; self.report_len];
        #[cfg(windows)]
        {
            self.handle
                .get_feature(&mut report)
                .map_err(FeatureError::Os)?;
            report.remove(0);
            Ok(report)
        }
        #[cfg(not(windows))]
        {
            let _ = &mut report;
            Err(FeatureError::Unsupported)
        }
    }
}

/// Errors of the output/input report channel.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReportError {
    #[error("{0}")]
    Os(String),
    #[error("timeout")]
    Timeout,
    #[error("report of {got} B does not fit {report_len} B")]
    Length { got: usize, report_len: usize },
    #[error("HID reports are only available on Windows")]
    Unsupported,
}

/// Read/write handle on one HID collection for output and input reports,
/// with timeouts. Report ID `0x00` is added and stripped here.
pub struct ReportChannel {
    #[cfg(windows)]
    handle: report::Handle,
    output_len: usize,
    input_len: usize,
}

impl ReportChannel {
    /// Opens `iface` for reading and writing. No report is exchanged here.
    pub fn open(iface: &HidInterface) -> Result<Self, ReportError> {
        let output_len = usize::from(iface.output_len);
        let input_len = usize::from(iface.input_len);
        if output_len < 2 || input_len < 2 {
            return Err(ReportError::Length {
                got: 0,
                report_len: output_len.min(input_len),
            });
        }
        #[cfg(windows)]
        {
            Ok(Self {
                handle: report::Handle::open(&iface.path).map_err(ReportError::Os)?,
                output_len,
                input_len,
            })
        }
        #[cfg(not(windows))]
        {
            Err(ReportError::Unsupported)
        }
    }

    /// Opens a collection that only has input reports (an event channel),
    /// for [`ReportChannel::read_input`]. Writing on it is refused.
    pub fn open_input(iface: &HidInterface) -> Result<Self, ReportError> {
        let input_len = usize::from(iface.input_len);
        if input_len < 2 {
            return Err(ReportError::Length {
                got: 0,
                report_len: input_len,
            });
        }
        #[cfg(windows)]
        {
            Ok(Self {
                handle: report::Handle::open(&iface.path).map_err(ReportError::Os)?,
                output_len: 0,
                input_len,
            })
        }
        #[cfg(not(windows))]
        {
            Err(ReportError::Unsupported)
        }
    }

    /// Writes one output report; `payload` is zero-padded to the report length.
    pub fn write_output(&mut self, payload: &[u8], timeout: Duration) -> Result<(), ReportError> {
        if self.output_len == 0 || payload.len() >= self.output_len {
            return Err(ReportError::Length {
                got: payload.len(),
                report_len: self.output_len,
            });
        }
        let mut report = vec![0u8; self.output_len];
        report[1..=payload.len()].copy_from_slice(payload);
        #[cfg(windows)]
        {
            match self.handle.write(&report, timeout) {
                Ok(_) => Ok(()),
                Err(report::IoError::Timeout) => Err(ReportError::Timeout),
                Err(report::IoError::Os(e)) => Err(ReportError::Os(e)),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (report, timeout);
            Err(ReportError::Unsupported)
        }
    }

    /// Writes one output report given whole, its report ID first: for
    /// collections with numbered reports.
    pub fn write_numbered(&mut self, report: &[u8], timeout: Duration) -> Result<(), ReportError> {
        if report.len() != self.output_len {
            return Err(ReportError::Length {
                got: report.len(),
                report_len: self.output_len,
            });
        }
        #[cfg(windows)]
        {
            match self.handle.write(report, timeout) {
                Ok(_) => Ok(()),
                Err(report::IoError::Timeout) => Err(ReportError::Timeout),
                Err(report::IoError::Os(e)) => Err(ReportError::Os(e)),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = timeout;
            Err(ReportError::Unsupported)
        }
    }

    /// Reads one input report whole, its report ID first.
    pub fn read_numbered(&mut self, timeout: Duration) -> Result<Vec<u8>, ReportError> {
        let mut report = vec![0u8; self.input_len];
        #[cfg(windows)]
        {
            match self.handle.read(&mut report, timeout) {
                Ok(n) => {
                    report.truncate(n);
                    Ok(report)
                }
                Err(report::IoError::Timeout) => Err(ReportError::Timeout),
                Err(report::IoError::Os(e)) => Err(ReportError::Os(e)),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (&mut report, timeout);
            Err(ReportError::Unsupported)
        }
    }

    /// Reads one input report (payload without the report ID), waiting up to `timeout`.
    pub fn read_input(&mut self, timeout: Duration) -> Result<Vec<u8>, ReportError> {
        let mut report = vec![0u8; self.input_len];
        #[cfg(windows)]
        {
            match self.handle.read(&mut report, timeout) {
                Ok(n) => {
                    report.truncate(n.max(1));
                    report.remove(0);
                    Ok(report)
                }
                Err(report::IoError::Timeout) => Err(ReportError::Timeout),
                Err(report::IoError::Os(e)) => Err(ReportError::Os(e)),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (&mut report, timeout);
            Err(ReportError::Unsupported)
        }
    }
}

/// Local wall-clock time of this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Current local time (Windows `GetLocalTime`); `None` elsewhere.
pub fn local_time() -> Option<LocalTime> {
    #[cfg(windows)]
    {
        Some(feature::local_time())
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Kind of hot-plug notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotplugAction {
    Arrival,
    Removal,
}

/// A HID interface appeared or disappeared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotplugEvent {
    pub action: HotplugAction,
    pub path: String,
}

/// Active hot-plug subscription; dropping it unsubscribes.
pub struct HotplugWatcher {
    #[cfg(windows)]
    _inner: win::Notification,
}

/// Calls `on_event` (from a system thread-pool thread) whenever a HID
/// interface arrives or is removed. Keep the callback short: post a message and return.
pub fn watch<F>(on_event: F) -> Result<HotplugWatcher, HidError>
where
    F: Fn(HotplugEvent) + Send + Sync + 'static,
{
    #[cfg(windows)]
    {
        Ok(HotplugWatcher {
            _inner: win::Notification::register(Box::new(on_event))?,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = on_event;
        Err(HidError::Unsupported)
    }
}

/// Information encoded in a HID collection instance ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceIdInfo {
    pub bus: Bus,
    pub interface_number: Option<u8>,
    pub collection: Option<u8>,
}

/// Parses a HID instance ID such as `HID\VID_0C45&PID_8009&MI_01&COL05\7&...`
/// or `HID\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&020C45_PID&FEFE_...&COL01\...`.
pub fn parse_instance_id(instance_id: &str) -> InstanceIdInfo {
    let id = instance_id.to_ascii_uppercase();
    // Only the hardware-ID part (between the first and second backslash) is meaningful.
    let hw = id.split('\\').nth(1).unwrap_or("");
    let bus = if hw.starts_with("{00001812-0000-1000-8000-00805F9B34FB}") {
        Bus::BluetoothLe
    } else if hw.starts_with("{00001124-0000-1000-8000-00805F9B34FB}") {
        Bus::BluetoothClassic
    } else if hw.starts_with("VID_") {
        Bus::Usb
    } else {
        Bus::Other
    };
    InstanceIdInfo {
        bus,
        interface_number: hex_after(hw, "&MI_"),
        collection: hex_after(hw, "&COL"),
    }
}

fn hex_after(s: &str, marker: &str) -> Option<u8> {
    let start = s.find(marker)? + marker.len();
    let digits = s.get(start..start + 2)?;
    u8::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usb_composite_collection() {
        let info = parse_instance_id(r"HID\VID_0C45&PID_8009&MI_01&COL05\7&2A1B3C4D&0&0004");
        assert_eq!(
            info,
            InstanceIdInfo {
                bus: Bus::Usb,
                interface_number: Some(1),
                collection: Some(5)
            }
        );
    }

    #[test]
    fn parses_usb_single_collection() {
        let info = parse_instance_id(r"HID\VID_0C45&PID_FDFD&MI_03\8&11111111&0&0000");
        assert_eq!(info.bus, Bus::Usb);
        assert_eq!(info.interface_number, Some(3));
        assert_eq!(info.collection, None);
    }

    #[test]
    fn parses_ble_hid_over_gatt() {
        let info = parse_instance_id(
            r"HID\{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&020c45_PID&fefe_REV&0138_dc35632fd93b&Col07\9&1&0&0006",
        );
        assert_eq!(info.bus, Bus::BluetoothLe);
        assert_eq!(info.interface_number, None);
        assert_eq!(info.collection, Some(7));
    }

    #[test]
    fn unknown_layout_is_other() {
        let info = parse_instance_id(r"HID\ConvertedDevice&Col01\5&1&0&0000");
        assert_eq!(info.bus, Bus::Other);
        assert_eq!(info.collection, Some(1));
    }

    #[test]
    fn parses_ble_hid_service_node() {
        assert_eq!(
            parse_ble_service_id(
                r"BTHLEDEVICE\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&010C45_PID&FEFE_REV&0138_DC35632FD93B\8&10DD2F76&0&002C"
            ),
            Some((0x0C45, 0xFEFE, 0x0138))
        );
        assert_eq!(
            parse_ble_service_id(
                r"BTHLEDEVICE\{0000180F-0000-1000-8000-00805F9B34FB}_DEV_VID&010C45_PID&FEFE_REV&0138_DC35632FD93B\8&1"
            ),
            None,
            "battery service node is not the HID node"
        );
    }

    #[test]
    fn inbox_driver_detection() {
        let mut d = DriverInfo {
            provider: Some("Microsoft".into()),
            inf: Some("input.inf".into()),
            ..Default::default()
        };
        assert!(d.is_inbox());
        d.inf = Some("oem42.inf".into());
        assert!(!d.is_inbox());
        d.inf = Some("input.inf".into());
        d.provider = Some("Vendor".into());
        assert!(!d.is_inbox());
    }

    #[test]
    fn open_access_is_metadata_only() {
        assert_eq!(OPEN_ACCESS, 0);
    }
}
