//! Background detection: initial scan, then a rescan after every hot-plug burst.

use crate::model::{PhysicalDevice, group};
use crate::registry::{DetectedDevice, Unsupported, recognize, recognize_paired, unsupported};
use crate::telemetry::{self, AJAZZ_APP_EXECUTABLES};
use hid::{Bus, ProcessInfo};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// Waiting time after the last hot-plug notification before rescanning. A USB
/// keyboard adds or removes its collections one by one; this collapses them.
const SETTLE: Duration = Duration::from_millis(400);
/// Periodic refresh: battery and connection state change without hot-plug
/// events, and so does the original AJAZZ app starting or stopping.
const REFRESH: Duration = Duration::from_secs(15);

/// Result of one scan.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// Recognised AJAZZ devices first, then all other HID devices.
    pub devices: Vec<DetectedDevice>,
    /// HID collections present but not inspectable (e.g. held exclusively by the system).
    pub skipped: usize,
    /// Running instances of the original AJAZZ app (conflict detection).
    pub ajazz_app: Vec<ProcessInfo>,
    pub taken_at: SystemTime,
    /// Set when the scan itself failed.
    pub error: Option<String>,
}

impl Snapshot {
    pub fn recognised(&self) -> impl Iterator<Item = &DetectedDevice> {
        self.devices.iter().filter(|d| d.recognition.is_some())
    }

    /// Connected devices the user can ask support for, one per product.
    pub fn unsupported(&self) -> Vec<Unsupported<'_>> {
        let mut out: Vec<Unsupported> = Vec::new();
        for found in self.devices.iter().filter_map(|d| unsupported(&d.device)) {
            let ids = |u: &Unsupported| (u.device.vendor_id, u.device.product_id);
            if !out.iter().any(|u| ids(u) == ids(&found)) {
                out.push(found);
            }
        }
        out
    }

    /// Short description of the recognised devices, used to log changes only.
    fn summary(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .recognised()
            .filter_map(|d| {
                let r = d.recognition.as_ref()?;
                let t = d.telemetry.as_ref()?;
                let mut line = format!(
                    "{} [{}] {:04X}:{:04X} rev {:04X} ({}) health={}",
                    r.title,
                    r.connection,
                    d.device.vendor_id,
                    d.device.product_id,
                    d.device.release,
                    r.rule,
                    if t.healthy() { "ok" } else { "degraded" }
                );
                if let Some(b) = &t.bluetooth {
                    line.push_str(&format!(
                        " connected={:?} battery={:?}",
                        b.connected, b.battery_percent
                    ));
                }
                Some(line)
            })
            .collect();
        out.extend(
            self.ajazz_app
                .iter()
                .map(|p| format!("AJAZZ app running: {} pid {} {:?}", p.name, p.pid, p.path)),
        );
        out
    }
}

/// Enumerates, groups and recognises HID devices once (read-only).
pub fn scan() -> Snapshot {
    let taken_at = SystemTime::now();
    match hid::enumerate() {
        Ok(found) => {
            let mut devices: Vec<DetectedDevice> = group(found.interfaces)
                .into_iter()
                .map(|device| {
                    let recognition = recognize(&device);
                    let telemetry = recognition.as_ref().map(|r| {
                        let ble = if device.bus == Bus::BluetoothLe {
                            device
                                .interfaces
                                .first()
                                .and_then(|i| hid::ble_device_info(&i.instance_id))
                        } else {
                            None
                        };
                        telemetry::collect(&device, r, ble)
                    });
                    DetectedDevice {
                        device,
                        recognition,
                        telemetry,
                    }
                })
                .collect();
            devices.extend(paired_but_absent(&devices));
            devices.sort_by_key(|d| (d.recognition.is_none(), d.device.key.clone()));
            Snapshot {
                devices,
                skipped: found.skipped.len(),
                ajazz_app: hid::find_processes(AJAZZ_APP_EXECUTABLES),
                taken_at,
                error: None,
            }
        }
        Err(e) => Snapshot {
            devices: Vec::new(),
            skipped: 0,
            ajazz_app: hid::find_processes(AJAZZ_APP_EXECUTABLES),
            taken_at,
            error: Some(e.to_string()),
        },
    }
}

