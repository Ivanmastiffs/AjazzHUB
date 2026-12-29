//! The AJ179 PRO mouse: its pages (Configuratore, Puntatore, Macro,
//! Impostazioni) and the state they share.
//!
//! - `link`    — the worker thread, the only code that talks to the mouse;
//! - `actions` — names and editor of what a button does;
//! - `pages`   — the four pages;
//! - `photo`   — its photos and where each button is on them;
//! - `share`   — a profile as a file.
//!
//! Options and DPI levels are sent as soon as they change, buttons with
//! Applica. The mouse cannot give its macros back, so the macro library lives
//! here (`mouse.json`), with the slot each macro was written to.

mod actions;
mod link;
mod pages;
pub mod photo;
mod profiles;
mod share;

use crate::macro_page::{self, Library};
use config::{MouseMacros, MouseStore, WrittenMacro};
use device::Snapshot;
use eframe::egui;
use i18n::tr;
use link::{Command, Reply, State, Worker};
use protocol::mouse::{self as proto, Action, Button, DpiTable, Options, Report};
use protocol::ops::MacroSet;
use std::time::{Duration, Instant};

pub use pages::Page;

pub enum Event {
    Info(String),
    Error(String),
}

/// Retry after a failed start (original app running, mouse busy).
const RETRY: Duration = Duration::from_secs(3);

pub struct Mouse {
    ctx: egui::Context,
    worker: Option<Worker>,
    state: Option<State>,
    /// Why the mouse cannot be configured now.
    problem: Option<String>,
    retry_at: Option<Instant>,
    /// Commands sent and not finished.
    in_flight: usize,
    /// Macros each command in flight writes, recorded once it is done.
    awaiting: std::collections::VecDeque<Vec<WrittenMacro>>,
    /// A factory reset is running: the pages are locked until the mouse is read again.
    resetting: bool,
    store: Option<MouseStore>,
    library: MouseMacros,
    /// The library as last saved.
    saved: MouseMacros,
    pages: pages::Pages,
}

impl Mouse {
    pub fn new(ctx: &egui::Context, store: Option<MouseStore>) -> Self {
        let library = store
            .as_ref()
            .and_then(|s| match s.load() {
                Ok(l) => Some(l),
                Err(e) => {
                    tracing::warn!(error = %e, "mouse macro library");
                    None
                }
            })
            .unwrap_or_default();
        Self {
            ctx: ctx.clone(),
            worker: None,
            state: None,
            problem: None,
            retry_at: None,
            in_flight: 0,
            awaiting: Default::default(),
            resetting: false,
            store,
            saved: library.clone(),
            library,
            pages: pages::Pages::default(),
        }
    }

