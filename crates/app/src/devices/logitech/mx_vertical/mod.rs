//! The Logitech MX Vertical. Its buttons and wheel do other things only
//! while the app runs: the presses come here instead of to Windows, and are
//! done again as what the user chose, as Logitech's own program does.
//!
//! - `model`  — what each button and the wheel do, and their file;
//! - `worker` — the thread that talks with the mouse (`device::hidpp`);
//! - `act`    — clicks, keys, programs and pages, through Windows;
//! - `pages`  — the pages; `fields` how an action is chosen;
//! - `photo`  — the pictures, and where the buttons are on them;
//! - `panel`  — the quick actions, in a window at the pointer.

mod act;
mod fields;
mod model;
mod pages;
mod panel;
mod photo;
mod worker;

use crate::battery;
use crate::devices::Notices;
use crate::share::Share;
use device::hidpp::{Paired, Way};
use device::{Connection, PhysicalDevice};
use eframe::egui;
use fields::Tools;
use i18n::tr;
use model::{Button, Config};
use std::path::PathBuf;
use std::time::Instant;
use worker::{Link, Status, Worker};

pub use photo::PHOTO;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Configurator,
    Pointer,
    Profiles,
    Settings,
}

/// What waits for the user's word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    GoTo(u8),
    Remove(usize),
    Reset,
    /// Settings read from a file.
    Import,
}

pub struct MxVertical {
    worker: Worker,
    file: PathBuf,
    status: Status,
    /// As on the pages, and as last given to the thread.
    config: Config,
    given: Config,
    /// The program whose setup is on the pages; `None`: all of them.
    program: Option<usize>,
    selected: Option<Button>,
    /// The place of the quick actions being changed.
    place: usize,
    tools: Tools,
    ask: Option<Ask>,
    share: Share,
    import: Option<Config>,
    panel: panel::Panel,
    /// When a page was last on screen.
    seen: Option<Instant>,
}

impl MxVertical {
    pub fn new(ctx: &egui::Context, file: PathBuf, notices: Notices) -> Self {
        let config = Config::load(&file);
        let worker = Worker::start(ctx.clone(), config.clone(), notices);
        Self::with(ctx, worker, file, config)
    }

    fn with(ctx: &egui::Context, worker: Worker, file: PathBuf, config: Config) -> Self {
        Self {
            worker,
            file,
            status: Status::default(),
            given: config.clone(),
            config,
            program: None,
            selected: None,
            place: 0,
            tools: Tools::new(ctx.clone()),
            ask: None,
            share: Share::default(),
            import: None,
            panel: panel::Panel::default(),
            seen: None,
        }
    }

    /// It was met, even if it rests now.
    pub fn present(&self) -> bool {
        self.status.link != Link::Absent
    }

    pub fn is_asleep(&self) -> bool {
        self.status.link == Link::Asleep
    }

    pub fn connection(&self) -> Option<Connection> {
        self.present().then_some(match self.status.way? {
            Way::Cable => Connection::UsbCable,
            Way::Receiver => Connection::Receiver24G,
            Way::Bluetooth => Connection::Bluetooth,
        })
    }

    pub fn status(&self) -> &'static str {
        match self.status.link {
            Link::Asleep => tr("Spento o a riposo", "Off or asleep"),
            _ => tr("Connesso", "Connected"),
        }
    }

    pub fn battery(&self) -> Option<u8> {
        self.status.battery
    }

    pub fn charging(&self) -> bool {
        self.status.charging && !self.is_asleep()
    }

    /// The battery in words, always with its percentage when it is known.
    pub fn battery_label(&self) -> Option<String> {
        match (self.battery(), self.charging()) {
            (Some(percent), true) => Some(format!("{percent}%")),
            (percent, charging) => battery::State::new(charging, percent).map(|s| s.label()),
        }
    }

    /// Devices behind the same receiver that are not supported.
    pub fn others(&self) -> Vec<PhysicalDevice> {
        self.status.others.iter().map(Paired::as_device).collect()
    }

    /// Something went wrong, in words.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        let mut told = {
            let mut state = self.worker.shared.lock();
            self.status.clone_from(&state.status);
            state.trouble.take()
        };
        // Left the page before the changes were given.
        let gone = |t: Instant| t.elapsed().as_secs_f32() > 1.0;
        if self.config != self.given && self.seen.is_none_or(gone) {
            told = self.give().or(told);
        }
        self.panel.show(ctx, &self.worker);
        told.or_else(|| self.tools.poll())
    }

    /// The error told when Logitech's program did not close, once that is
    /// over: it closed later, or the user is trying again.
    pub fn solved(&mut self) -> Option<String> {
        let over = self.status.link != Link::Theirs || self.tools.closing;
        self.tools.refused.take_if(|_| over)
    }

    /// Gives the changes to the thread and saves them; what went wrong.
    fn give(&mut self) -> Option<String> {
        self.given.clone_from(&self.config);
        self.worker.shared.lock().config.clone_from(&self.config);
        self.given.save(&self.file).err().map(|e| {
            let words = tr("Impostazioni non salvate", "Settings not saved");
            format!("{words}: {e}")
        })
    }
}

impl Drop for MxVertical {
    fn drop(&mut self) {
        if self.config != self.given
            && let Some(e) = self.give()
        {
            tracing::warn!(error = %e, "mx vertical");
        }
    }
}
