//! Clock sync, always on: the PC's time goes to the keyboard when the app
//! starts and whenever the keyboard connects.
//!
//! Through the 2.4 GHz receiver the keyboard may be off or asleep while the
//! receiver is plugged in. The receiver's link events (`hub_device::link`)
//! take the device out of the connected ones while the keyboard is lost and
//! bring it back when it links again, which syncs the clock again. A failed
//! attempt is retried every [`RETRY`]; the first acknowledgement ends it
//! until the device disconnects.

use hub_device::{Connection, DetectedDevice, Snapshot, write};
use hub_i18n::tr;
use hub_protocol::{Operation, Timing, ops::ClockTime};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

/// Pause between two attempts on the same device.
pub const RETRY: Duration = Duration::from_secs(15);

#[derive(Default)]
pub struct ClockSync {
    /// Devices whose clock was acknowledged since they connected.
    synced: HashSet<String>,
    /// Earliest next attempt of a device whose last attempt failed.
    retry_at: HashMap<String, Instant>,
    /// Failed attempts in a row, to log the first one only as a warning.
    failures: HashMap<String, u32>,
    job: Option<(String, Receiver<Result<(), String>>)>,
}

impl ClockSync {
    /// Called every frame. Returns a message when a keyboard's clock was set.
    pub fn poll(
        &mut self,
        ctx: &eframe::egui::Context,
        snapshot: Option<&Snapshot>,
    ) -> Option<String> {
        let mut message = None;
        if let Some((key, done)) = &self.job {
            let key = key.clone();
            match done.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Ok(Ok(())) => {
                    tracing::info!(device = %key, "clock synchronised");
                    self.failures.remove(&key);
                    self.retry_at.remove(&key);
                    self.synced.insert(key.clone());
                    message = Some(sync_message(snapshot, &key));
                }
                Ok(Err(e)) => {
                    let n = self.failures.entry(key.clone()).or_default();
                    *n += 1;
                    if *n == 1 {
                        tracing::warn!(device = %key, error = %e, "clock sync failed, retrying every 15 s");
                    } else {
                        tracing::debug!(device = %key, attempt = *n, error = %e, "clock sync failed");
                    }
                    self.retry_at.insert(key, Instant::now() + RETRY);
                }
                Err(TryRecvError::Disconnected) => {
                    self.retry_at.insert(key, Instant::now() + RETRY);
                }
            }
            self.job = None;
        }

        let Some(snapshot) = snapshot else {
            return message;
        };
        let targets = targets(snapshot);
        // A device that went away is synced again when it comes back.
        let present: HashSet<&str> = targets.iter().map(|d| d.device.key.as_str()).collect();
        self.synced.retain(|k| present.contains(k.as_str()));
        self.retry_at.retain(|k, _| present.contains(k.as_str()));
        self.failures.retain(|k, _| present.contains(k.as_str()));
        if write::streaming() {
            return message;
        }

        let now = Instant::now();
        let pending = targets
            .iter()
            .filter(|d| !self.synced.contains(&d.device.key));
        let mut earliest: Option<Instant> = None;
        for device in pending {
            match self.retry_at.get(&device.device.key) {
                Some(at) if *at > now => {
                    earliest = Some(earliest.map_or(*at, |e| e.min(*at)));
                }
                _ => {
                    self.start(ctx, device);
                    return message;
                }
            }
        }
        if let Some(at) = earliest {
            ctx.request_repaint_after(at - now);
        }
        message
    }

    fn start(&mut self, ctx: &eframe::egui::Context, device: &DetectedDevice) {
        let device = device.clone();
        let key = device.device.key.clone();
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = match now() {
                None => {
                    Err(tr("ora locale non disponibile", "local time not available").to_owned())
                }
                Some(time) => {
                    match write::send(
                        &device,
                        &Operation::SyncClock(time),
                        &[],
                        &Timing::default(),
                    ) {
                        Ok(report) => report.result.map_err(|e| e.to_string()),
                        Err(refusal) => Err(refusal.to_string()),
                    }
                }
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.job = Some((key, rx));
    }
}

fn now() -> Option<ClockTime> {
    let t = hub_device::local_time()?;
    Some(ClockTime {
        year: t.year,
        month: t.month,
        day: t.day,
        hour: t.hour,
        minute: t.minute,
        second: t.second,
    })
}

/// Connected keyboards AJAZZ HUB can configure. When the cable is connected
/// the receiver is left alone: it is the same keyboard, and the cable carries
/// everything.
fn targets(snapshot: &Snapshot) -> Vec<&DetectedDevice> {
    let configurable: Vec<&DetectedDevice> = snapshot
        .recognised()
        .filter(|d| crate::devices::connection_present(d))
        .filter(|d| {
            d.recognition
                .as_ref()
                .is_some_and(|r| r.support.configures_keyboard())
        })
        .collect();
    prefer_cable(configurable, |d| {
        d.recognition.as_ref().map(|r| r.connection)
    })
}

fn prefer_cable<T>(mut items: Vec<T>, connection: impl Fn(&T) -> Option<Connection>) -> Vec<T> {
    if items
        .iter()
        .any(|i| connection(i) == Some(Connection::UsbCable))
    {
        items.retain(|i| connection(i) == Some(Connection::UsbCable));
    }
    items
}

fn sync_message(snapshot: Option<&Snapshot>, key: &str) -> String {
    snapshot
        .and_then(|s| s.recognised().find(|d| d.device.key == key))
        .and_then(|d| d.recognition.as_ref())
        .map_or_else(
            || tr("Ora sincronizzata con il PC", "Time synced with the PC").to_owned(),
            |r| {
                tr!(
                    "{}: ora sincronizzata con il PC ({})",
                    "{}: time synced with the PC ({})",
                    r.title,
                    r.connection
                )
            },
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cable_wins_over_the_receiver() {
        let both = vec![
            ("receiver", Connection::Receiver24G),
            ("cable", Connection::UsbCable),
        ];
        let picked = prefer_cable(both, |(_, c)| Some(*c));
        assert_eq!(picked, [("cable", Connection::UsbCable)]);
        let receiver_only = vec![("receiver", Connection::Receiver24G)];
        assert_eq!(
            prefer_cable(receiver_only.clone(), |(_, c)| Some(*c)),
            receiver_only
        );
    }
}
