//! Device registry: decides what a physical device is and what Cygnus may do with it.
//!
//! The rules come from the phase 1 audit (docs/HARDWARE_REPORT.md). The VID
//! alone never identifies a product (Sonix `0C45` is shared with other brands),
//! so every rule also checks the product string or the HID collections.

use crate::catalog::{self, Known};
use crate::model::PhysicalDevice;
use hid::Bus;
use i18n::tr;
use std::fmt;

const VID_SONIX: u16 = 0x0C45;
const VID_AJ179: u16 = 0x3151;
/// Command collection of the AJ179 PRO on the cable (interface 2).
pub const MOUSE_USAGE_PAGE: u16 = 0xFFFF;
pub const MOUSE_USAGE: u16 = 0x0002;
/// Usage of the AJ179 PRO event collection (input reports, same usage page).
pub const MOUSE_EVENT_USAGE: u16 = 0x0001;

pub const VID_LOGITECH: u16 = 0x046D;

/// Command collection of the AK33 RGB (output and input reports).
pub const AK33_USAGE_PAGE: u16 = 0xFF1C;
pub const AK33_USAGE: u16 = 0x0092;

/// Product model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Model {
    Ak820Pro,
    Aj179Pro,
    Ak33Rgb,
    /// TC-Helicon mixer, reached through its own driver (`app`'s `goxlr_mini`
    /// module), never through HID: no rule here recognises it.
    GoxlrMini,
    /// Logitech headset, found among the audio devices of Windows
    /// (`app`'s `g435` module): no rule here recognises it.
    G435,
    /// Elgato's keys with a screen each, in all their models, looked after
    /// by `app`'s `stream_deck` module: no rule here recognises it.
    StreamDeck,
    /// Logitech mouse, looked for also behind its receiver by `app`'s
    /// `mx_vertical` module: no rule here recognises it.
    MxVertical,
    /// Logitech keyboard with a cable and nothing to set in it: only shown.
    K120,
}

impl Model {
    pub fn name(self) -> &'static str {
        match self {
            Model::Ak820Pro => "AJAZZ AK820 Pro",
            Model::Aj179Pro => "AJAZZ AJ179 PRO",
            Model::Ak33Rgb => "AJAZZ AK33 RGB",
            Model::GoxlrMini => "GoXLR Mini",
            Model::G435 => "Logitech G435",
            Model::StreamDeck => "Elgato Stream Deck",
            Model::MxVertical => "Logitech MX Vertical",
            Model::K120 => "Logitech K120",
        }
    }

    /// It has a cable only, and no battery.
    pub fn wired_only(self) -> bool {
        match self {
            // AJAZZ also sells a wireless AK33, not tested: how it differs
            // is not known.
            Model::Ak33Rgb | Model::K120 | Model::GoxlrMini | Model::StreamDeck => true,
            Model::Ak820Pro | Model::Aj179Pro | Model::G435 | Model::MxVertical => false,
        }
    }
}

/// How the device is connected to the PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Connection {
    UsbCable,
    /// Through the 2.4 GHz USB receiver.
    Receiver24G,
    Bluetooth,
    Other,
}

impl Connection {
    fn from_bus(bus: Bus) -> Self {
        match bus {
            Bus::Usb => Connection::UsbCable,
            Bus::BluetoothLe | Bus::BluetoothClassic => Connection::Bluetooth,
            Bus::Other => Connection::Other,
        }
    }
}

impl fmt::Display for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Connection::UsbCable => tr("USB (cavo)", "USB (cable)"),
            Connection::Receiver24G => tr("Ricevitore 2.4 GHz", "2.4 GHz receiver"),
            Connection::Bluetooth => "Bluetooth",
            Connection::Other => tr("Altro", "Other"),
        })
    }
}

/// Configuration protocol family (PROTOCOL_REPORT §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolFamily {
    /// `04 xx` commands on 65-byte feature reports, collection `0xFF13`.
    SonixFeature04,
    /// 2.4 GHz receiver: 33-byte output/input reports on collection `0xFF60`
    /// (`protocol::dongle`); on-board lighting and clock only.
    Dongle24G,
    /// RongYuan PAN1080 mouse: 65-byte feature reports on usage page
    /// `0xFFFF` usage 2, interface 2 (`protocol::mouse`).
    Pan1080Mouse,
    /// AK33 RGB: 64-byte output/input reports with ID `04` on usage page
    /// `0xFF1C` usage `0x92` (`protocol::ak33`).
    SonixReport04,
}

