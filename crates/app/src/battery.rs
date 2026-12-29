//! Battery state of the connected devices and the Windows notification when
//! one is running low.
//!
//! What we know [VERIFICATO]: over Bluetooth Windows gives the level only
//! (GATT 0x180F), no charging flag. Over the cable the device is powered;
//! the original app shows a charging icon then (`icon_charge.png`), and the
//! battery command answers only "wired / charging" [FONTE ESTERNA]. So the
//! states are: on the cable = charging; otherwise from the percentage.

use crate::devices::connection_present;
use crate::launcher;
use crate::theme::palette;
use device::{Connection, Model, Snapshot};
use eframe::egui;
use i18n::tr;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// At or below: low (orange, first notification).
pub const LOW: u8 = 20;
/// At or below: almost empty (red, second notification).
pub const CRITICAL: u8 = 10;
/// Above this the alerts are armed again (no repeats around 20 %).
const REARM: u8 = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// On the cable.
    Charging,
    /// 100 %.
    Full,
    Good(u8),
    Low(u8),
    Critical(u8),
}

impl State {
    pub fn new(on_cable: bool, percent: Option<u8>) -> Option<Self> {
        if on_cable {
            return Some(State::Charging);
        }
        let p = percent?.min(100);
        Some(match p {
            100 => State::Full,
            p if p <= CRITICAL => State::Critical(p),
            p if p <= LOW => State::Low(p),
            p => State::Good(p),
        })
    }

    /// Fill level for the battery icon (full while charging).
    pub fn level(self) -> u8 {
        match self {
            State::Charging | State::Full => 100,
            State::Good(p) | State::Low(p) | State::Critical(p) => p,
        }
    }

    /// Short text next to the icon.
    pub fn label(self) -> String {
        match self {
            State::Charging => tr("In carica", "Charging").into(),
            State::Full => tr("Carica", "Charged").into(),
            State::Good(p) => format!("{p}%"),
            State::Low(p) => tr!("{p}% · Bassa", "{p}% · Low"),
            State::Critical(p) => tr!("{p}% · Da ricaricare", "{p}% · Needs charging"),
        }
    }
}

/// One device's battery, grouped by product as on the home screen.
fn states(snapshot: &Snapshot) -> Vec<(String, State)> {
    let mut by_title: Vec<(String, bool, Option<u8>)> = Vec::new();
    for device in snapshot.recognised().filter(|d| connection_present(d)) {
        let Some(r) = device.recognition.as_ref() else {
            continue;
        };
        // There is none in it.
        if r.model.is_some_and(Model::wired_only) {
            continue;
        }
        let cable = r.connection == Connection::UsbCable;
        let percent = device
            .telemetry
            .as_ref()
            .and_then(|t| t.bluetooth.as_ref())
            .and_then(|b| b.battery_percent)
            // The mouse's receiver reports it in its status.
            .or_else(|| {
                (r.connection == Connection::Receiver24G)
                    .then(|| device::link::battery(&device.device.key))
                    .flatten()
            });
        match by_title.iter_mut().find(|(t, _, _)| *t == r.title) {
            Some((_, c, p)) => {
                *c |= cable;
                *p = p.or(percent);
            }
            None => by_title.push((r.title.clone(), cable, percent)),
        }
    }
    by_title
        .into_iter()
        .filter_map(|(t, c, p)| State::new(c, p).map(|s| (t, s)))
        .collect()
}

/// The battery of a connected device, if it has one and tells.
pub fn of(snapshot: &Snapshot, model: Model) -> Option<State> {
    let all = states(snapshot).into_iter();
    all.filter(|(title, _)| title == model.name())
        .map(|(_, state)| state)
        .next()
}

/// The battery next to the name of its device, as on the home screen;
/// `green`: it is on charge or full.
pub fn tag(ui: &mut egui::Ui, state: State, label: String, green: bool) {
    const SIGN: egui::Vec2 = egui::vec2(22.0, 11.0);
    let p = palette(ui);
    let (fill, ink) = match state {
        _ if green => (p.success, p.text_secondary),
        State::Critical(_) => (p.error, p.error),
        State::Low(_) => (p.warning, p.warning),
        _ => (p.text_secondary, p.text_secondary),
    };
    let outline = if green { fill } else { p.text_secondary };
    egui::Frame::new()
        .fill(p.raised)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (body, _) = ui.allocate_exact_size(SIGN, egui::Sense::hover());
                launcher::paint_battery(ui.painter(), body, state.level(), outline, fill);
                if state == State::Charging {
                    launcher::paint_bolt(ui.painter(), body, p.raised);
                }
                ui.label(egui::RichText::new(label).small().color(ink));
            });
        });
}

/// How far down a device has already been notified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Notified {
    Low,
    Critical,
}

/// Decides when to notify: once at 20 %, once more at 10 %, armed again
/// after charging or above 25 %.
#[derive(Default)]
pub struct Alerts {
    notified: HashMap<String, Notified>,
}

