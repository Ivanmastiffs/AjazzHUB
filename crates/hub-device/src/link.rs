//! Whether the keyboard is linked to its 2.4 GHz receiver.
//!
//! The receiver stays plugged in while the keyboard is off or asleep. Its
//! event collection (MI_02 COL05, `0xFFFF/0x0001`, 4-byte input reports)
//! says when the link changes (docs/captures/2026-12-10-original-app-24g-link-battery.txt):
//! - `05 A6 FF 01`: keyboard linked (seen when it was switched back on);
//! - `05 A6 FE 02`: keyboard lost (seen when it was switched off).
//!
//! [strong hypothesis: the events matched the user's actions one by one.]
//!
//! There is no event until the link changes, so the state starts
//! [`Link::Unknown`]; a command the receiver acknowledges also proves the
//! keyboard is linked ([`note`]).
//!
//! Only reads: nothing is ever written on the event collection.
//!
//! The mouse's receiver has no such events: the mouse worker asks its
//! status every 2 s and records it here too, with the battery
//! ([`note_battery`]).

use crate::registry::{Connection, DetectedDevice};
use hub_hid::{HidInterface, ReportChannel, ReportError};
use hub_i18n::tr;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    /// No event or acknowledgement yet.
    #[default]
    Unknown,
    Linked,
    /// Keyboard off, asleep or out of range.
    Lost,
}

/// Usage page and usage of the event collection.
const EVENT_USAGE_PAGE: u16 = 0xFFFF;
const EVENT_USAGE: u16 = 0x0001;
/// How often the reading thread checks whether it must stop.
const READ_SLICE: Duration = Duration::from_millis(500);

/// Link state of each receiver, by [`crate::PhysicalDevice::key`].
static STATES: Mutex<Option<HashMap<String, Link>>> = Mutex::new(None);

fn with_states<R>(f: impl FnOnce(&mut HashMap<String, Link>) -> R) -> R {
    let mut guard = STATES.lock().unwrap_or_else(|p| p.into_inner());
    f(guard.get_or_insert_with(HashMap::new))
}

/// Battery of the device behind each receiver that reports it (the mouse).
static BATTERIES: Mutex<Option<HashMap<String, u8>>> = Mutex::new(None);

/// Records the battery level the receiver reported.
pub fn note_battery(device_key: &str, percent: u8) {
    let mut guard = BATTERIES.lock().unwrap_or_else(|p| p.into_inner());
    guard
        .get_or_insert_with(HashMap::new)
        .insert(device_key.to_owned(), percent);
}

/// Battery level last reported through a receiver.
pub fn battery(device_key: &str) -> Option<u8> {
    let guard = BATTERIES.lock().unwrap_or_else(|p| p.into_inner());
    guard.as_ref()?.get(device_key).copied()
}

/// Current link state of a receiver.
pub fn state(device_key: &str) -> Link {
    with_states(|s| s.get(device_key).copied().unwrap_or_default())
}

/// Records evidence about the link (an event, or a command acknowledged).
pub fn note(device_key: &str, link: Link) {
    let changed = with_states(|s| s.insert(device_key.to_owned(), link) != Some(link));
    if changed {
        tracing::info!(device = device_key, ?link, "2.4 GHz link");
    }
}

/// The link carried by one event report (payload after the report ID `05`).
pub fn parse_event(payload: &[u8]) -> Option<Link> {
    match payload {
        [0xA6, 0xFF, 0x01, ..] => Some(Link::Linked),
        [0xA6, 0xFE, 0x02, ..] => Some(Link::Lost),
        _ => None,
    }
}

/// The event collection of a 2.4 GHz receiver.
pub fn event_interface(dev: &DetectedDevice) -> Option<&HidInterface> {
    // The keyboard's receiver only: the mouse's has other events there.
    let receiver = dev.recognition.as_ref().is_some_and(|r| {
        r.connection == Connection::Receiver24G
            && r.support
                != (crate::Support::Configurable {
                    family: crate::ProtocolFamily::Pan1080Mouse,
                })
    });
    if !receiver {
        return None;
    }
    dev.device
        .interfaces
        .iter()
        .find(|i| i.usage_page == EVENT_USAGE_PAGE && i.usage == EVENT_USAGE && i.input_len >= 4)
}

/// Reads the event collection of one receiver on its own thread until
/// dropped or the receiver goes away.
pub struct LinkWatcher {
    key: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LinkWatcher {
    /// `on_change` runs on the reading thread after each link event.
    pub fn start(
        dev: &DetectedDevice,
        on_change: impl Fn() + Send + 'static,
    ) -> Result<Self, String> {
        let iface = event_interface(dev).ok_or(tr(
            "canale eventi del ricevitore non trovato",
            "receiver event channel not found",
        ))?;
        let mut channel = ReportChannel::open_input(iface).map_err(|e| {
            tr!(
                "apertura del canale eventi: {e}",
                "opening the event channel: {e}"
            )
        })?;
        let key = dev.device.key.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let key = key.clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match channel.read_input(READ_SLICE) {
                        Ok(payload) => {
                            if let Some(link) = parse_event(&payload) {
                                note(&key, link);
                                on_change();
                            } else {
                                tracing::info!(device = %key, ?payload, "unknown receiver event");
                            }
                        }
                        Err(ReportError::Timeout) => {}
                        Err(e) => {
                            tracing::debug!(device = %key, error = %e, "receiver event channel closed");
                            break;
                        }
                    }
                }
            })
        };
        tracing::info!(device = %key, "watching the 2.4 GHz link");
        Ok(Self {
            key,
            stop,
            thread: Some(thread),
        })
    }

    pub fn key(&self) -> &str {
        &self.key
    }
}

impl Drop for LinkWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        with_states(|s| s.remove(&self.key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_events() {
        assert_eq!(parse_event(&[0xA6, 0xFF, 0x01]), Some(Link::Linked));
        assert_eq!(parse_event(&[0xA6, 0xFE, 0x02]), Some(Link::Lost));
        assert_eq!(parse_event(&[0xA6, 0x01, 0x00]), None);
        assert_eq!(parse_event(&[]), None);
    }

    #[test]
    fn notes_are_kept_per_device() {
        note("test-a", Link::Lost);
        note("test-b", Link::Linked);
        assert_eq!(state("test-a"), Link::Lost);
        assert_eq!(state("test-b"), Link::Linked);
        assert_eq!(state("test-c"), Link::Unknown);
    }
}