/// Known Bluetooth devices that are paired but have no HID collections right now
/// (switched off or out of range): Windows removes the collections on disconnect.
fn paired_but_absent(present: &[DetectedDevice]) -> Vec<DetectedDevice> {
    hid::paired_ble_hid_devices()
        .into_iter()
        .filter(|p| {
            !present.iter().any(|d| {
                d.telemetry
                    .as_ref()
                    .and_then(|t| t.bluetooth.as_ref())
                    .is_some_and(|b| b.instance_id == p.info.instance_id)
            })
        })
        .filter_map(|p| {
            let device = PhysicalDevice {
                key: format!("paired|{}", p.info.instance_id),
                vendor_id: p.vendor_id,
                product_id: p.product_id,
                release: p.release,
                bus: Bus::BluetoothLe,
                manufacturer: None,
                product: None,
                interfaces: Vec::new(),
            };
            let recognition = recognize_paired(&device)?;
            let mut telemetry = telemetry::collect(&device, &recognition, Some(p.info));
            telemetry.health.clear(); // nothing to check without collections
            Some(DetectedDevice {
                device,
                recognition: Some(recognition),
                telemetry: Some(telemetry),
            })
        })
        .collect()
}

enum Signal {
    Changed,
    Rescan,
    Refresh,
    Stop,
}

/// Runs detection on a background thread and reports every new [`Snapshot`].
pub struct Detector {
    signals: Sender<Signal>,
    thread: Option<JoinHandle<()>>,
    _watcher: Option<hid::HotplugWatcher>,
}

impl Detector {
    /// Starts detection. `on_update` runs on the detection thread after each scan.
    pub fn start<F>(on_update: F) -> std::io::Result<Self>
    where
        F: Fn(Snapshot) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<Signal>();
        let notify_tx = tx.clone();
        let watcher = match hid::watch(move |event| {
            tracing::trace!(?event, "HID hot-plug");
            let _ = notify_tx.send(Signal::Changed);
        }) {
            Ok(w) => Some(w),
            Err(e) => {
                tracing::warn!(error = %e, "hot-plug notifications unavailable, relying on periodic refresh");
                None
            }
        };

        let thread = std::thread::Builder::new()
            .name("device-detection".into())
            .spawn(move || {
                let mut last_summary = None;
                let mut publish = |reason: &str| {
                    let started = Instant::now();
                    let snapshot = scan();
                    let summary = snapshot.summary();
                    if last_summary.as_ref() != Some(&summary) {
                        tracing::info!(
                            reason,
                            elapsed_ms = started.elapsed().as_millis() as u64,
                            hid_devices = snapshot.devices.len(),
                            skipped = snapshot.skipped,
                            recognised = ?summary,
                            "device scan"
                        );
                        last_summary = Some(summary);
                    }
                    if let Some(error) = &snapshot.error {
                        tracing::warn!(%error, "device scan failed");
                    }
                    on_update(snapshot);
                };
                publish("start");
                loop {
                    let signal = match rx.recv_timeout(REFRESH) {
                        Ok(s) => s,
                        Err(RecvTimeoutError::Timeout) => Signal::Refresh,
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    match signal {
                        Signal::Stop => break,
                        Signal::Rescan => publish("request"),
                        Signal::Refresh => publish("refresh"),
                        Signal::Changed => {
                            // Debounce: wait until notifications stop for SETTLE.
                            loop {
                                match rx.recv_timeout(SETTLE) {
                                    Ok(Signal::Changed | Signal::Rescan | Signal::Refresh) => {
                                        continue;
                                    }
                                    Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => {
                                        return;
                                    }
                                    Err(RecvTimeoutError::Timeout) => break,
                                }
                            }
                            publish("hot-plug");
                        }
                    }
                }
            })?;

        Ok(Self {
            signals: tx,
            thread: Some(thread),
            _watcher: watcher,
        })
    }

    /// Asks for an immediate rescan.
    pub fn rescan(&self) {
        let _ = self.signals.send(Signal::Rescan);
    }
}

impl Drop for Detector {
    fn drop(&mut self) {
        let _ = self.signals.send(Signal::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