    /// Follows the device list: starts the worker for a connected mouse,
    /// drops it when the mouse leaves; turns replies into state.
    pub fn poll(&mut self, snapshot: Option<&Snapshot>) -> Option<Event> {
        let device = find(snapshot);
        match (device, &self.worker) {
            (None, _) => {
                self.worker = None;
                self.state = None;
                self.problem = None;
                self.in_flight = 0;
                self.awaiting.clear();
                self.resetting = false;
            }
            (Some(dev), Some(w)) if w.key != dev.device.key => {
                self.worker = None;
                self.state = None;
                self.in_flight = 0;
                self.awaiting.clear();
                self.resetting = false;
            }
            (Some(dev), None) => {
                if self.retry_at.is_none_or(|t| Instant::now() >= t) {
                    self.retry_at = None;
                    self.worker = Some(Worker::start(dev.clone(), self.ctx.clone()));
                } else {
                    self.ctx.request_repaint_after(RETRY);
                }
            }
            _ => {}
        }
        self.save_library();

        let mut event = None;
        let mut lost = false;
        let mut confirmed = Vec::new();
        if let Some(w) = &self.worker {
            while let Ok(reply) = w.rx.try_recv() {
                match reply {
                    Reply::Loaded(s) => {
                        self.state = Some(*s);
                        self.problem = None;
                        self.resetting = false;
                    }
                    Reply::Options(o) => {
                        if let Some(s) = &mut self.state {
                            s.options = o;
                        }
                    }
                    Reply::Dpi(d) => {
                        if let Some(s) = &mut self.state {
                            s.dpi = d;
                        }
                    }
                    Reply::Keys(p, k) => {
                        if let Some(s) = &mut self.state
                            && let Some(slot) = s.profiles.get_mut(usize::from(p))
                        {
                            *slot = k;
                        }
                    }
                    Reply::Done(result) => {
                        self.in_flight = self.in_flight.saturating_sub(1);
                        let written = self.awaiting.pop_front().unwrap_or_default();
                        if result.is_ok() {
                            confirmed.extend(written);
                        }
                        event = Some(match result {
                            Ok(()) if self.in_flight == 0 => Event::Info(
                                tr("Applicato alla periferica.", "Applied to the device.").into(),
                            ),
                            Ok(()) => continue,
                            Err(e) => Event::Error(tr!("Non applicato: {e}", "Not applied: {e}")),
                        });
                    }
                    Reply::Offline => {
                        self.state = None;
                        self.in_flight = 0;
                        self.awaiting.clear();
                        self.resetting = false;
                        self.problem = Some(
                            tr(
                                "periferica spenta o fuori portata",
                                "device off or out of range",
                            )
                            .into(),
                        );
                    }
                    Reply::Failed(e) => {
                        self.problem = Some(e);
                        lost = true;
                    }
                }
            }
        }
        for w in confirmed {
            self.record_written(w.slot, w.repeat, w.events);
        }
        if lost {
            self.worker = None;
            self.state = None;
            self.in_flight = 0;
            self.awaiting.clear();
            self.resetting = false;
            self.retry_at = Some(Instant::now() + RETRY);
            self.ctx.request_repaint_after(RETRY);
        }
        event
    }

    /// The connected mouse's firmware and its number on the manufacturer's
    /// server, once it has been read.
    pub fn firmware(&self) -> Option<(u16, u32)> {
        let state = self.state.as_ref()?;
        Some((state.firmware, state.variant.id))
    }

    /// Why the pages cannot be used: not on the cable, or the link is down.
    pub fn blocked(&self, snapshot: Option<&Snapshot>) -> Option<String> {
        if find(snapshot).is_none() {
            return Some(
                tr(
                    "Collega la periferica con il cavo USB o con il ricevitore 2.4 GHz per configurarla.",
                    "Connect the device with the USB cable or the 2.4 GHz receiver to configure it.",
                )
                .into(),
            );
        }
        if self.resetting {
            return Some(tr("Ripristino in corso…", "Restoring…").into());
        }
        if self.state.is_some() {
            return None;
        }
        Some(match &self.problem {
            Some(p) => capitalise(p),
            None => tr("Lettura della periferica…", "Reading the device…").into(),
        })
    }

    pub fn busy(&self) -> bool {
        self.in_flight > 0
    }

    fn send(&mut self, command: Command) -> bool {
        self.send_writing(command, Vec::new())
    }

    /// Sends `command`; `written` is recorded once the device took it.
    fn send_writing(&mut self, command: Command, written: Vec<WrittenMacro>) -> bool {
        let sent = self.worker.as_ref().is_some_and(|w| w.send(command));
        if sent {
            self.in_flight += 1;
            self.awaiting.push_back(written);
        }
        sent
    }

    fn set_options(&mut self, options: Options) {
        if let Some(s) = &mut self.state
            && s.options != options
        {
            s.options = options;
            self.send(Command::Options(options));
        }
    }

    fn set_dpi(&mut self, table: DpiTable) {
        if let Some(s) = &mut self.state
            && s.dpi != table
        {
            let profile = s.options.profile();
            s.dpi = table.clone();
            self.send(Command::Dpi(profile, table));
        }
    }

    fn switch_profile(&mut self, profile: u8) {
        if let Some(s) = &mut self.state
            && s.options.profile() != profile
        {
            let mut o = s.options;
            o.set_profile(profile);
            // At once, so a write that follows carries the new profile.
            s.options = o;
            self.send(Command::Profile(o));
        }
    }

