//! The AJ179 PRO mouse, on the cable or through its 2.4 GHz receiver: the
//! only path from [`hub_protocol::mouse`] reports to the mouse.
//!
//! [`MouseLink::open`] requires a recognised AJ179 PRO (or receiver) with
//! its command collection and the original mouse app closed. Reports then go
//! out with the original's timing: 10 ms before each SET_FEATURE and each
//! GET_FEATURE, and nothing for 100 ms after a write.
//!
//! Through the receiver every command and every reply is preceded by the
//! receiver's own steps, as the original (`hub_protocol::mouse::receiver`):
//! the status until it can send (then `F6 05` once), and the status until
//! it can read (then `FC`).

use crate::registry::{MOUSE_USAGE, MOUSE_USAGE_PAGE};
use crate::write::Refusal;
use crate::{Connection, DetectedDevice, ProtocolFamily, Support};
use hub_hid::FeatureChannel;
use hub_i18n::tr;
use hub_protocol::mouse::receiver::{self, Status};
use hub_protocol::mouse::{PAYLOAD_LEN, QUERY_PAUSE, Report, WRITE_SETTLE, frame};
use std::time::Instant;

/// An I/O error after the channel was opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct LinkError(pub String);

pub struct MouseLink {
    channel: FeatureChannel,
    last_write: Option<Instant>,
    /// Through the receiver; `selected` once `F6 05` was sent.
    receiver: Option<Selected>,
}

#[derive(Debug, Clone, Copy)]
struct Selected(bool);

/// True when `dev` is a mouse (or its receiver) this module can talk to.
pub fn is_mouse(dev: &DetectedDevice) -> bool {
    dev.recognition.as_ref().is_some_and(|r| {
        matches!(r.connection, Connection::UsbCable | Connection::Receiver24G)
            && r.support
                == Support::Configurable {
                    family: ProtocolFamily::Pan1080Mouse,
                }
    })
}

/// True when `dev` is the mouse's 2.4 GHz receiver.
pub fn is_receiver(dev: &DetectedDevice) -> bool {
    is_mouse(dev)
        && dev
            .recognition
            .as_ref()
            .is_some_and(|r| r.connection == Connection::Receiver24G)
}

fn gone() -> LinkError {
    LinkError(
        tr(
            "la periferica non risponde attraverso il ricevitore",
            "the device does not answer through the receiver",
        )
        .into(),
    )
}

impl MouseLink {
    /// Checks the device and opens its command collection. Nothing is sent.
    pub fn open(dev: &DetectedDevice) -> Result<Self, Refusal> {
        if !is_mouse(dev) {
            return Err(Refusal::Device(
                tr("periferica non configurabile", "device not configurable").into(),
            ));
        }
        let running =
            !hub_hid::find_processes(crate::telemetry::AJAZZ_MOUSE_APP_EXECUTABLES).is_empty();
        if running {
            return Err(Refusal::Device(
                tr(
                    "l'app AJAZZ Driver (R) è in esecuzione: chiudila prima di configurare la periferica",
                    "the AJAZZ Driver (R) app is running: close it before configuring the device",
                )
                .into(),
            ));
        }
        let iface = dev
            .device
            .interfaces
            .iter()
            .find(|i| {
                i.usage_page == MOUSE_USAGE_PAGE
                    && i.usage == MOUSE_USAGE
                    && usize::from(i.feature_len) == PAYLOAD_LEN + 1
            })
            .ok_or_else(|| {
                Refusal::Device(
                    tr("canale comandi non trovato", "command channel not found").into(),
                )
            })?;
        let channel = FeatureChannel::open(iface).map_err(|e| {
            Refusal::Device(tr!(
                "apertura del canale comandi: {e}",
                "opening the command channel: {e}"
            ))
        })?;
        Ok(Self {
            channel,
            last_write: None,
            receiver: is_receiver(dev).then_some(Selected(false)),
        })
    }

    /// Through the 2.4 GHz receiver.
    pub fn is_receiver(&self) -> bool {
        self.receiver.is_some()
    }

    /// The receiver's status (`F7`), as the original: 10 ms, SET_FEATURE,
    /// 10 ms, GET_FEATURE. On the cable there is none.
    pub fn status(&mut self) -> Result<Option<Status>, LinkError> {
        if self.receiver.is_none() {
            return Ok(None);
        }
        self.settle();
        let reply = self.raw_query(&receiver::status_request())?;
        Ok(Some(receiver::status(&reply)))
    }

    fn raw_query(&mut self, report: &Report) -> Result<Report, LinkError> {
        self.set(report)?;
        std::thread::sleep(receiver::PAUSE);
        let data = self
            .channel
            .get_feature()
            .map_err(|e| LinkError(e.to_string()))?;
        let mut reply = [0u8; PAYLOAD_LEN];
        let n = data.len().min(PAYLOAD_LEN);
        reply[..n].copy_from_slice(&data[..n]);
        tracing::debug!("mouse ← {}", hex(&reply));
        Ok(reply)
    }

