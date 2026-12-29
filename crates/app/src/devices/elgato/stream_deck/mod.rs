//! The Elgato Stream Decks, driven by the app in the place of Elgato's
//! program: what that one does, done again here. The models are in
//! `device::streamdeck`; only the Mini was tried on a real one.
//!
//! - `model`    — profiles, pages, folders, keys, and their file;
//! - `actions`  — the actions there are, by group;
//! - `engine`   — the thread that shows the keys and does the actions;
//! - `pc`       — keys, texts, programs and pages, through Windows;
//! - `audio`    — sounds, and the music other programs play;
//! - `draw`     — the picture on each key; `svg` the drawings of plugins;
//! - `package`  — the plugins made for Elgato's program: what they say of
//!   themselves, and how they are installed;
//! - `host`     — runs them and talks with them, through `socket`;
//! - `shelf`    — the page of the plugins;
//! - `links`    — what the browser hands over: the store's plugins;
//!   `takeover` has it handed to this app and not to Elgato's;
//! - `store`    — free plugins, from the catalogue of the OpenAction project;
//! - `transfer` — profiles and keys to and from files, Elgato's too;
//! - `plan`     — the picture of each model, and where its keys are on it;
//! - `page`     — keys, actions and settings; `inspector` the options of a
//!   key, `prefs` the profiles and the settings of the device.

mod actions;
mod audio;
mod draw;
mod engine;
mod host;
mod inspector;
mod links;
pub(in crate::devices) mod model;
mod package;
mod page;
pub(in crate::devices) mod pc;
mod plan;
mod prefs;
mod shelf;
mod socket;
mod store;
mod svg;
mod takeover;
mod transfer;

use crate::configurator::photo_view::Cutout;
use crate::configurator::profile::PhotoAsset;
use crate::tilt::Tilt;
use device::streamdeck::Kind;
use eframe::egui::{self, Color32, Painter, Rect, TextureHandle, pos2};
use engine::{Engine, Link};

pub use engine::{Ask, Others};
pub(in crate::devices) use inspector::{app_choice, shortcut_field};
pub use links::leave;
pub(in crate::devices) use page::Recording;
pub use pc::website;

/// The picture of the model there is (see NOTICE for the photo of the Mini).
pub fn photo() -> &'static PhotoAsset {
    &plan::of(plan::now()).photo
}

pub fn picture(ctx: &egui::Context) -> Option<Cutout> {
    plan::picture(ctx, plan::now())
}

/// The name of the model there is.
pub fn title() -> String {
    format!("Elgato {}", plan::now().name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Keys,
    Plugins,
    Profiles,
    Settings,
}

/// What is on the keys, for the photo of the device wherever it is drawn.
pub struct Shown(&'static Kind, Vec<Option<TextureHandle>>);

impl Shown {
    /// Over the photo drawn in `photo`.
    pub fn paint(&self, painter: &Painter, photo: Rect, tilt: Tilt) {
        let plan = plan::of(self.0);
        let scale = photo.size() / plan.size();
        let whole = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
        for (texture, spot) in self.1.iter().zip(&plan.spots) {
            if let Some(texture) = texture {
                let at = photo.min + spot.center().to_vec2() * scale;
                let part = Rect::from_center_size(at, spot.size() * scale);
                tilt.image(painter, texture.id(), [photo, part], whole, Color32::WHITE);
            }
        }
    }
}

pub struct StreamDeck {
    engine: Engine,
    desk: page::Desk,
    link: Link,
    data: std::path::PathBuf,
}

impl StreamDeck {
    pub fn new(ctx: &egui::Context, paths: &common::AppPaths) -> Self {
        let engine = Engine::start(ctx.clone(), paths);
        Self {
            desk: page::Desk::new(ctx.clone()),
            engine,
            link: Link::Absent,
            data: paths.data_dir.clone(),
        }
    }

    /// Takes in what was left by the browser; whether there is something to
    /// see, if anything was.
    pub fn collect(&mut self) -> Option<bool> {
        let all = links::collect(&self.data);
        let loud = all.iter().any(|link| !link.is_quiet());
        let some = !all.is_empty();
        for link in all {
            self.desk.receive(link, &self.engine);
        }
        some.then_some(loud)
    }

    /// Once: a plugin came, and waits for the user's word.
    pub fn calls(&mut self) -> bool {
        std::mem::take(&mut self.desk.shelf.calls)
    }

    /// It is plugged in, whoever drives it.
    pub fn present(&self) -> bool {
        self.link != Link::Absent
    }

    /// What is on its keys, if it is there.
    pub fn shown(&mut self) -> Option<Shown> {
        self.present().then(|| {
            let (kind, keys) = self.desk.shown(&self.engine);
            Shown(kind, keys)
        })
    }

    /// What its keys ask of the other devices, once.
    pub fn asks(&self) -> Vec<Ask> {
        std::mem::take(&mut self.engine.shared.lock().asks)
    }

    pub fn tell(&self, others: Others) {
        self.engine.shared.lock().others = others;
    }

    /// Something went wrong, in words.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        let mut told = self.desk.arrivals(&self.engine);
        self.desk.deliver(&self.engine);
        {
            let mut state = self.engine.shared.lock();
            if state.link != self.link {
                self.link = state.link.clone();
            }
            if state.config.kind != plan::now() {
                plan::set(state.config.kind);
                self.desk.start_again();
            }
            told = told.or(state.trouble.take());
        }
        self.desk.virtual_deck(ctx, &self.engine);
        told
    }

    pub fn page_ui(&mut self, ui: &mut egui::Ui, page: Page) {
        self.desk.ui(ui, page, &self.engine);
    }
}