    fn factory_reset(&mut self) {
        self.resetting = self.send(Command::FactoryReset);
    }

    /// Writes `action` to `button` of the active profile; a macro goes
    /// first, with `repeat`.
    fn set_key(&mut self, button: Button, action: Action, repeat: u16) -> Result<(), String> {
        let Some(s) = &self.state else {
            return Err(tr("periferica non pronta", "device not ready").into());
        };
        self.set_key_on(s.options.profile(), button, action, repeat)
    }

    fn set_key_on(
        &mut self,
        profile: u8,
        button: Button,
        action: Action,
        repeat: u16,
    ) -> Result<(), String> {
        let mut macro_reports = Vec::new();
        let mut written = Vec::new();
        if let Action::Macro { slot, .. } = action {
            let index = self
                .library
                .slots
                .iter()
                .position(|s| *s == slot)
                .ok_or_else(|| tr("macro non trovata", "macro not found").to_owned())?;
            let events = self.library.macros.macros[index].events.clone();
            macro_reports = macro_packets(slot, repeat, &events)?;
            written.push(WrittenMacro {
                slot,
                repeat,
                events,
            });
        }
        self.send_writing(
            Command::Key {
                profile,
                button,
                action,
                macro_reports,
            },
            written,
        );
        Ok(())
    }

    fn record_written(&mut self, slot: u8, repeat: u16, events: Vec<protocol::ops::MacroEvent>) {
        self.library.written.retain(|w| w.slot != slot);
        self.library.written.push(WrittenMacro {
            slot,
            repeat,
            events,
        });
    }

    /// Repeat count last written with the macro in `slot`.
    fn repeat_of(&self, slot: u8) -> u16 {
        self.library
            .written
            .iter()
            .find(|w| w.slot == slot)
            .map_or(1, |w| w.repeat)
    }

    /// Every macro has a slot; a new one takes the lowest that no macro
    /// of the library uses and no button of any profile plays.
    fn sync_slots(&mut self) {
        let n = self.library.macros.macros.len();
        self.library.slots.truncate(n);
        while self.library.slots.len() < n {
            let free = (0..proto::MACRO_SLOTS)
                .find(|s| !self.library.slots.contains(s) && self.buttons_with_macro(*s).is_empty())
                .or_else(|| (0..proto::MACRO_SLOTS).find(|s| !self.library.slots.contains(s)))
                .unwrap_or(0);
            self.library.slots.push(free);
        }
    }

    fn save_library(&mut self) {
        self.sync_slots();
        if self.library == self.saved {
            return;
        }
        if let Some(store) = &self.store
            && let Err(e) = store.save(&self.library)
        {
            tracing::warn!(error = %e, "mouse macro library");
        }
        self.saved = self.library.clone();
    }

    /// Buttons, on any onboard profile, that play the macro in `slot`.
    fn buttons_with_macro(&self, slot: u8) -> Vec<(u8, Button)> {
        let Some(s) = &self.state else {
            return Vec::new();
        };
        (0..proto::PROFILES)
            .flat_map(|p| Button::ALL.into_iter().map(move |b| (p, b)))
            .filter(|(p, b)| {
                let keys = &s.profiles[usize::from(*p)];
                matches!(proto::action_of(keys, *b), Action::Macro { slot: m, .. } if m == slot)
            })
            .collect()
    }

    /// Bound macros whose steps changed since they were written.
    fn stale_macros(&self) -> Vec<(u8, u16, Vec<protocol::ops::MacroEvent>)> {
        self.library
            .macros
            .macros
            .iter()
            .zip(&self.library.slots)
            .filter(|(_, slot)| !self.buttons_with_macro(**slot).is_empty())
            .filter_map(|(m, slot)| {
                let w = self.library.written.iter().find(|w| w.slot == *slot)?;
                (w.events != m.events).then(|| (*slot, w.repeat, m.events.clone()))
            })
            .collect()
    }

    // ---------------------------------------------------------------- pages