/// What Cygnus can do with a recognised device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Support {
    /// Known protocol; writes allowed through `write` (phase 6 commands only).
    Configurable { family: ProtocolFamily },
    /// Recognised, but this connection exposes no configuration channel.
    ReadOnly { reason: &'static str },
    /// Recognised; the protocol for this connection is planned for a later phase.
    Planned { reason: &'static str },
    /// Known device that Cygnus does not support.
    Unsupported { reason: &'static str },
    /// Must never be touched (bootloader, firmware update).
    Blocked { reason: &'static str },
}

impl Support {
    /// Writable through a keyboard protocol (cable or receiver).
    pub fn configures_keyboard(&self) -> bool {
        matches!(
            self,
            Support::Configurable {
                family: ProtocolFamily::SonixFeature04 | ProtocolFamily::Dongle24G
            }
        )
    }

    pub fn label(&self) -> &'static str {
        match self {
            Support::Configurable { .. } => "Supportato",
            Support::ReadOnly { .. } => tr("Solo lettura", "Read only"),
            Support::Planned { .. } => tr("Supporto previsto", "Support planned"),
            Support::Unsupported { .. } => tr("Non supportato", "Not supported"),
            Support::Blocked { .. } => "Bloccato",
        }
    }

    pub fn explanation(&self) -> &'static str {
        match self {
            Support::Configurable {
                family: ProtocolFamily::SonixFeature04,
            } => tr(
                "Canale comandi trovato (famiglia B). Scrittura disponibile per luci, tasti, macro, display, orologio e sospensione.",
                "Command channel found (family B). Writing available for lighting, keys, macros, display, clock and sleep.",
            ),
            Support::Configurable {
                family: ProtocolFamily::Dongle24G,
            } => tr(
                "Canale comandi 2.4G trovato.",
                "2.4G command channel found.",
            ),
            Support::Configurable {
                family: ProtocolFamily::Pan1080Mouse,
            } => tr(
                "Canale comandi trovato. Scrittura disponibile per tasti, DPI, macro e prestazioni.",
                "Command channel found. Writing available for buttons, DPI, macros and performance.",
            ),
            Support::Configurable {
                family: ProtocolFamily::SonixReport04,
            } => tr(
                "Canale comandi trovato. Scrittura disponibile per luci, tasti e profili.",
                "Command channel found. Writing available for lighting, keys and profiles.",
            ),
            Support::ReadOnly { reason }
            | Support::Planned { reason }
            | Support::Unsupported { reason }
            | Support::Blocked { reason } => reason,
        }
    }
}

/// Outcome of recognition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recognition {
    /// `None` for devices recognised only as a vendor component (e.g. bootloader).
    pub model: Option<Model>,
    pub title: String,
    pub connection: Connection,
    pub support: Support,
    /// Identifier of the rule that matched, for logs and diagnostics.
    pub rule: &'static str,
}

/// A physical device with its recognition, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedDevice {
    pub device: PhysicalDevice,
    pub recognition: Option<Recognition>,
    /// Present for recognised devices only.
    pub telemetry: Option<crate::telemetry::Telemetry>,
}

fn rec(model: Model, connection: Connection, support: Support, rule: &'static str) -> Recognition {
    Recognition {
        model: Some(model),
        title: model.name().to_owned(),
        connection,
        support,
        rule,
    }
}

