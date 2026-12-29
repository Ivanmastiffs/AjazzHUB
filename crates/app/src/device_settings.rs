//! Device settings page (in the device bar): what the original app keeps
//! in its keyboard settings. App settings are a separate page.
//!
//! Sleep timer and key response level are sent as soon as they are chosen,
//! like the original app's lists.
//! Both travel in one block, over the cable (`ops::sleep::encode_system`)
//! and the 2.4 GHz receiver (`dongle::system`), captured 2026-12-11: both
//! are always sent together, as the original app does.

use crate::devices::cable_required_reason;
use crate::ui_kit;
use config::AppConfig;
use device::{Connection, DetectedDevice, Snapshot, write};
use eframe::egui;
use i18n::tr;
use protocol::{Operation, Timing, ops::SleepTimer};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// The original app's default level ("2 Level").
const DEFAULT_RESPONSE: u8 = 2;

pub enum Event {
    Info(String),
    Error(String),
    /// Applied to the device: save the settings and say so.
    Applied(String),
}

/// What is being sent: the values the page shows until it is done.
#[derive(Clone, Copy)]
struct Sent {
    sleep: SleepTimer,
    response: Option<u8>,
}

#[derive(Default)]
pub struct DeviceSettingsPage {
    job: Option<(Sent, Receiver<Result<(), String>>)>,
}

impl DeviceSettingsPage {
    /// Called every frame: the outcome of a write in progress.
    pub fn poll(&mut self, config: &mut AppConfig) -> Option<Event> {
        let (sent, done) = self.job.as_ref()?;
        let sent = *sent;
        let event = match done.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(Ok(())) => {
                config.applied_sleep = Some(sent.sleep);
                if sent.response.is_some() {
                    config.applied_response = sent.response;
                }
                Some(Event::Applied(
                    tr("Impostazioni applicate.", "Settings applied.").into(),
                ))
            }
            Ok(Err(e)) => Some(Event::Error(tr!(
                "Impostazioni non applicate: {e}",
                "Settings not applied: {e}"
            ))),
            Err(TryRecvError::Disconnected) => Some(Event::Error(
                tr("Impostazioni non applicate.", "Settings not applied.").into(),
            )),
        };
        self.job = None;
        event
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        config: &mut AppConfig,
    ) -> Option<Event> {
        let mut event = None;
        let title = tr("Impostazioni", "Settings");
        crate::configurator::layout::model_bar(ui, title, device::Model::Ak820Pro, snapshot);
        let cable = device_on(snapshot, Connection::UsbCable);
        let receiver = device_on(snapshot, Connection::Receiver24G);
        let busy = self.job.is_some();
        let sending = self.job.as_ref().map(|(s, _)| *s);
        let sleep = sending
            .map(|s| s.sleep)
            .or(config.applied_sleep)
            .unwrap_or(SleepTimer::Never);
        let response = sending
            .and_then(|s| s.response)
            .or(config.applied_response)
            .unwrap_or(DEFAULT_RESPONSE);
        let (mut new_sleep, mut new_response) = (sleep, response);

        ui.scope(|ui| {
            ui.set_max_width(760.0);
            // One card, sections separated by dividers.
            ui_kit::panel(ui, |ui| {
                ui_kit::section(ui, tr("Periferica", "Device"), |ui| {
                    ui_kit::setting_row(ui, tr("Sospensione", "Sleep"), "", |ui| {
                        ui.add_enabled_ui((cable.is_some() || receiver.is_some()) && !busy, |ui| {
                            ui_kit::segmented(
                                ui,
                                &mut new_sleep,
                                &[
                                    (SleepTimer::Never, tr("Mai", "Never")),
                                    (SleepTimer::OneMinute, "1 min"),
                                    (SleepTimer::FiveMinutes, "5 min"),
                                    (SleepTimer::ThirtyMinutes, "30 min"),
                                ],
                            );
                        });
                    });
                    ui_kit::setting_row(ui, tr("Risposta dei tasti", "Key response"), "", |ui| {
                        ui.add_enabled_ui((cable.is_some() || receiver.is_some()) && !busy, |ui| {
                            ui_kit::segmented(
                                ui,
                                &mut new_response,
                                &[(1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5")],
                            );
                        });
                    });
                    if cable.is_none() && receiver.is_none() {
                        ui_kit::note(ui, &cable_required_reason(snapshot));
                    }
                });
            });
        });

        if new_sleep != sleep || new_response != response {
            let job = match (cable, receiver) {
                (Some(device), _) | (None, Some(device)) => Some((
                    device,
                    Operation::SetSystem {
                        sleep: new_sleep,
                        response: new_response,
                    },
                    Sent {
                        sleep: new_sleep,
                        response: Some(new_response),
                    },
                )),
                _ => None,
            };
            if let Some((device, operation, sent)) = job {
                self.send(ui.ctx(), device.clone(), operation, sent);
                event = Some(Event::Info(
                    tr("Invio alla periferica…", "Sending to the device…").into(),
                ));
            }
        }
        event
    }

    fn send(
        &mut self,
        ctx: &egui::Context,
        device: DetectedDevice,
        operation: Operation,
        sent: Sent,
    ) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = match write::send(&device, &operation, &[], &Timing::default()) {
                Ok(report) => report.result.map_err(|e| e.to_string()),
                Err(refusal) => Err(refusal.to_string()),
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.job = Some((sent, rx));
    }
}

/// The configurable keyboard on one kind of link, if connected.
fn device_on(snapshot: Option<&Snapshot>, connection: Connection) -> Option<&DetectedDevice> {
    snapshot?.recognised().find(|device| {
        crate::devices::connection_present(device)
            && device
                .recognition
                .as_ref()
                .is_some_and(|r| r.connection == connection && r.support.configures_keyboard())
    })
}
