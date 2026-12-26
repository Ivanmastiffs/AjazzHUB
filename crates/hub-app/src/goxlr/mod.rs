//! The TC-Helicon GoXLR Mini, driven directly by the app (`hub-goxlr`), in
//! the place of GoXLR Utility.
//!
//! - `keeper`   — the worker thread that drives the board;
//! - `settings` — the settings, their file, and the mixer they make;
//! - `profiles` — the profiles, and `profiles_page`, where they are chosen;
//! - `factory`  — the profiles of the original app, as they come with it;
//! - `driver_setup` — TC-Helicon's driver, for who has none;
//! - `import`   — GoXLR Utility's own profiles, read to be copied;
//! - `utility`  — GoXLR Utility: starting from its settings, closing it;
//! - `pages`    — Mixer, Microfono, Instradamento, Luci, Profili;
//! - `mixer_page` — the board, the volumes and what the chosen track does;
//! - `mic_page` — the microphone: input, equaliser, gate and compressor;
//! - `routing`  — the table of what is heard where;
//! - `lighting` — colours and effects, chosen on the drawn board;
//! - `icons`    — a drawing for each input and output;
//! - `sound`    — how loud each channel is;
//! - `white`    — the same drawing for who has the white board;
//! - `picture`  — the drawn board: faders, buttons and chosen colours.

pub mod driver_setup;
mod factory;
mod icons;
mod import;
mod keeper;
mod lighting;
mod mic_page;
mod mixer_page;
mod pages;
mod picture;
mod profiles;
mod profiles_page;
mod routing;
mod settings;
mod sound;
mod utility;
mod white;

use crate::configurator::photo_view::{self, Cutout, mipmapped as texture};
use crate::configurator::profile::{ColorVariant, NormRect, PhotoAsset};
use crate::tilt::Tilt;
use eframe::egui;
use hub_goxlr::lights::Lights;
use hub_goxlr::show::{Eye, Phase};
use hub_i18n::tr;
use keeper::{Action, Board, Reply, Request, Worker};
use profiles::{Kind, Names};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::PoisonError;
use std::time::Instant;

pub use pages::Page;

pub enum Event {
    Info(String),
    Error(String),
}

const PHOTO_PNG: &[u8] = include_bytes!("../../assets/goxlr/goxlr-mini-photo.png");
const WHITE_PNG: &[u8] = include_bytes!("../../assets/goxlr/goxlr-mini-white-photo.png");
const WHITE: &str = "white";

/// TC-Helicon's own photos of the Mini (see NOTICE), their background
/// already transparent.
pub static PHOTO: PhotoAsset = PhotoAsset {
    id: "goxlr-mini",
    file_name: "goxlr-mini-photo.png",
    bytes: PHOTO_PNG,
    size: [1018, 1300],
    // Straight sides: it leans as a keyboard does.
    body_radius: Some(0.0),
    crop: NormRect {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
    },
    colors: &[
        ColorVariant {
            id: "black",
            name: "Nero",
            swatch: [38, 38, 42],
            file_name: "goxlr-mini-photo.png",
            bytes: PHOTO_PNG,
            body: [0, 0, 1018, 1300],
        },
        ColorVariant {
            id: WHITE,
            name: "Bianco",
            swatch: [236, 233, 228],
            file_name: "goxlr-mini-white-photo.png",
            bytes: WHITE_PNG,
            body: [0, 0, 848, 1089],
        },
    ],
};

/// The user picked the white board.
fn is_white() -> bool {
    PHOTO.color().is_some_and(|c| c.id == WHITE)
}

/// The photo for the home screen, decoded once and cached.
pub fn picture(ctx: &egui::Context) -> Option<Cutout> {
    let bytes = PHOTO.color().map_or(PHOTO.bytes, |c| c.bytes);
    let name = if is_white() {
        "goxlr-mini-white"
    } else {
        "goxlr-mini"
    };
    photo_view::transparent_texture(ctx, name, bytes)
}

/// A change shown at once, until settings that include it arrive.
struct Pending {
    seq: u64,
    at: String,
    value: Value,
}

pub struct Goxlr {
    worker: Worker,
    board: Board,
    /// The user asked for the board, which is not ours yet.
    starting: bool,
    /// While the board is ours, with the pending changes.
    settings: Option<Value>,
    pending: Vec<Pending>,
    seq: u64,
    profiles: Names,
    pages: pages::Pages,
}

impl Goxlr {
    pub fn new(ctx: &egui::Context, file: PathBuf, profiles: PathBuf) -> Self {
        Self::with(Worker::start(ctx.clone(), file, profiles))
    }

