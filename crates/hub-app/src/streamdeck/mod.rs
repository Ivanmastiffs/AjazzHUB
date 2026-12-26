//! The Elgato Stream Deck Mini, driven by the app in the place of Elgato's
//! program: what that one does, done again here.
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
//! - `page`     — keys, actions and settings; `inspector` the options of a
//!   key, `prefs` the profiles and the settings of the device.

mod actions;
mod audio;
mod draw;
mod engine;
mod host;
mod inspector;
mod links;
mod model;
mod package;
mod page;
mod pc;
mod prefs;
mod shelf;
mod socket;
mod store;
mod svg;
mod takeover;
mod transfer;

use crate::configurator::photo_view::{self, Cutout};
use crate::configurator::profile::{NormRect, PhotoAsset};
use crate::tilt::Tilt;
use eframe::egui::{self, Color32, Painter, Rect, TextureHandle, Vec2, pos2, vec2};
use engine::{Engine, Link};

pub use engine::{Ask, Others};
pub use links::leave;

const PHOTO_PNG: &[u8] = include_bytes!("../../assets/streamdeck/streamdeck-mini-photo.png");

/// A photo of the device (see NOTICE), with nothing on its keys.
pub static PHOTO: PhotoAsset = PhotoAsset {
    id: "streamdeck-mini",
    file_name: "streamdeck-mini-photo.png",
    bytes: PHOTO_PNG,
    size: [1208, 848],
    body_radius: None,
    crop: NormRect {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
    },
    colors: &[],
};

/// The middle of each key on the photo, in its pixels.
const KEY_AT: [[f32; 2]; 6] = [
    [334.0, 266.0],
    [607.0, 266.0],
    [876.0, 267.0],
    [334.0, 515.0],
    [607.5, 515.0],
    [880.0, 518.0],
];
/// What a key shows, inside its glass: the photo is taken a little from
/// below, which makes it lower.
const KEY_SIZE: [f32; 2] = [188.0, 173.0];

pub fn picture(ctx: &egui::Context) -> Option<Cutout> {
    photo_view::transparent_texture(ctx, "streamdeck-mini", PHOTO_PNG)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Keys,
    Plugins,
    Profiles,
    Settings,
}

/// What is on the keys, for the photo of the device wherever it is drawn.
pub struct Shown([Option<TextureHandle>; 6]);

impl Shown {
    /// Over the photo drawn in `photo`.
    pub fn paint(&self, painter: &Painter, photo: Rect, tilt: Tilt) {
        let scale = photo.size() / Vec2::from(PHOTO.size.map(|v| v as f32));
        let whole = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
        for (texture, [x, y]) in self.0.iter().zip(KEY_AT) {
            if let Some(texture) = texture {
                let at = photo.min + vec2(x, y) * scale;
                let part = Rect::from_center_size(at, Vec2::from(KEY_SIZE) * scale);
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
    pub fn new(ctx: &egui::Context, paths: &hub_core::AppPaths) -> Self {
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
        self.present().then(|| Shown(self.desk.shown(&self.engine)))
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
            told = told.or(state.trouble.take());
        }
        self.desk.virtual_deck(ctx, &self.engine);
        told
    }

    pub fn page_ui(&mut self, ui: &mut egui::Ui, page: Page) {
        self.desk.ui(ui, page, &self.engine);
    }
}

#[cfg(test)]
mod tests {
    /// The icons lie flat on the photo: it must not swell under them.
    #[test]
    fn the_photo_leans_with_its_keys() {
        assert_eq!(super::PHOTO.body(), crate::tilt::Body::Slab);
    }
}