/// Returns what the device is, or `None` if it is not an AJAZZ device known to Cygnus.
pub fn recognize(dev: &PhysicalDevice) -> Option<Recognition> {
    match (dev.vendor_id, dev.product_id) {
        (VID_SONIX, 0x7140) => Some(Recognition {
            model: None,
            title: "Bootloader Sonix (ISP)".into(),
            connection: Connection::from_bus(dev.bus),
            support: Support::Blocked {
                reason: tr(
                    "Modalità di aggiornamento firmware: Cygnus non comunica mai con questo dispositivo.",
                    "Firmware update mode: Cygnus never talks to this device.",
                ),
            },
            rule: "sonix.isp-7140",
        }),

        (VID_SONIX, 0x8009 | 0x800A) if dev.bus == Bus::Usb && dev.product_is("AK820") => {
            let family_b = dev.collection(0xFF13).is_some_and(|c| c.feature_len == 65);
            Some(if family_b {
                rec(
                    Model::Ak820Pro,
                    Connection::UsbCable,
                    Support::Configurable {
                        family: ProtocolFamily::SonixFeature04,
                    },
                    "ak820pro.usb.family-b",
                )
            } else {
                rec(
                    Model::Ak820Pro,
                    Connection::UsbCable,
                    Support::Unsupported {
                        reason: tr(
                            "Canale comandi 0xFF13 (feature 65 B) assente: firmware o revisione diversi da quelli verificati.",
                            "Command channel 0xFF13 (feature 65 B) missing: firmware or revision different from the ones verified.",
                        ),
                    },
                    "ak820pro.usb.unknown-layout",
                )
            })
        }

        (VID_SONIX, 0x880D) if dev.bus == Bus::Usb && dev.collection(0xFF67).is_some() => {
            let mut r = rec(
                Model::Ak820Pro,
                Connection::UsbCable,
                Support::Unsupported {
                    reason: tr(
                        "Revisione 880D: protocollo (0xFF67/0xFF70) non ancora decodificato.",
                        "Revision 880D: protocol (0xFF67/0xFF70) not decoded yet.",
                    ),
                },
                "ak820pro.usb.rev-880d",
            );
            r.title.push_str(" (revisione 880D)");
            Some(r)
        }

        (VID_SONIX, 0xFDFD)
            if dev.bus == Bus::Usb
                && dev.product_is("2.4G Dongle")
                && dev
                    .collection(0xFF60)
                    .is_some_and(|c| c.input_len == 33 && c.output_len == 33) =>
        {
            Some(rec(
                Model::Ak820Pro,
                Connection::Receiver24G,
                Support::Configurable {
                    family: ProtocolFamily::Dongle24G,
                },
                "ak820pro.receiver-24g",
            ))
        }

        (VID_SONIX, 0xFEFE)
            if matches!(dev.bus, Bus::BluetoothLe | Bus::BluetoothClassic)
                && dev.has_collection(0x0001, 0x0006) =>
        {
            Some(rec(
                Model::Ak820Pro,
                Connection::Bluetooth,
                Support::ReadOnly {
                    reason: tr(
                        "In Bluetooth la tastiera non espone canali di configurazione. Per configurarla collegala via USB.",
                        "Over Bluetooth the keyboard exposes no configuration channel. Connect it via USB to configure it.",
                    ),
                },
                "ak820pro.bluetooth",
            ))
        }

        // Its strings are generic ("SONiX", "USB DEVICE"), so the vendor
        // collection is checked too. HYPOTHESIS: no other brand ships this
        // product id with the same collections.
        (VID_SONIX, 0x7903)
            if dev.bus == Bus::Usb
                && dev.product_is("USB DEVICE")
                && dev.interfaces.iter().any(|i| {
                    i.usage_page == AK33_USAGE_PAGE
                        && i.usage == AK33_USAGE
                        && i.input_len == 64
                        && i.output_len == 64
                }) =>
        {
            Some(rec(
                Model::Ak33Rgb,
                Connection::UsbCable,
                Support::Configurable {
                    family: ProtocolFamily::SonixReport04,
                },
                "ak33rgb.usb",
            ))
        }

        // The VID is shared by many brands: the product string decides.
        (VID_AJ179, 0x4026) if dev.bus == Bus::Usb && dev.product_is("AJAZZ AJ179 PRO") => {
            let channel = dev.interfaces.iter().any(|i| {
                i.usage_page == MOUSE_USAGE_PAGE && i.usage == MOUSE_USAGE && i.feature_len == 65
            });
            Some(if channel {
                rec(
                    Model::Aj179Pro,
                    Connection::UsbCable,
                    Support::Configurable {
                        family: ProtocolFamily::Pan1080Mouse,
                    },
                    "aj179pro.usb",
                )
            } else {
                rec(
                    Model::Aj179Pro,
                    Connection::UsbCable,
                    Support::Unsupported {
                        reason: tr(
                            "Canale comandi (feature 65 B) assente: firmware diverso da quello verificato.",
                            "Command channel (feature 65 B) missing: firmware different from the one verified.",
                        ),
                    },
                    "aj179pro.usb.unknown-layout",
                )
            })
        }

        // Only the keys and the media keys of any keyboard (read from one,
        // 2026-12-29): no channel of its own.
        (VID_LOGITECH, 0xC31C) if dev.bus == Bus::Usb => Some(rec(
            Model::K120,
            Connection::UsbCable,
            Support::ReadOnly {
                reason: tr(
                    "La tastiera non ha funzioni da configurare.",
                    "The keyboard has no functions to configure.",
                ),
            },
            "k120.usb",
        )),

        // A receiver the original drives. Which mouse is paired is known
        // only once its id is read through it: the mouse worker hides the
        // receiver when it is not an AJ179 PRO.
        (VID_AJ179, pid)
            if dev.bus == Bus::Usb
                && protocol::mouse::receiver::max_rate(pid).is_some()
                && dev.interfaces.iter().any(|i| {
                    i.usage_page == MOUSE_USAGE_PAGE
                        && i.usage == MOUSE_USAGE
                        && i.feature_len == 65
                }) =>
        {
            Some(rec(
                Model::Aj179Pro,
                Connection::Receiver24G,
                Support::Configurable {
                    family: ProtocolFamily::Pan1080Mouse,
                },
                "aj179pro.receiver-24g",
            ))
        }

        (VID_AJ179, 0x402C) if dev.collection(0xFF55).is_some() => Some(rec(
            Model::Aj179Pro,
            Connection::from_bus(dev.bus),
            Support::ReadOnly {
                reason: tr(
                    "In Bluetooth la periferica non si configura: collegala con il cavo USB.",
                    "Over Bluetooth the device cannot be configured: connect it with the USB cable.",
                ),
            },
            "aj179pro.bluetooth",
        )),

        _ => None,
    }
}

