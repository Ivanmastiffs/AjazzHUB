//! Read-only telemetry: firmware version, Bluetooth data kept by Windows,
//! interface health. No value here comes from talking to the device.

use crate::model::PhysicalDevice;
use crate::registry::{AK33_USAGE, AK33_USAGE_PAGE, Connection, Recognition, Support};
use hub_hid::{BleDeviceInfo, HidInterface};
use hub_i18n::tr;
use std::fmt;

/// Executable name of the original AJAZZ configuration app (DRIVER_REPORT §4).
pub const AJAZZ_APP_EXECUTABLES: &[&str] = &["DeviceDriver.exe"];

/// Executable of the original AJAZZ mouse app (AJAZZ Driver (R), Electron);
/// its HID service talks to the mouse while it runs.
pub const AJAZZ_MOUSE_APP_EXECUTABLES: &[&str] = &["AJAZZ Driver (R).exe"];

/// Executable of the original AK33 RGB app.
pub const AJAZZ_AK33_APP_EXECUTABLES: &[&str] = &["AJAZZ AK33 Driver.exe"];

/// Version number from the HID descriptor (`bcdDevice` / product version).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirmwareVersion {
    pub raw: u16,
    pub component: FirmwareComponent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareComponent {
    /// Keyboard MCU firmware (USB `bcdDevice`).
    Keyboard,
    /// Wireless module: the same value appears on the receiver and over Bluetooth
    /// (hypothesis from the audit, HARDWARE_REPORT §4.0).
    Radio,
}

impl FirmwareComponent {
    pub fn label(self) -> &'static str {
        match self {
            FirmwareComponent::Keyboard => tr("Firmware tastiera", "Keyboard firmware"),
            FirmwareComponent::Radio => tr("Firmware modulo radio", "Radio module firmware"),
        }
    }
}

impl fmt::Display for FirmwareVersion {
    /// BCD rendering: `0x0114` → `1.14`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:X}.{:02X}", self.raw >> 8, self.raw & 0xFF)
    }
}

/// One interface-health check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthCheck {
    pub label: &'static str,
    pub ok: bool,
    pub detail: String,
}

/// Telemetry of a recognised device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Telemetry {
    pub firmware: Option<FirmwareVersion>,
    pub bluetooth: Option<BleDeviceInfo>,
    pub health: Vec<HealthCheck>,
}

impl Telemetry {
    pub fn healthy(&self) -> bool {
        self.health.iter().all(|c| c.ok)
    }
}

struct Expected {
    label: &'static str,
    matches: fn(&HidInterface) -> bool,
}

fn expected_collections(r: &Recognition) -> Vec<Expected> {
    let keyboard = Expected {
        label: tr(
            "Collezione tastiera standard (0x0001/0x0006)",
            "Standard keyboard collection (0x0001/0x0006)",
        ),
        matches: |i| i.usage_page == 0x0001 && i.usage == 0x0006,
    };
    match (r.connection, &r.support) {
        (
            Connection::UsbCable,
            Support::Configurable {
                family: crate::ProtocolFamily::Pan1080Mouse,
            },
        ) => vec![
            Expected {
                label: tr(
                    "Collezione mouse standard (0x0001/0x0002)",
                    "Standard mouse collection (0x0001/0x0002)",
                ),
                matches: |i| i.usage_page == 0x0001 && i.usage == 0x0002,
            },
            Expected {
                label: tr(
                    "Canale comandi 0xFFFF/0x0002 (feature 65 B)",
                    "Command channel 0xFFFF/0x0002 (feature 65 B)",
                ),
                matches: |i| i.usage_page == 0xFFFF && i.usage == 0x0002 && i.feature_len == 65,
            },
        ],
        (
            Connection::UsbCable,
            Support::Configurable {
                family: crate::ProtocolFamily::SonixReport04,
            },
        ) => vec![
            keyboard,
            Expected {
                label: tr(
                    "Canale comandi 0xFF1C/0x0092 (64 B)",
                    "Command channel 0xFF1C/0x0092 (64 B)",
                ),
                matches: |i| {
                    i.usage_page == AK33_USAGE_PAGE
                        && i.usage == AK33_USAGE
                        && i.input_len == 64
                        && i.output_len == 64
                },
            },
        ],
        (Connection::UsbCable, Support::Configurable { .. }) => vec![
            keyboard,
            Expected {
                label: tr(
                    "Canale comandi 0xFF13 (feature 65 B)",
                    "Command channel 0xFF13 (feature 65 B)",
                ),
                matches: |i| i.usage_page == 0xFF13 && i.feature_len == 65,
            },
            Expected {
                label: tr(
                    "Canale display 0xFF68 (output 4097 B)",
                    "Display channel 0xFF68 (output 4097 B)",
                ),
                matches: |i| i.usage_page == 0xFF68 && i.output_len == 4097,
            },
            Expected {
                label: tr("Canale eventi 0xFFFF/0x0001", "Event channel 0xFFFF/0x0001"),
                matches: |i| i.usage_page == 0xFFFF && i.usage == 0x0001,
            },
        ],
        (Connection::Receiver24G, _) => vec![
            keyboard,
            Expected {
                label: tr(
                    "Canale comandi 2.4G 0xFF60 (33 B)",
                    "2.4G command channel 0xFF60 (33 B)",
                ),
                matches: |i| i.usage_page == 0xFF60 && i.input_len == 33 && i.output_len == 33,
            },
            Expected {
                label: tr("Canale eventi 0xFFFF/0x0001", "Event channel 0xFFFF/0x0001"),
                matches: |i| i.usage_page == 0xFFFF && i.usage == 0x0001,
            },
        ],
        (Connection::Bluetooth, _) if r.model == Some(crate::Model::Ak820Pro) => vec![keyboard],
        _ => Vec::new(),
    }
}