    /// Up to 5 status tries, 100 ms apart, until `ready`.
    fn wait_for(&mut self, ready: impl Fn(&Status) -> bool) -> Result<(), LinkError> {
        for _ in 0..receiver::TRIES {
            std::thread::sleep(receiver::TRY_PAUSE);
            let reply = self.raw_query(&receiver::status_request())?;
            if ready(&receiver::status(&reply)) {
                return Ok(());
            }
        }
        Err(gone())
    }

    /// Before a command through the receiver: until it can send, then the
    /// mouse as target (once), then 10 ms.
    fn before_send(&mut self) -> Result<(), LinkError> {
        let Some(Selected(selected)) = self.receiver else {
            return Ok(());
        };
        self.wait_for(|s| s.can_send)?;
        if !selected {
            self.set(&receiver::select_mouse())?;
            self.receiver = Some(Selected(true));
        }
        std::thread::sleep(receiver::PAUSE);
        Ok(())
    }

    /// Before a reply through the receiver: 10 ms, until it can read, then
    /// `FC`, then 10 ms. On the cable, the 10 ms before GET_FEATURE.
    fn before_read(&mut self) -> Result<(), LinkError> {
        std::thread::sleep(QUERY_PAUSE);
        if self.receiver.is_none() {
            return Ok(());
        }
        self.wait_for(|s| s.can_read)?;
        self.set(&receiver::notice_read())?;
        std::thread::sleep(receiver::PAUSE);
        Ok(())
    }

    /// Waits out the quiet time after the last write.
    fn settle(&mut self) {
        if let Some(at) = self.last_write.take() {
            let since = at.elapsed();
            if since < WRITE_SETTLE {
                std::thread::sleep(WRITE_SETTLE - since);
            }
        }
    }

    fn set(&mut self, report: &Report) -> Result<(), LinkError> {
        std::thread::sleep(QUERY_PAUSE);
        tracing::debug!("mouse → {}", hex(report));
        self.channel
            .set_feature(report)
            .map_err(|e| LinkError(e.to_string()))
    }

    /// Sends a query and returns the mouse's reply.
    pub fn query(&mut self, report: &Report) -> Result<Report, LinkError> {
        self.settle();
        self.before_send()?;
        self.set(report)?;
        self.before_read()?;
        let data = self
            .channel
            .get_feature()
            .map_err(|e| LinkError(e.to_string()))?;
        let mut reply = [0u8; PAYLOAD_LEN];
        let n = data.len().min(PAYLOAD_LEN);
        reply[..n].copy_from_slice(&data[..n]);
        tracing::debug!("mouse ← {}", hex(&reply));
        Ok(reply)
    }

    /// A query with only its command (and profile).
    pub fn ask(&mut self, command: u8, profile: Option<u8>) -> Result<Report, LinkError> {
        self.query(&hub_protocol::mouse::query(command, profile))
    }

    /// Sends reports back to back (a write may span several), then keeps
    /// the line quiet for 100 ms.
    pub fn write(&mut self, reports: &[Report]) -> Result<(), LinkError> {
        self.settle();
        for r in reports {
            self.before_send()?;
            self.set(r)?;
        }
        self.last_write = Some(Instant::now());
        Ok(())
    }

    /// Reads the device id, tried three times 500 ms apart as the original.
    pub fn device_id(&mut self) -> Result<Option<u32>, LinkError> {
        let request = frame(&[hub_protocol::mouse::cmd::GET_DEVICE_ID], &[]);
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            if let Some(id) = hub_protocol::mouse::device_id(&self.query(&request)?) {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }
}

fn hex(r: &Report) -> String {
    let end = r
        .iter()
        .rposition(|b| *b != 0)
        .map_or(8, |i| (i + 1).max(8));
    r[..end]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The mouse's event collection (MI_01, `FFFF:0001`, input reports): what
/// it changed on its own (DPI button, profile switch) and when a write is
/// being processed. Reading it sends nothing.
pub struct MouseEvents {
    channel: hub_hid::ReportChannel,
}

impl MouseEvents {
    pub fn open(dev: &DetectedDevice) -> Option<Self> {
        if !is_mouse(dev) {
            return None;
        }
        let iface = dev.device.interfaces.iter().find(|i| {
            i.usage_page == MOUSE_USAGE_PAGE
                && i.usage == crate::registry::MOUSE_EVENT_USAGE
                && i.input_len >= 2
        })?;
        hub_hid::ReportChannel::open_input(iface)
            .map(|channel| Self { channel })
            .ok()
    }

    /// The next notice, waiting up to `timeout`. `Err` when the collection
    /// is gone (mouse unplugged).
    pub fn next(
        &mut self,
        timeout: std::time::Duration,
    ) -> Result<Option<hub_protocol::mouse::Notice>, LinkError> {
        match self.channel.read_input(timeout) {
            Ok(payload) => Ok(hub_protocol::mouse::notice(&payload)),
            Err(hub_hid::ReportError::Timeout) => Ok(None),
            Err(e) => Err(LinkError(e.to_string())),
        }
    }
}