/// Makers whose devices are looked after outside this registry (see
/// [`Model`]): Elgato and TC-Helicon.
const VIDS_ELSEWHERE: [u16; 2] = [0x0FD9, 0x1220];
/// Devices looked after there one by one: the MX Vertical on the cable and
/// over Bluetooth, and Logitech's receiver, asked for what is behind it.
const ELSEWHERE: [(u16, u16); 3] = [(0x046D, 0xC08A), (0x046D, 0xB020), (0x046D, 0xC52B)];

/// A connected device that Cygnus does not support yet, for the user to ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported<'a> {
    pub device: &'a PhysicalDevice,
    /// Its entry in the catalogue, if it has one.
    pub known: Option<&'static Known>,
}

impl Unsupported<'_> {
    /// The catalogue's name, or what the device says of itself, or its ids.
    pub fn name(&self) -> String {
        let own = || {
            let text = |s: &Option<String>| s.as_deref().map(str::trim).unwrap_or("").to_owned();
            let maker = text(&self.device.manufacturer);
            let product = text(&self.device.product);
            if product.is_empty() || product.starts_with(&maker) {
                product
            } else {
                format!("{maker} {product}")
            }
        };
        let name = self.known.map_or_else(own, |k| k.name.to_owned());
        if name.is_empty() {
            format!(
                "{:04X}:{:04X}",
                self.device.vendor_id, self.device.product_id
            )
        } else {
            name
        }
    }
}

/// `dev` as a device to ask for: not recognised, connected by USB or
/// Bluetooth, and in the catalogue or at least a keyboard or a mouse. What is
/// built into the PC is left out, as are the makers looked after elsewhere.
pub fn unsupported(dev: &PhysicalDevice) -> Option<Unsupported<'_>> {
    if dev.bus == Bus::Other
        || VIDS_ELSEWHERE.contains(&dev.vendor_id)
        || ELSEWHERE.contains(&(dev.vendor_id, dev.product_id))
        || recognize(dev).is_some()
    {
        return None;
    }
    let known = catalog::find(dev.vendor_id, dev.product_id, dev.bus);
    let input = dev.has_collection(0x0001, 0x0002) || dev.has_collection(0x0001, 0x0006);
    (known.is_some() || input).then_some(Unsupported { device: dev, known })
}

/// The same for a device met behind a receiver ([`crate::hidpp::Paired`]).
pub fn ask_for(dev: &PhysicalDevice) -> Unsupported<'_> {
    Unsupported {
        device: dev,
        known: catalog::find(dev.vendor_id, dev.product_id, dev.bus),
    }
}