/// Checks that the expected collections exist and that only Windows' own
/// drivers are bound, with no Device Manager problem.
pub fn interface_health(dev: &PhysicalDevice, r: &Recognition) -> Vec<HealthCheck> {
    let mut checks: Vec<HealthCheck> = expected_collections(r)
        .into_iter()
        .map(|e| {
            let found = dev.interfaces.iter().find(|i| (e.matches)(i));
            HealthCheck {
                label: e.label,
                ok: found.is_some(),
                detail: match found {
                    Some(i) => format!(
                        "presente ({})",
                        match (i.interface_number, i.collection) {
                            (Some(mi), Some(col)) => format!("MI_{mi:02X} COL{col:02X}"),
                            (Some(mi), None) => format!("MI_{mi:02X}"),
                            (None, Some(col)) => format!("COL{col:02X}"),
                            (None, None) => "—".into(),
                        }
                    ),
                    None => "mancante".into(),
                },
            }
        })
        .collect();

    let drivers: Vec<_> = dev
        .interfaces
        .iter()
        .filter_map(|i| i.function_driver.as_ref())
        .collect();
    if !drivers.is_empty() {
        let mut services: Vec<String> = drivers
            .iter()
            .map(|d| {
                format!(
                    "{} ({})",
                    d.service.as_deref().unwrap_or("?"),
                    d.inf.as_deref().unwrap_or("?")
                )
            })
            .collect();
        services.sort();
        services.dedup();
        let third_party: Vec<_> = drivers.iter().filter(|d| !d.is_inbox()).collect();
        checks.push(HealthCheck {
            label: tr("Driver inclusi in Windows", "Drivers included in Windows"),
            ok: third_party.is_empty(),
            detail: if third_party.is_empty() {
                services.join(", ")
            } else {
                tr!(
                    "driver di terze parti: {}",
                    "third-party drivers: {}",
                    third_party
                        .iter()
                        .map(|d| d.inf.as_deref().unwrap_or("?"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            },
        });
        let problems: Vec<u32> = drivers
            .iter()
            .filter_map(|d| d.problem_code)
            .filter(|&c| c != 0)
            .collect();
        checks.push(HealthCheck {
            label: tr(
                "Nessun problema in Gestione dispositivi",
                "No problem in Device Manager",
            ),
            ok: problems.is_empty(),
            detail: if problems.is_empty() {
                tr("nessun codice di errore", "no error code").into()
            } else {
                tr!(
                    "codici di problema: {problems:?}",
                    "problem codes: {problems:?}"
                )
            },
        });
    }
    checks
}

/// Gathers telemetry for a recognised device.
pub fn collect(dev: &PhysicalDevice, r: &Recognition, ble: Option<BleDeviceInfo>) -> Telemetry {
    let firmware = match r.connection {
        Connection::UsbCable => Some(FirmwareComponent::Keyboard),
        Connection::Receiver24G | Connection::Bluetooth => Some(FirmwareComponent::Radio),
        Connection::Other => None,
    }
    .filter(|_| r.model == Some(crate::Model::Ak820Pro))
    .map(|component| FirmwareVersion {
        raw: dev.release,
        component,
    });
    Telemetry {
        firmware,
        bluetooth: ble,
        health: interface_health(dev, r),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::group;
    use crate::registry::{fixtures::*, recognize};
    use hub_hid::DriverInfo;

    fn inbox(service: &str, inf: &str) -> Option<DriverInfo> {
        Some(DriverInfo {
            instance_id: String::new(),
            service: Some(service.into()),
            inf: Some(inf.into()),
            provider: Some("Microsoft".into()),
            problem_code: Some(0),
        })
    }

    #[test]
    fn bcd_rendering() {
        let v = FirmwareVersion {
            raw: 0x0114,
            component: FirmwareComponent::Keyboard,
        };
        assert_eq!(v.to_string(), "1.14");
        let v = FirmwareVersion {
            raw: 0x0138,
            component: FirmwareComponent::Radio,
        };
        assert_eq!(v.to_string(), "1.38");
    }

    #[test]
    fn healthy_usb_keyboard() {
        let mut usb = ak820_usb();
        for i in &mut usb {
            i.function_driver = inbox("HidUsb", "input.inf");
        }
        let dev = &group(usb)[0];
        let r = recognize(dev).unwrap();
        let t = collect(dev, &r, None);
        assert_eq!(t.firmware.unwrap().to_string(), "1.14");
        assert_eq!(t.firmware.unwrap().component, FirmwareComponent::Keyboard);
        assert!(t.healthy(), "{:?}", t.health);
        assert_eq!(t.health.len(), 6);
        assert_eq!(t.health[5].detail, "nessun codice di errore");
        assert_eq!(t.health[4].detail, "HidUsb (input.inf)");
    }

    #[test]
    fn missing_display_channel_is_reported() {
        let mut usb = ak820_usb();
        usb.retain(|i| i.usage_page != 0xFF68);
        let dev = &group(usb)[0];
        let r = recognize(dev).unwrap();
        let t = collect(dev, &r, None);
        assert!(!t.healthy());
        let bad: Vec<_> = t.health.iter().filter(|c| !c.ok).map(|c| c.label).collect();
        assert_eq!(bad, ["Canale display 0xFF68 (output 4097 B)"]);
    }

    #[test]
    fn third_party_driver_is_reported() {
        let mut usb = ak820_usb();
        for i in &mut usb {
            i.function_driver = inbox("HidUsb", "input.inf");
        }
        usb[7].function_driver = Some(DriverInfo {
            inf: Some("oem12.inf".into()),
            provider: Some("Vendor".into()),
            ..Default::default()
        });
        let dev = &group(usb)[0];
        let r = recognize(dev).unwrap();
        let t = collect(dev, &r, None);
        let drivers = t
            .health
            .iter()
            .find(|c| c.label == "Driver inclusi in Windows")
            .unwrap();
        assert!(!drivers.ok);
        assert!(drivers.detail.contains("oem12.inf"));
    }

    #[test]
    fn healthy_ak33() {
        let dev = &group(ak33_usb())[0];
        let r = recognize(dev).unwrap();
        let t = collect(dev, &r, None);
        assert!(t.healthy(), "{:?}", t.health);
        assert!(t.health.len() >= 2);
    }

    #[test]
    fn receiver_and_bluetooth_report_radio_firmware() {
        for fixture in [ak820_receiver(), ak820_ble()] {
            let dev = &group(fixture)[0];
            let r = recognize(dev).unwrap();
            let t = collect(dev, &r, None);
            let fw = t.firmware.unwrap();
            assert_eq!(fw.component, FirmwareComponent::Radio);
            assert_eq!(fw.to_string(), "1.38");
            assert!(t.healthy(), "{:?}", t.health);
        }
    }

    #[test]
    fn aj179_has_no_firmware_claim() {
        let dev = &group(aj179_ble())[0];
        let r = recognize(dev).unwrap();
        let t = collect(dev, &r, None);
        assert_eq!(t.firmware, None);
        assert!(t.health.is_empty());
    }
}
