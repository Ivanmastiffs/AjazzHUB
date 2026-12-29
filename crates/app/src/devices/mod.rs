//! The devices: a folder per maker and, in it, one per device with its pages
//! and its photo. Their pictures are in `assets`, in folders of the same name.
//!
//! Here: device detection, the latest snapshot of connected devices.

pub mod ajazz;
pub mod elgato;
pub mod logitech;
pub mod tc_helicon;

use device::link::{self, Link, LinkWatcher};
use device::{DetectedDevice, Detector, Model, Snapshot};
use eframe::egui;
use i18n::tr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

pub struct DevicesState {
    _detector: Option<Detector>,
    updates: Receiver<Snapshot>,
    snapshot: Option<Snapshot>,
    /// One per 2.4 GHz receiver present: reads its link events.
    links: Vec<LinkWatcher>,
    ctx: egui::Context,
    /// Battery notifications allowed (the setting).
    notify: Arc<AtomicBool>,
    /// The picture of the notifications.
    icon: std::path::PathBuf,
}

/// The battery notifications, for a device looked after elsewhere.
#[derive(Clone, Default)]
pub struct Notices {
    pub on: Arc<AtomicBool>,
    pub icon: std::path::PathBuf,
}

impl DevicesState {
    /// Starts detection. Battery notifications are checked on the detection
    /// thread, so they arrive with the window hidden in the tray too.
    pub fn start(ctx: &egui::Context, data_dir: &std::path::Path, notifications: bool) -> Self {
        let (tx, rx) = channel();
        let detector_ctx = ctx.clone();
        let icon = crate::battery::register_sender(data_dir);
        let alerts = std::sync::Mutex::new(crate::battery::Alerts::default());
        let notify = Arc::new(AtomicBool::new(notifications));
        let notify_on = notify.clone();
        let picture = icon.clone();
        let detector = Detector::start(move |snapshot| {
            if notify_on.load(Ordering::Relaxed)
                && let Ok(mut alerts) = alerts.lock()
            {
                alerts.check(&snapshot, &icon);
            }
            if tx.send(snapshot).is_ok() {
                detector_ctx.request_repaint();
            }
        });
        Self {
            _detector: detector.ok(),
            updates: rx,
            snapshot: None,
            links: Vec::new(),
            ctx: ctx.clone(),
            notify,
            icon: picture,
        }
    }

    pub fn notices(&self) -> Notices {
        Notices {
            on: self.notify.clone(),
            icon: self.icon.clone(),
        }
    }