/// Recognises a paired Bluetooth device that is currently absent (no HID
/// collections to inspect): only VID/PID pairs verified in the audit.
pub fn recognize_paired(dev: &PhysicalDevice) -> Option<Recognition> {
    match (dev.vendor_id, dev.product_id) {
        (VID_SONIX, 0xFEFE) => Some(rec(
            Model::Ak820Pro,
            Connection::Bluetooth,
            Support::ReadOnly {
                reason: tr(
                    "Associata ma non connessa: accendila o premi un tasto per riconnetterla. In Bluetooth la tastiera non espone canali di configurazione.",
                    "Paired but not connected: switch it on or press a key to reconnect it. Over Bluetooth the keyboard exposes no configuration channel.",
                ),
            },
            "ak820pro.bluetooth.paired",
        )),
        (VID_AJ179, 0x402C) => Some(rec(
            Model::Aj179Pro,
            Connection::Bluetooth,
            Support::ReadOnly {
                reason: tr(
                    "Associata ma non connessa. In Bluetooth la periferica non si configura: collegala con il cavo USB.",
                    "Paired but not connected. Over Bluetooth the device cannot be configured: connect it with the USB cable.",
                ),
            },
            "aj179pro.paired",
        )),
        _ => None,
    }
}

/// HID collections reconstructed from the phase 1 audit tables, for tests.
#[cfg(test)]
pub(crate) mod fixtures {
    use hid::{Bus, HidInterface};

    #[allow(clippy::too_many_arguments)]
    pub fn iface(
        container: &str,
        vid: u16,
        pid: u16,
        release: u16,
        bus: Bus,
        mi: Option<u8>,
        col: Option<u8>,
        page: u16,
        usage: u16,
        lens: (u16, u16, u16),
        product: Option<&str>,
    ) -> HidInterface {
        HidInterface {
            path: format!(r"\\?\HID#{vid:04X}_{pid:04X}_{mi:?}_{col:?}"),
            instance_id: String::new(),
            container_id: Some(container.to_owned()),
            vendor_id: vid,
            product_id: pid,
            release,
            usage_page: page,
            usage,
            input_len: lens.0,
            output_len: lens.1,
            feature_len: lens.2,
            manufacturer: product.map(|_| "SONiX".to_owned()),
            product: product.map(str::to_owned),
            bus,
            interface_number: mi,
            collection: col,
            function_driver: None,
        }
    }

    /// HARDWARE_REPORT §3.0: `0C45:8009`, firmware 0x0114.
    pub fn ak820_usb() -> Vec<HidInterface> {
        let c = "{AAAAAAAA-0000-0000-0000-000000000001}";
        let p = Some("AK820");
        let f = |mi, col, page, usage, lens| {
            iface(
                c,
                0x0C45,
                0x8009,
                0x0114,
                Bus::Usb,
                Some(mi),
                col,
                page,
                usage,
                lens,
                p,
            )
        };
        vec![
            f(0, None, 0x0001, 0x0006, (9, 2, 0)),
            f(1, Some(1), 0x000C, 0x0001, (3, 0, 0)),
            f(1, Some(2), 0x0001, 0x0080, (2, 0, 0)),
            f(1, Some(3), 0x0001, 0x0006, (16, 0, 0)),
            f(1, Some(4), 0x0001, 0x0002, (5, 0, 0)),
            f(1, Some(5), 0xFFFF, 0x0001, (4, 0, 0)),
            f(2, None, 0xFF68, 0x0061, (65, 4097, 0)),
            f(3, None, 0xFF13, 0x0001, (65, 65, 65)),
        ]
    }

    /// HARDWARE_REPORT §4.0: receiver `0C45:FDFD`, bcd 0x0138.
    pub fn ak820_receiver() -> Vec<HidInterface> {
        let c = "{AAAAAAAA-0000-0000-0000-000000000002}";
        let p = Some("2.4G Dongle");
        let f = |mi, col, page, usage, lens| {
            iface(
                c,
                0x0C45,
                0xFDFD,
                0x0138,
                Bus::Usb,
                Some(mi),
                col,
                page,
                usage,
                lens,
                p,
            )
        };
        vec![
            f(0, None, 0x0001, 0x0006, (9, 2, 0)),
            f(1, None, 0x0001, 0x0002, (6, 0, 0)),
            f(2, Some(1), 0x000C, 0x0001, (3, 0, 0)),
            f(2, Some(5), 0xFFFF, 0x0001, (4, 0, 0)),
            f(3, None, 0xFF60, 0x0061, (33, 33, 0)),
            f(4, None, 0xFF59, 0x0061, (65, 65, 0)),
        ]
    }