    fn with(worker: Worker) -> Self {
        Self {
            worker,
            board: Board::Absent,
            starting: false,
            settings: None,
            pending: Vec::new(),
            seq: 0,
            profiles: Names::default(),
            pages: pages::Pages::default(),
        }
    }

    /// A GoXLR Mini is connected, whoever drives it.
    pub fn present(&self) -> bool {
        self.board != Board::Absent
    }

    /// Firmware and driver, for the updates; also when only the driver of a
    /// connected board is missing.
    pub fn installed(&self) -> Option<crate::updates::Installed> {
        use crate::updates::{Installed, Source, Version};
        let about = self.worker.about.lock();
        let about = about.unwrap_or_else(PoisonError::into_inner).clone();
        (self.present() || about.driver.is_some()).then(|| Installed {
            title: hub_device::Model::GoxlrMini.name(),
            firmware: about.firmware.map(Version::Parts),
            source: Some(Source::GoxlrMini),
            driver: about.driver,
        })
    }

    /// Whether one of its pages is on screen: changes have to be quick.
    pub fn set_open(&self, open: bool) {
        self.worker.set_open(open);
    }

    pub fn poll(&mut self) -> Option<Event> {
        let failed = |e| Event::Error(tr!("GoXLR Mini: {e}", "GoXLR Mini: {e}"));
        let mut event = None;
        while let Ok(reply) = self.worker.rx.try_recv() {
            match reply {
                Reply::State {
                    seq,
                    board,
                    settings,
                    profiles,
                } => {
                    self.profiles = profiles;
                    self.adopt(seq, board, settings);
                }
                Reply::AskPhantom(name) => self.pages.ask_phantom(name),
                Reply::Applied => {
                    event = Some(Event::Info(
                        tr("Applicato alla periferica.", "Applied to the device.").into(),
                    ));
                }
                Reply::Told(text) => event = Some(Event::Info(text)),
                Reply::Failed(e) => {
                    self.starting = false;
                    event = Some(failed(e));
                }
            }
        }
        event
    }

    /// The lights as the board shows them now, in the colours of the screen,
    /// and where their effect is.
    fn lights_now(&self) -> Option<(Lights, Phase)> {
        let lights = settings::mixer(self.settings.as_ref()?).lights;
        let clock = *self
            .worker
            .clock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let phase = clock.of(&lights.animation, Instant::now());
        Some((lights.shown(&phase, Eye::Screen), phase))
    }

    fn adopt(&mut self, seq: u64, board: Board, settings: Option<Value>) {
        self.board = board;
        self.settings = settings;
        if let Some(settings) = &mut self.settings {
            self.starting = false;
            self.pending.retain(|p| p.seq > seq);
            for p in &self.pending {
                show(settings, &p.at, &p.value);
            }
        } else {
            self.pending.clear();
        }
    }

    /// The board is asked for `value`, which shows from now on.
    fn set(&mut self, at: &str, value: Value) {
        let Some(settings) = &mut self.settings else {
            return;
        };
        show(settings, at, &value);
        self.seq += 1;
        self.pending.retain(|p| p.at != at);
        self.pending.push(Pending {
            seq: self.seq,
            at: at.to_owned(),
            value: value.clone(),
        });
        self.worker.send(Request::Set {
            seq: self.seq,
            at: at.to_owned(),
            value,
        });
    }

    fn profile(&mut self, kind: Kind, action: Action) {
        self.seq += 1;
        self.worker.send(Request::Profile {
            seq: self.seq,
            kind,
            action,
        });
    }

    fn take_over(&mut self) {
        self.starting = true;
        self.worker.send(Request::TakeOver);
    }

    /// The firmware has the second stream mix.
    fn has_stream2(&self) -> bool {
        self.board == Board::Ours { stream2: true }
    }

    fn value(&self, at: &str) -> Option<&Value> {
        self.settings.as_ref()?.pointer(at)
    }

    fn text(&self, at: &str) -> &str {
        self.value(at).and_then(Value::as_str).unwrap_or_default()
    }

    fn number(&self, at: &str) -> i64 {
        self.value(at).and_then(Value::as_i64).unwrap_or_default()
    }

    fn on(&self, at: &str) -> bool {
        self.value(at).and_then(Value::as_bool).unwrap_or_default()
    }

    /// Faders 1 to 3, then the microphone button.
    fn mute_places() -> [String; 4] {
        let fader = |f| format!("/fader_status/{f}/mute_state");
        [
            fader("A"),
            fader("B"),
            fader("C"),
            "/cough_button/state".to_owned(),
        ]
    }