    pub fn page_ui(
        &mut self,
        ui: &mut egui::Ui,
        page: Page,
        snapshot: Option<&Snapshot>,
    ) -> Option<Event> {
        let mut pages = std::mem::take(&mut self.pages);
        let event = pages.ui(ui, page, self, snapshot);
        self.pages = pages;
        event
    }

    /// Where the configurator drew the photo last frame.
    pub fn photo_rect(&self) -> Option<egui::Rect> {
        self.pages.photo_rect
    }

    pub fn set_hide_photo(&mut self, hide: bool) {
        self.pages.hide_photo = hide;
    }

    pub fn set_panel_slide(&mut self, slide: f32) {
        self.pages.panel_slide = slide;
    }
}

/// The macro's `0x16` reports with `repeat`.
fn macro_packets(
    slot: u8,
    repeat: u16,
    events: &[protocol::ops::MacroEvent],
) -> Result<Vec<Report>, String> {
    let steps = proto::steps(events);
    let buffer = proto::macro_buffer(repeat, &steps).map_err(|e| match e {
        proto::MacroError::Empty => tr("la macro è vuota", "the macro is empty").to_owned(),
        proto::MacroError::TooLong => tr(
            "la macro è troppo lunga per la periferica",
            "the macro is too long for the device",
        )
        .to_owned(),
    })?;
    Ok(proto::macro_reports(slot, &buffer))
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// The mouse: on the cable, else through its receiver. The receiver counts
/// while its mouse is off too, so the worker can see it come back.
fn find(snapshot: Option<&Snapshot>) -> Option<&device::DetectedDevice> {
    let mice = || {
        snapshot
            .into_iter()
            .flat_map(|s| s.recognised())
            .filter(|d| device::mouse::is_mouse(d))
    };
    mice()
        .find(|d| !device::mouse::is_receiver(d) && crate::devices::connection_present(d))
        .or_else(|| mice().find(|d| device::mouse::is_receiver(d)))
}

impl Library for Mouse {
    fn model(&self) -> device::Model {
        device::Model::Aj179Pro
    }

    fn macros(&self) -> &MacroSet {
        &self.library.macros
    }

    fn macros_mut(&mut self) -> &mut MacroSet {
        &mut self.library.macros
    }

    fn users(&self, index: usize) -> Vec<String> {
        let Some(&slot) = self.library.slots.get(index) else {
            return Vec::new();
        };
        self.buttons_with_macro(slot)
            .into_iter()
            .map(|(p, b)| {
                format!(
                    "{} · {}",
                    tr!("Profilo {}", "Profile {}", p + 1),
                    actions::button_name(b)
                )
            })
            .collect()
    }

    fn delete(&mut self, index: usize) {
        self.sync_slots();
        if index >= self.library.macros.macros.len() {
            return;
        }
        let slot = self.library.slots[index];
        // Buttons playing it go back to what they do out of the box.
        for (p, b) in self.buttons_with_macro(slot) {
            let _ = self.set_key_on(p, b, b.default_action(), 1);
        }
        self.library.macros.macros.remove(index);
        self.library.slots.remove(index);
        self.library.written.retain(|w| w.slot != slot);
    }

    fn capacity(&self) -> usize {
        usize::from(proto::MACRO_SLOTS)
    }

    fn pending(&self) -> bool {
        !self.stale_macros().is_empty()
    }

    fn busy(&self) -> bool {
        self.in_flight > 0
    }

    fn blocked(&self, snapshot: Option<&Snapshot>) -> Option<String> {
        Mouse::blocked(self, snapshot)
    }

    fn apply(&mut self, _snapshot: Option<&Snapshot>) -> Option<macro_page::Event> {
        let mut slots = Vec::new();
        let mut written = Vec::new();
        for (slot, repeat, events) in self.stale_macros() {
            match macro_packets(slot, repeat, &events) {
                Ok(r) => slots.push(r),
                Err(e) => return Some(macro_page::Event::Error(capitalise(&e))),
            }
            written.push(WrittenMacro {
                slot,
                repeat,
                events,
            });
        }
        self.send_writing(Command::Macros(slots), written);
        Some(macro_page::Event::Info(
            tr("Invio alla periferica…", "Sending to the device…").into(),
        ))
    }
}