    /// HARDWARE_REPORT §2.3: Bluetooth LE `0C45:FEFE`, empty HID strings.
    pub fn ak820_ble() -> Vec<HidInterface> {
        let c = "{AAAAAAAA-0000-0000-0000-000000000003}";
        let f = |col, page, usage, lens| {
            iface(
                c,
                0x0C45,
                0xFEFE,
                0x0138,
                Bus::BluetoothLe,
                None,
                Some(col),
                page,
                usage,
                lens,
                None,
            )
        };
        vec![
            f(1, 0x0001, 0x0006, (9, 2, 0)),
            f(2, 0x0001, 0x0080, (2, 0, 0)),
            f(3, 0x0001, 0x0002, (6, 0, 0)),
            f(4, 0x000C, 0x0001, (3, 0, 0)),
            f(5, 0x0001, 0x0006, (16, 0, 0)),
            f(6, 0x000C, 0x0001, (2, 0, 0)),
            f(7, 0x0001, 0x000E, (9, 0, 0)),
        ]
    }

    /// AJ179 PRO in Bluetooth LE, as detected by the probe tool on 2026-12-07.
    pub fn aj179_ble() -> Vec<HidInterface> {
        let c = "{AAAAAAAA-0000-0000-0000-000000000004}";
        let f = |col, page, usage, lens| {
            iface(
                c,
                0x3151,
                0x402C,
                0x0300,
                Bus::BluetoothLe,
                None,
                Some(col),
                page,
                usage,
                lens,
                None,
            )
        };
        vec![
            f(1, 0x0001, 0x0006, (9, 2, 0)),
            f(2, 0x000C, 0x0001, (3, 0, 0)),
            f(3, 0x0001, 0x0080, (2, 0, 0)),
            f(4, 0x0001, 0x0006, (16, 0, 0)),
            f(5, 0x0001, 0x0002, (8, 0, 0)),
            f(6, 0xFF55, 0x0202, (66, 66, 0)),
        ]
    }

    /// AJ179 PRO on the cable, as enumerated on 2026-12-19 (firmware 0x0301).
    pub fn aj179_usb() -> Vec<HidInterface> {
        let c = "{AAAAAAAA-0000-0000-0000-000000000007}";
        let p = Some("AJAZZ AJ179 PRO");
        let f = |mi, col, page, usage, lens| {
            iface(
                c,
                0x3151,
                0x4026,
                0x0301,
                Bus::Usb,
                Some(mi),
                col,
                page,
                usage,
                lens,
                p,
            )
        };
        vec![
            f(0, None, 0x0001, 0x0002, (8, 0, 0)),
            f(1, Some(1), 0x000C, 0x0001, (3, 0, 0)),
            f(1, Some(2), 0x0001, 0x0080, (2, 0, 0)),
            f(1, Some(3), 0x0001, 0x0006, (8, 0, 0)),
            f(1, Some(4), 0xFFFF, 0x0001, (4, 0, 0)),
            f(2, None, 0xFFFF, 0x0002, (0, 0, 65)),
        ]
    }

    /// AK33 RGB (82 keys, ANSI) on the cable, as enumerated on 2026-12-23.
    pub fn ak33_usb() -> Vec<HidInterface> {
        let c = "{AAAAAAAA-0000-0000-0000-000000000009}";
        let p = Some("USB DEVICE");
        let f = |mi, col, page, usage, lens| {
            iface(
                c,
                0x0C45,
                0x7903,
                0x0203,
                Bus::Usb,
                Some(mi),
                col,
                page,
                usage,
                lens,
                p,
            )
        };
        vec![
            f(0, None, 0x0001, 0x0006, (9, 2, 65)),
            f(1, Some(1), 0x0001, 0x0006, (16, 0, 0)),
            f(1, Some(2), 0x0001, 0x0080, (2, 0, 0)),
            f(1, Some(3), 0x000C, 0x0001, (3, 0, 0)),
            f(1, Some(4), 0xFF1C, 0x0092, (64, 64, 0)),
        ]
    }