    /// Battery notifications on or off (the setting, read on the detection thread).
    pub fn set_battery_notifications(&self, on: bool) {
        self.notify.store(on, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    /// "AJAZZ AK820 Pro · USB (cavo)" for `first` or, without it, the first
    /// reachable device.
    pub fn connected_summary(&self, first: Model) -> Option<String> {
        let mut present = self
            .snapshot
            .as_ref()?
            .recognised()
            .filter(|d| connection_present(d))
            .filter_map(|d| d.recognition.as_ref())
            .collect::<Vec<_>>();
        // Of the same kind they stay in the order they were found.
        present.sort_by_key(|r| r.model != Some(first));
        let r = present.first()?;
        Some(format!("{} · {}", r.title, r.connection))
    }

    pub fn poll(&mut self) {
        let mut changed = false;
        while let Ok(snapshot) = self.updates.try_recv() {
            self.snapshot = Some(snapshot);
            changed = true;
        }
        if changed {
            self.watch_links();
        }
    }

    /// Starts reading the link events of new receivers and stops for the
    /// ones that went away. Reading only: nothing is written.
    fn watch_links(&mut self) {
        let receivers: Vec<&DetectedDevice> = self
            .snapshot
            .as_ref()
            .map(|s| {
                s.recognised()
                    .filter(|d| link::event_interface(d).is_some())
                    .collect()
            })
            .unwrap_or_default();
        self.links
            .retain(|w| receivers.iter().any(|d| d.device.key == w.key()));
        for device in receivers {
            if self.links.iter().any(|w| w.key() == device.device.key) {
                continue;
            }
            let ctx = self.ctx.clone();
            match LinkWatcher::start(device, move || ctx.request_repaint()) {
                Ok(watcher) => self.links.push(watcher),
                Err(e) => tracing::warn!(error = %e, "2.4 GHz link events unavailable"),
            }
        }
    }
}

/// Recognised and actually reachable: a paired Bluetooth keyboard that is
/// off is not, nor a receiver whose keyboard is off or asleep.
pub(crate) fn connection_present(device: &DetectedDevice) -> bool {
    let Some(recognition) = device.recognition.as_ref() else {
        return false;
    };
    match recognition.connection {
        device::Connection::Bluetooth => {}
        device::Connection::Receiver24G => {
            return link::state(&device.device.key) != Link::Lost;
        }
        _ => return true,
    }
    device
        .telemetry
        .as_ref()
        .and_then(|telemetry| telemetry.bluetooth.as_ref())
        .and_then(|bluetooth| bluetooth.connected)
        == Some(true)
}

/// The keyboard (any link): the pages that are not the mouse's.
pub(crate) fn is_keyboard(device: &DetectedDevice) -> bool {
    device
        .recognition
        .as_ref()
        .is_some_and(|r| r.model == Some(device::Model::Ak820Pro))
}

/// What a function of the device pages needs from the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Needs {
    /// A configuration channel: the cable or the 2.4 GHz receiver.
    Channel,
    /// The USB cable: the display and the real-time lighting (the original
    /// app has neither through the receiver, 2026-12-19).
    Cable,
}

/// Why a function cannot be used with the connection the device has now,
/// so the page shows it greyed out instead of hiding it. `None` when it can,
/// and when no device is connected (the pages say so themselves).
/// The cable wins when the receiver is plugged in too.
pub(crate) fn unavailable(snapshot: Option<&Snapshot>, needs: Needs) -> Option<&'static str> {
    use device::Connection;
    let links: Vec<Connection> = snapshot?
        .recognised()
        .filter(|d| connection_present(d) && is_keyboard(d))
        .filter_map(|d| d.recognition.as_ref().map(|r| r.connection))
        .collect();
    if links.contains(&Connection::UsbCable) {
        None
    } else if links.contains(&Connection::Receiver24G) {
        (needs == Needs::Cable).then_some(device::write::dongle_limit())
    } else if links.contains(&Connection::Bluetooth) {
        Some(tr(
            "Non disponibile in Bluetooth.",
            "Not available over Bluetooth.",
        ))
    } else {
        None
    }
}

/// Why changes cannot be sent right now, given how the keyboard is
/// connected. Writes go through the vendor command channel, which only the
/// USB cable exposes in a verified form:
/// - Bluetooth: the keyboard exposes no configuration channel at all
///   (verified in the phase 1 audit);
/// - 2.4 GHz receiver: lighting, per-key colours, clock, keys and macros go
///   through it; the display, real-time lighting and sleep need the cable.
pub(crate) fn cable_required_reason(snapshot: Option<&Snapshot>) -> String {
    let connections: Vec<device::Connection> = snapshot
        .map(|s| {
            s.recognised()
                .filter(|d| connection_present(d) && is_keyboard(d))
                .filter_map(|d| d.recognition.as_ref().map(|r| r.connection))
                .collect()
        })
        .unwrap_or_default();
    if connections.contains(&device::Connection::Bluetooth) {
        tr(
            "Non disponibile in Bluetooth.",
            "Not available over Bluetooth.",
        )
        .into()
    } else if connections.contains(&device::Connection::Receiver24G) {
        device::write::dongle_limit().into()
    } else {
        tr("Periferica non collegata.", "Device not connected.").into()
    }
}
