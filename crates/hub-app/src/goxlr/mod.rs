//! The TC-Helicon GoXLR Mini, driven directly by the app (`hub-goxlr`), in
//! the place of GoXLR Utility.
//!
//! - `keeper`   — the worker thread that drives the board;
//! - `settings` — the settings, their file, and the mixer they make;
//! - `profiles` — the profiles, and `profiles_page`, where they are chosen;
//! - `import`   — GoXLR Utility's own profiles, read to be copied;
//! - `utility`  — GoXLR Utility: starting from its settings, closing it;
//! - `pages`    — Mixer, Microfono, Instradamento, Luci, Impostazioni;
//! - `routing`  — the table of what is heard where;
//! - `lighting` — colours and animations, chosen on the drawn board;
//! - `utility_look` — its lists, wheels and sliders, as in GoXLR Utility;
//! - `picture`  — the drawn board, which moves with the real one;
//! - `sound`    — how loud each channel is.

mod animation;
mod import;
mod keeper;
mod lighting;
mod pace;
mod pages;
mod picture;
mod profiles;
mod profiles_page;
mod routing;
mod settings;
mod sound;
mod utility;
mod utility_look;

use crate::configurator::photo_view::Cutout;
use crate::configurator::profile::{ColorVariant, NormRect, PhotoAsset};
use eframe::egui;
use hub_i18n::tr;
use keeper::{Action, Board, Reply, Request, Worker};
use profiles::{Kind, Names};
use serde_json::Value;
use std::path::{Path, PathBuf};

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

fn texture(ctx: &egui::Context, name: &str, image: &image::RgbaImage) -> egui::TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    let options = egui::TextureOptions {
        mipmap_mode: Some(egui::TextureFilter::Linear),
        ..egui::TextureOptions::LINEAR
    };
    ctx.load_texture(name, image, options)
}

/// The picture for the home screen, decoded once and cached.
pub fn picture(ctx: &egui::Context) -> Option<Cutout> {
    let bytes = PHOTO.color().map_or(PHOTO.bytes, |c| c.bytes);
    let id = egui::Id::unique(("goxlr-mini-picture", is_white()));
    if let Some(cached) = ctx.data(|d| d.get_temp::<Option<Cutout>>(id)) {
        return cached;
    }
    let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .inspect_err(|e| tracing::warn!(error = %e, "cannot decode the GoXLR Mini picture"))
        .ok()
        .map(|img| Cutout {
            texture: texture(ctx, "goxlr-mini", &img.to_rgba8()),
            origin: [0, 0],
        });
    ctx.data_mut(|d| d.insert_temp(id, picture.clone()));
    picture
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
    /// Where the app keeps its files.
    folder: PathBuf,
    /// Something a page could not do, still to be told.
    trouble: Option<String>,
    pages: pages::Pages,
    /// Where the animations of the lights are.
    clocks: animation::Clocks,
    /// When the page with the stopped lights was last on screen.
    held: std::time::Instant,
    /// Where they were when the app was closed, until the board is ours.
    kept: Option<Value>,
}

impl Goxlr {
    pub fn new(ctx: &egui::Context, file: PathBuf, profiles: PathBuf) -> Self {
        let folder = file.parent().map(Path::to_owned).unwrap_or_default();
        let kept = std::fs::read_to_string(folder.join(LIGHTS)).ok();
        let mut new = Self::with(Worker::start(ctx.clone(), file, profiles));
        new.kept = kept.and_then(|text| serde_json::from_str(&text).ok());
        new.folder = folder;
        new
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
            folder: PathBuf::new(),
            trouble: None,
            pages: pages::Pages::default(),
            clocks: animation::Clocks::default(),
            held: std::time::Instant::now(),
            kept: None,
        }
    }

    /// A GoXLR Mini is connected, whoever drives it.
    pub fn present(&self) -> bool {
        self.board != Board::Absent
    }

    /// Whether one of its pages is on screen: changes have to be quick.
    pub fn set_open(&self, open: bool) {
        self.worker.set_open(open);
    }

    pub fn poll(&mut self) -> Option<Event> {
        let failed = |e| Event::Error(tr!("GoXLR Mini: {e}", "GoXLR Mini: {e}"));
        let mut event = self.trouble.take().map(failed);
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
                Reply::Going => self.clocks.go_on(self.worker.pace.time()),
                Reply::Failed(e) => {
                    self.starting = false;
                    event = Some(failed(e));
                }
            }
        }
        self.follow_lights();
        if self.clocks.is_still() && self.held.elapsed() > LEFT {
            self.let_go();
        }
        event
    }

    /// The board's animation stops, and the drawn one, to be made alike.
    fn hold(&mut self) {
        self.held = std::time::Instant::now();
        self.follow_lights();
        self.clocks.hold();
        self.worker.send(Request::Hold(true));
    }

    /// They go on together, as soon as the board has.
    fn let_go(&mut self) {
        self.held = std::time::Instant::now();
        self.worker.send(Request::Hold(false));
    }

    fn follow_lights(&mut self) {
        let clocks = std::mem::take(&mut self.clocks);
        let time = self.worker.pace.time();
        let clocks = match self.settings.is_some().then(|| self.kept.take()) {
            Some(Some(kept)) => animation::Clocks::resume(self, &kept, time_of_day(), time),
            _ => clocks,
        };
        self.clocks = animation::Clocks::follow(self, clocks, time);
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
        if at.starts_with("/lighting/") && self.clocks.is_still() {
            self.let_go();
        }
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
        self.follow_lights();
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

    /// The live board over its photo in flight, where the page has it.
    pub fn over_photo(&mut self, ui: &mut egui::Ui, photo: egui::Rect) {
        if self.settings.is_some() {
            picture::over_photo(ui, self, photo);
        }
    }

    pub fn page_ui(&mut self, ui: &mut egui::Ui, page: Page) {
        let mut pages = std::mem::take(&mut self.pages);
        pages.ui(ui, page, self);
        self.pages = pages;
    }
}

/// The user has gone to another page and left the lights stopped.
const LEFT: std::time::Duration = std::time::Duration::from_secs(1);
/// Where the lights were when the app was closed.
const LIGHTS: &str = "goxlr-lights.json";

fn time_of_day() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

impl Drop for Goxlr {
    fn drop(&mut self) {
        if self.folder.as_os_str().is_empty() {
            return;
        }
        self.follow_lights();
        if let Some(kept) = self.clocks.kept(time_of_day())
            && let Err(e) = settings::save(&self.folder.join(LIGHTS), &kept)
        {
            tracing::warn!(error = %e, "cannot save where the GoXLR lights are");
        }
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