    /// 8K receiver of the AJ179 PRO (PAW3395, id 1851), as enumerated on
    /// 2026-12-23: the same collections as the cable.
    pub fn aj179_receiver() -> Vec<HidInterface> {
        let mut r = aj179_usb();
        for i in &mut r {
            i.container_id = Some("{AAAAAAAA-0000-0000-0000-000000000008}".into());
            i.product_id = 0x402D;
            i.release = 0x0300;
            i.product = Some("AJAZZ 2.4G 8K".into());
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::model::group;

    fn one(interfaces: Vec<hid::HidInterface>) -> Option<Recognition> {
        let devices = group(interfaces);
        assert_eq!(devices.len(), 1);
        recognize(&devices[0])
    }

    #[test]
    fn only_unrecognised_devices_are_asked_for() {
        for ours in [ak820_usb(), ak820_receiver(), ak820_ble(), aj179_ble()] {
            assert_eq!(unsupported(&group(ours)[0]), None);
        }
        let device = |vid, bus, usage, product| {
            let lens = (9, 0, 0);
            let i = iface(
                "{A}", vid, 0xC088, 1, bus, None, None, 1, usage, lens, product,
            );
            group(vec![i]).remove(0)
        };
        let logitech = device(0x046D, Bus::Usb, 0x0002, Some("PRO"));
        let known = unsupported(&logitech).expect("listed");
        assert_eq!(known.name(), "Logitech G Pro Wireless");
        assert_eq!(known.known.map(|k| k.driver), Some("hidpp20"));
        let other = device(0x1234, Bus::Usb, 0x0002, Some("Fast"));
        assert_eq!(unsupported(&other).expect("a mouse").name(), "SONiX Fast");
        let nameless = device(0x1234, Bus::BluetoothLe, 0x0006, None);
        assert_eq!(unsupported(&nameless).expect("keys").name(), "1234:C088");
        // Built into the PC, a gamepad, a Stream Deck.
        assert_eq!(unsupported(&device(0x1234, Bus::Other, 0x0002, None)), None);
        assert_eq!(unsupported(&device(0x1234, Bus::Usb, 0x0005, None)), None);
        assert_eq!(unsupported(&device(0x0FD9, Bus::Usb, 0x0006, None)), None);
    }

    #[test]
    fn the_k120_is_known_and_has_no_battery() {
        let usb = |pid| {
            let lens = (9, 2, 0);
            vec![iface(
                "{A}",
                0x046D,
                pid,
                1,
                Bus::Usb,
                Some(0),
                None,
                1,
                6,
                lens,
                None,
            )]
        };
        let r = one(usb(0xC31C)).expect("recognised");
        assert_eq!(r.model, Some(Model::K120));
        assert_eq!(r.connection, Connection::UsbCable);
        assert!(Model::K120.wired_only() && !Model::MxVertical.wired_only());
        // Another Logitech keyboard.
        assert_eq!(one(usb(0xC31D)), None);
    }

    #[test]
    fn ak820_usb_is_family_b() {
        let r = one(ak820_usb()).expect("recognised");
        assert_eq!(r.model, Some(Model::Ak820Pro));
        assert_eq!(r.connection, Connection::UsbCable);
        assert_eq!(
            r.support,
            Support::Configurable {
                family: ProtocolFamily::SonixFeature04
            }
        );
    }

    #[test]
    fn ak820_receiver_is_recognised() {
        let r = one(ak820_receiver()).expect("recognised");
        assert_eq!(r.model, Some(Model::Ak820Pro));
        assert_eq!(r.connection, Connection::Receiver24G);
        assert_eq!(
            r.support,
            Support::Configurable {
                family: ProtocolFamily::Dongle24G
            }
        );
    }

    #[test]
    fn ak820_bluetooth_is_read_only() {
        let r = one(ak820_ble()).expect("recognised");
        assert_eq!(r.model, Some(Model::Ak820Pro));
        assert_eq!(r.connection, Connection::Bluetooth);
        assert!(matches!(r.support, Support::ReadOnly { .. }));
    }

    #[test]
    fn aj179_bluetooth_is_read_only() {
        let r = one(aj179_ble()).expect("recognised");
        assert_eq!(r.model, Some(Model::Aj179Pro));
        assert!(matches!(r.support, Support::ReadOnly { .. }));
    }

    #[test]
    fn mouse_receiver_is_configurable() {
        // The layout was confirmed on 402D only; the other product ids are
        // assumed to share it (HYPOTHESIS).
        let receiver = aj179_receiver;
        let r = one(receiver()).expect("recognised");
        assert_eq!(r.model, Some(Model::Aj179Pro));
        assert_eq!(r.connection, Connection::Receiver24G);
        assert_eq!(
            r.support,
            Support::Configurable {
                family: ProtocolFamily::Pan1080Mouse
            }
        );
        let mut no_channel = receiver();
        no_channel.retain(|i| i.feature_len != 65);
        assert_eq!(one(no_channel), None);
        let mut unknown = receiver();
        for i in &mut unknown {
            i.product_id = 0x5999;
        }
        assert_eq!(one(unknown), None);
    }

    #[test]
    fn aj179_cable_is_configurable() {
        let r = one(aj179_usb()).expect("recognised");
        assert_eq!(r.model, Some(Model::Aj179Pro));
        assert_eq!(r.connection, Connection::UsbCable);
        assert_eq!(
            r.support,
            Support::Configurable {
                family: ProtocolFamily::Pan1080Mouse
            }
        );
        // Another brand on the same chip is not this mouse.
        let mut other = aj179_usb();
        for i in &mut other {
            i.product = Some("Gaming Mouse".into());
        }
        assert_eq!(one(other), None);
        let mut no_channel = aj179_usb();
        no_channel.retain(|i| i.feature_len != 65);
        assert!(matches!(
            one(no_channel).unwrap().support,
            Support::Unsupported { .. }
        ));
    }

    #[test]
    fn ak33_cable_is_configurable() {
        let r = one(ak33_usb()).expect("recognised");
        assert_eq!(r.model, Some(Model::Ak33Rgb));
        assert_eq!(r.connection, Connection::UsbCable);
        assert_eq!(
            r.support,
            Support::Configurable {
                family: ProtocolFamily::SonixReport04
            }
        );
        // The AK820 Pro's operations are not for it.
        assert!(!r.support.configures_keyboard());
        // The generic strings alone are not enough.
        let mut other = ak33_usb();
        other.retain(|i| i.usage_page != 0xFF1C);
        assert_eq!(one(other), None);
    }

    #[test]
    fn missing_command_channel_is_not_configurable() {
        let mut usb = ak820_usb();
        usb.retain(|i| i.usage_page != 0xFF13);
        let r = one(usb).expect("recognised");
        assert!(matches!(r.support, Support::Unsupported { .. }));
    }

    #[test]
    fn other_sonix_keyboard_with_same_pid_is_ignored() {
        let mut usb = ak820_usb();
        for i in &mut usb {
            i.product = Some("Other Keyboard".into());
        }
        assert_eq!(one(usb), None);
    }

    #[test]
    fn isp_bootloader_is_blocked() {
        let isp = vec![iface(
            "{AAAAAAAA-0000-0000-0000-000000000005}",
            0x0C45,
            0x7140,
            0x0100,
            Bus::Usb,
            None,
            None,
            0xFF00,
            0x0001,
            (65, 65, 0),
            None,
        )];
        let r = one(isp).expect("recognised");
        assert!(matches!(r.support, Support::Blocked { .. }));
        assert_eq!(r.model, None);
    }

    #[test]
    fn rev_880d_is_unsupported() {
        let c = "{AAAAAAAA-0000-0000-0000-000000000006}";
        let rev = vec![
            iface(
                c,
                0x0C45,
                0x880D,
                0x0120,
                Bus::Usb,
                Some(2),
                None,
                0xFF68,
                0x0061,
                (65, 4097, 0),
                None,
            ),
            iface(
                c,
                0x0C45,
                0x880D,
                0x0120,
                Bus::Usb,
                Some(3),
                None,
                0xFF67,
                0x0001,
                (65, 65, 0),
                None,
            ),
        ];
        let r = one(rev).expect("recognised");
        assert!(r.title.contains("880D"));
        assert!(matches!(r.support, Support::Unsupported { .. }));
    }

    #[test]
    fn paired_rules_need_known_ids() {
        let dev = |vid, pid| PhysicalDevice {
            key: "k".into(),
            vendor_id: vid,
            product_id: pid,
            release: 0x0138,
            bus: Bus::BluetoothLe,
            manufacturer: None,
            product: None,
            interfaces: Vec::new(),
        };
        let r = recognize_paired(&dev(0x0C45, 0xFEFE)).unwrap();
        assert_eq!(r.model, Some(Model::Ak820Pro));
        assert_eq!(r.connection, Connection::Bluetooth);
        assert!(recognize_paired(&dev(0x3151, 0x402C)).is_some());
        assert_eq!(recognize_paired(&dev(0x0C45, 0x8009)), None);
        assert_eq!(recognize_paired(&dev(0x046D, 0xB023)), None);
    }

    #[test]
    fn unrelated_device_is_not_recognised() {
        let mouse = vec![iface(
            "{BBBBBBBB-0000-0000-0000-000000000001}",
            0x046D,
            0xC077,
            0x7200,
            Bus::Usb,
            None,
            None,
            0x0001,
            0x0002,
            (5, 0, 0),
            Some("USB Optical Mouse"),
        )];
        assert_eq!(one(mouse), None);
    }
}