impl Alerts {
    /// Notifications due for this snapshot: (device, title, message).
    fn due(&mut self, devices: &[(String, State)]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (name, state) in devices {
            let wanted = match state {
                State::Critical(_) => Some(Notified::Critical),
                State::Low(_) => Some(Notified::Low),
                _ => None,
            };
            let rearm = match state {
                State::Charging | State::Full => true,
                State::Good(p) => *p > REARM,
                _ => false,
            };
            if rearm {
                self.notified.remove(name);
            }
            let Some(wanted) = wanted else { continue };
            if self.notified.get(name).is_some_and(|n| *n >= wanted) {
                continue;
            }
            self.notified.insert(name.clone(), wanted);
            let p = state.level();
            let message = match wanted {
                Notified::Low => tr!(
                    "Batteria al {p}%. Mettila in carica appena puoi.",
                    "Battery at {p}%. Charge it when you can."
                ),
                Notified::Critical => tr!(
                    "Batteria al {p}%. Mettila in carica ora.",
                    "Battery at {p}%. Charge it now."
                ),
            };
            out.push((name.clone(), message));
        }
        out
    }

    /// Checks a new snapshot and shows the notifications due.
    pub fn check(&mut self, snapshot: &Snapshot, icon: &Path) {
        self.show(&states(snapshot), icon);
    }

    /// The same for devices known otherwise.
    pub fn show(&mut self, devices: &[(String, State)], icon: &Path) {
        for (title, message) in self.due(devices) {
            tracing::info!(%title, %message, "battery notification");
            let toast = tauri_winrt_notification::Toast::new(common::APP_ID)
                .title(&title)
                .text1(&message)
                .icon(
                    icon,
                    tauri_winrt_notification::IconCrop::Square,
                    common::APP_NAME,
                );
            if let Err(e) = toast.show() {
                tracing::warn!(error = %e, "battery notification not shown");
            }
        }
    }
}

/// No console window flashing when `reg.exe` runs.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The app's icon in the data folder, for the notifications.
pub const NOTIFICATION_ICON: &str = "notification-icon-cygnus.png";

/// Lets Windows show "Cygnus" and its icon as the sender of the
/// notifications: the app's icon as a PNG in the data folder, and one key
/// for the current user (approved by the user 2026-12-17; the uninstaller
/// removes it). Returns the icon path.
pub fn register_sender(data_dir: &Path) -> PathBuf {
    let icon = data_dir.join(NOTIFICATION_ICON);
    if !icon.exists() {
        // The one with the logo from before the app was called Cygnus.
        let _ = std::fs::remove_file(data_dir.join("notification-icon.png"));
        let _ = std::fs::create_dir_all(data_dir);
        let size = 96;
        if let Some(img) = image::RgbaImage::from_raw(size, size, crate::brand::app_icon_rgba(size))
            && let Err(e) = img.save(&icon)
        {
            tracing::warn!(error = %e, "notification icon not saved");
        }
    }
    let key = format!(r"HKCU\Software\Classes\AppUserModelId\{}", common::APP_ID);
    let icon_text = icon.display().to_string();
    for (name, value) in [
        ("DisplayName", common::APP_NAME),
        ("IconUri", icon_text.as_str()),
    ] {
        let ok = Command::new("reg")
            .args(["add", &key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            tracing::warn!(name, "notification sender not registered");
        }
    }
    icon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_from_cable_and_percentage() {
        assert_eq!(State::new(true, Some(40)), Some(State::Charging));
        assert_eq!(State::new(false, Some(100)), Some(State::Full));
        assert_eq!(State::new(false, Some(21)), Some(State::Good(21)));
        assert_eq!(State::new(false, Some(20)), Some(State::Low(20)));
        assert_eq!(State::new(false, Some(10)), Some(State::Critical(10)));
        assert_eq!(State::new(false, None), None);
        assert_eq!(State::Low(18).label(), "18% · Bassa");
    }

    /// Shows a real notification: `cargo test -p app -- --ignored sample`.
    #[test]
    #[ignore]
    fn sample_notification() {
        let dir = common::AppPaths::standard().unwrap().data_dir;
        let icon = register_sender(&dir);
        let mut a = Alerts::default();
        for (title, message) in a.due(&[("AJAZZ AK820 Pro".to_owned(), State::Low(18))]) {
            tauri_winrt_notification::Toast::new(common::APP_ID)
                .title(&title)
                .text1(&message)
                .icon(&icon, tauri_winrt_notification::IconCrop::Square, "")
                .show()
                .unwrap();
        }
    }

    #[test]
    fn notifies_once_at_20_once_at_10_then_after_charging() {
        let mut a = Alerts::default();
        let at = |s| vec![("AK820".to_owned(), s)];
        assert!(a.due(&at(State::Good(50))).is_empty());
        assert_eq!(a.due(&at(State::Low(20))).len(), 1);
        assert!(a.due(&at(State::Low(19))).is_empty());
        assert!(a.due(&at(State::Good(22))).is_empty());
        assert!(a.due(&at(State::Low(20))).is_empty());
        let critical = a.due(&at(State::Critical(9)));
        assert_eq!(critical[0].1, "Batteria al 9%. Mettila in carica ora.");
        assert!(a.due(&at(State::Critical(5))).is_empty());
        assert!(a.due(&at(State::Charging)).is_empty());
        assert_eq!(a.due(&at(State::Low(20))).len(), 1);
    }
}
