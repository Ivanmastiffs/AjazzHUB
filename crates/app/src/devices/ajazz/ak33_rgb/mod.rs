//! The AK33 RGB keyboard: its pages (Configuratore, Luci, Macro, Profili) and the
//! state they share, organised as `crate::devices::ajazz::aj179_pro`.
//!
//! - `link`  — the worker thread, the only code that talks to the keyboard;
//! - `pages` — the pages;
//! - `photo` — its photo and where each key is on it;
//! - `macros` — the macro library behind the shared Macro page;
//! - `preview` — the effects' movement on the photo;
//! - `share` — a profile as a file.
//!
//! Everything lives on the keyboard and is read from it: nothing is saved
//! here.

mod link;
mod macros;
mod pages;
pub mod photo;
mod preview;
mod share;

use device::Snapshot;
use eframe::egui;
use i18n::tr;
use link::{Command, Reply, State, Worker};
use protocol::ak33::{Action, Colors, Config, Key, KeyMap};
use std::time::{Duration, Instant};

pub use pages::Page;

pub enum Event {
    Info(String),
    Error(String),
}

/// Retry after a failed start (original app running, keyboard busy).
const RETRY: Duration = Duration::from_secs(3);

pub struct Ak33 {
    ctx: egui::Context,
    worker: Option<Worker>,
    state: Option<State>,
    /// Why the keyboard cannot be configured now.
    problem: Option<String>,
    retry_at: Option<Instant>,
    /// Changes sent and not finished.
    in_flight: usize,
    edited: macros::Edited,
    pages: pages::Pages,
}

impl Ak33 {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            ctx: ctx.clone(),
            worker: None,
            state: None,
            problem: None,
            retry_at: None,
            in_flight: 0,
            edited: macros::Edited::default(),
            pages: pages::Pages::default(),
        }
    }

    fn drop_link(&mut self) {
        self.worker = None;
        self.state = None;
        self.in_flight = 0;
        self.edited = macros::Edited::default();
    }

    /// Follows the device list: starts the worker for a connected keyboard,
    /// drops it when the keyboard leaves; turns replies into state.
    pub fn poll(&mut self, snapshot: Option<&Snapshot>) -> Option<Event> {
        match (find(snapshot), &self.worker) {
            (None, _) => {
                self.drop_link();
                self.problem = None;
            }
            (Some(dev), Some(w)) if w.key != dev.device.key => self.drop_link(),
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

        let mut event = None;
        let mut lost = false;
        let mut done = Vec::new();
        if let Some(w) = &self.worker {
            while let Ok(reply) = w.rx.try_recv() {
                match reply {
                    Reply::Loaded(s) => {
                        // While more changes wait, the pages keep showing
                        // what was asked for.
                        if self.state.is_none() {
                            self.edited = macros::Edited::of(&s.macros);
                        }
                        if self.in_flight <= 1 || self.state.is_none() {
                            self.state = Some(*s);
                        }
                        self.problem = None;
                    }
                    Reply::Done(result) => {
                        self.in_flight = self.in_flight.saturating_sub(1);
                        done.push(result.is_ok());
                        event = Some(match result {
                            Ok(()) if self.in_flight == 0 => Event::Info(
                                tr("Applicato alla periferica.", "Applied to the device.").into(),
                            ),
                            Ok(()) => continue,
                            Err(e) => Event::Error(tr!("Non applicato: {e}", "Not applied: {e}")),
                        });
                    }
                    Reply::Failed(e) => {
                        self.problem = Some(e);
                        lost = true;
                    }
                }
            }
        }
        for ok in done {
            self.macros_done(ok);
        }
        if lost {
            self.drop_link();
            self.retry_at = Some(Instant::now() + RETRY);
            self.ctx.request_repaint_after(RETRY);
        }
        event
    }

    /// Why the pages cannot be used: not on the cable, or the link is down.
    pub fn blocked(&self, snapshot: Option<&Snapshot>) -> Option<String> {
        if find(snapshot).is_none() {
            return Some(
                tr(
                    "Collega la periferica con il cavo USB per configurarla.",
                    "Connect the device with the USB cable to configure it.",
                )
                .into(),
            );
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

    fn send(&mut self, command: Command) {
        if self.worker.as_ref().is_some_and(|w| w.send(command)) {
            self.in_flight += 1;
        }
    }

    /// Reads the lighting again.
    fn refresh(&self) {
        if let Some(w) = &self.worker {
            w.send(Command::Refresh);
        }
    }

    fn set_config(&mut self, config: Config) {
        if let Some(s) = &mut self.state
            && *s.config() != config
        {
            let p = s.profile;
            s.configs[usize::from(p)] = config;
            self.send(Command::Config(p, config));
        }
    }

    fn set_colors(&mut self, colors: Colors) {
        if let Some(s) = &mut self.state
            && s.colors != colors
        {
            s.colors = colors.clone();
            self.send(Command::Colors(colors));
        }
    }

    fn set_key(&mut self, key: &Key, action: Action) {
        if let Some(s) = &self.state {
            let mut map = s.keymap().clone();
            map.set(key, &s.default_keys, action);
            self.set_keymap(map);
        }
    }

    fn set_keymap(&mut self, map: KeyMap) {
        if let Some(s) = &mut self.state
            && map != *s.keymap()
        {
            let p = s.profile;
            s.keys[usize::from(p)] = map.clone();
            self.send(Command::Keys(p, map));
        }
    }

    fn switch_profile(&mut self, profile: u8) {
        if let Some(s) = &mut self.state
            && s.profile != profile
        {
            // At once, so a change that follows goes to the new profile.
            s.profile = profile;
            self.send(Command::Profile(profile));
        }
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

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn find(snapshot: Option<&Snapshot>) -> Option<&device::DetectedDevice> {
    snapshot?
        .recognised()
        .find(|d| device::ak33::is_ak33(d) && crate::devices::connection_present(d))
}