    /// As a short press of one of its mute buttons.
    pub fn toggle_mute(&mut self, which: usize) {
        if let Some(at) = Self::mute_places().get(which) {
            let muted = self.text(at) != "Unmuted";
            let new = if muted { "Unmuted" } else { "MutedToX" };
            self.set(at, new.into());
        }
    }

    /// Which of them are muted, while the board is ours.
    pub fn mutes(&self) -> Option<[bool; 4]> {
        self.settings.as_ref()?;
        Some(Self::mute_places().map(|at| self.text(&at) != "Unmuted"))
    }

    /// It is shown as on its pages wherever its photo would be: while the
    /// board is ours.
    pub fn is_drawn(&self) -> bool {
        self.settings.is_some()
    }

    /// The board as it is now, in the place of its photo.
    pub fn paint(&self, painter: &egui::Painter, photo: egui::Rect, tilt: Tilt, sides: bool) {
        if self.settings.is_some() {
            picture::in_place_of(painter, self, photo, tilt, sides);
        }
    }

    pub fn page_ui(&mut self, ui: &mut egui::Ui, page: Page) {
        let mut pages = std::mem::take(&mut self.pages);
        pages.ui(ui, page, self);
        self.pages = pages;
    }
}

/// Replaces an existing value; anything unknown is left alone.
fn show(mixer: &mut Value, at: &str, value: &Value) {
    if let Some(v) = mixer.pointer_mut(at) {
        *v = value.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    const OURS: Board = Board::Ours { stream2: false };

    #[test]
    fn a_change_stays_on_screen_until_newer_settings() {
        const AT: &str = "/levels/volumes/Mic";
        let volume = |v: u8| Some(json!({"levels": {"volumes": {"Mic": v}}}));
        let mut g = Goxlr::with(Worker::idle());
        g.set(AT, json!(200));
        assert!(g.pending.is_empty(), "the board is not ours");
        g.adopt(0, OURS, volume(10));
        g.set(AT, json!(200));
        g.adopt(0, OURS, volume(10));
        assert_eq!(g.number(AT), 200);
        g.adopt(1, OURS, volume(199));
        assert_eq!(g.number(AT), 199);
        assert!(g.pending.is_empty());
    }

    #[test]
    fn a_failure_lets_the_user_ask_again() {
        let mut g = Goxlr::with(Worker::idle());
        let free = Board::Free {
            other: None,
            saved: false,
        };
        g.adopt(0, free, None);
        assert!(g.present());
        g.take_over();
        g.adopt(0, free, None);
        assert!(g.starting);
        g.adopt(0, OURS, Some(json!({})));
        assert!(!g.starting);
        g.adopt(0, Board::Absent, None);
        assert!(!g.present());
    }

    #[test]
    fn the_picture_can_be_drawn() {
        let ctx = egui::Context::default();
        let [w, h] = picture(&ctx).expect("decoded").texture.resolution();
        assert!(h > w);
    }

    fn wait(g: &mut Goxlr, what: &str, done: impl Fn(&Goxlr) -> bool) {
        for _ in 0..500 {
            if let Some(Event::Error(e)) = g.poll() {
                println!("{e}");
            }
            if done(g) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{what}");
    }

    /// Takes the board over as the page does, with the settings in use, and
    /// changes the bleep by one step and back. Closes GoXLR Utility.
    #[test]
    #[ignore = "needs a GoXLR Mini; closes GoXLR Utility"]
    fn real_device_is_taken_over() {
        const BLEEP: &str = "/levels/bleep";
        let folder = std::env::temp_dir().join(format!("goxlr-real-{}", std::process::id()));
        let file = folder.join("goxlr.json");
        let mut g = Goxlr::new(
            &egui::Context::default(),
            file.clone(),
            folder.join("profiles.json"),
        );
        g.set_open(true);
        wait(&mut g, "no GoXLR Mini", Goxlr::present);
        println!("found: {:?}", g.board);
        g.take_over();
        wait(&mut g, "not taken over", |g| g.settings.is_some());
        println!("taken over: {:?}", g.board);
        let start = g.settings.clone();
        let before = g.number(BLEEP);
        for value in [if before < 0 { before + 1 } else { before - 1 }, before] {
            g.set(BLEEP, json!(value));
            wait(&mut g, "not changed", |g| g.pending.is_empty());
            assert_eq!(g.number(BLEEP), value);
        }
        assert_eq!(g.settings, start);
        drop(g);
        assert_eq!(settings::load(&file), start);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn unknown_values_are_not_created() {
        let mut v = json!({"a": 1});
        show(&mut v, "/b", &json!(2));
        assert_eq!(v, json!({"a": 1}));
    }
}
