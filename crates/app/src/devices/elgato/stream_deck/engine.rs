//! The thread that drives the device: it shows the keys, listens to them
//! and has their actions done, whether the window is there or not. The page
//! works on the same state.

use super::audio::{self, Music, Players};
use super::draw::{self, Face, Pictures, Wall};
use super::host::{self, Host, Seen, Worn};
use super::model::{Action, Bright, Config, Hold, Key, Media, Mixer, Place, PluginAction};
use super::package::{About, Plugin};
use super::pc;
use ::device::HidInterface;
use ::device::streamdeck::{self as device, Deck, Dial, Input, Keys, Kind, MOST_SLOTS, Slot};
use eframe::egui;
use i18n::tr;
use image::{Rgba, RgbaImage, imageops};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Held for longer it is a long press.
const LONG: Duration = Duration::from_millis(500);
/// Longer still, for what cannot be undone.
const VERY_LONG: Duration = Duration::from_millis(900);
/// Between two presses that are one double press.
const DOUBLE: Duration = Duration::from_millis(300);
const ALERT: Duration = Duration::from_secs(2);
const SAVE_AFTER: Duration = Duration::from_millis(700);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Absent,
    /// The user does not want the app to drive it.
    Off,
    /// Elgato's program is running, and drives it.
    Elgato,
    Ours,
    Failed(String),
}

/// What the other devices of the app are asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The place of a mute button of the GoXLR Mini: its faders, then the
    /// microphone.
    Mixer(usize),
    HeadsetUse,
    HeadsetMute,
}

/// How the other devices of the app are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Others {
    pub mixer: Option<[bool; 4]>,
    pub headset_in_use: bool,
    pub headset_muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Timer {
    Until(Instant),
    /// Stopped with this much left.
    Left(Duration),
}

impl Timer {
    fn left(self) -> Duration {
        match self {
            Timer::Until(end) => end.saturating_duration_since(Instant::now()),
            Timer::Left(left) => left,
        }
    }
}

/// "4:59", "1:00:00".
pub fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub struct State {
    pub config: Config,
    pub place: Place,
    pub link: Link,
    pub firmware: Option<String>,
    pub pressed: [bool; MOST_SLOTS],
    pub asleep: bool,
    pub others: Others,
    pub virtual_open: bool,
    pub asks: Vec<Ask>,
    /// What went wrong, still to be told.
    pub trouble: Option<String>,
    timers: HashMap<u64, Timer>,
    /// How far the actions made of steps are, by key.
    progress: HashMap<u64, u8>,
    alerts: HashMap<u64, Instant>,
    /// Keys whose plugin says that it went well.
    fine: HashMap<u64, Instant>,
    pub plugins: Vec<Arc<Plugin>>,
    /// Those that cannot be used, and why.
    pub unusable: Vec<(String, String)>,
    /// Grows each time the plugins are read.
    pub plugin_load: u32,
    /// What they put on the keys, by action.
    pub worn: HashMap<u64, Worn>,
    /// The user has seen the pages of the device.
    pub viewed: bool,
    music: Option<Music>,
    cover: Option<String>,
    changed: Option<Instant>,
}

impl State {
    fn new(config: Config) -> Self {
        Self {
            place: config.start(),
            config,
            link: Link::Absent,
            firmware: None,
            pressed: [false; MOST_SLOTS],
            asleep: false,
            others: Others::default(),
            virtual_open: false,
            asks: Vec::new(),
            trouble: None,
            timers: HashMap::new(),
            progress: HashMap::new(),
            alerts: HashMap::new(),
            fine: HashMap::new(),
            plugins: Vec::new(),
            unusable: Vec::new(),
            plugin_load: 0,
            worn: HashMap::new(),
            viewed: false,
            music: None,
            cover: None,
            changed: None,
        }
    }

    /// The configuration changed: it will be saved.
    pub fn changed(&mut self) {
        self.config.mend();
        self.place = self.config.valid(&self.place);
        self.changed = Some(Instant::now());
    }

    /// Which of its looks a key has now.
    pub fn key_state(&self, key: &Key) -> usize {
        let music = |f: fn(&Music) -> bool| self.music.as_ref().is_some_and(f);
        let on = match &key.action {
            Action::Shuffle => music(|m| m.shuffle),
            Action::Repeat => music(|m| m.repeat),
            Action::Multimedia {
                key: Media::PlayPause,
            } => music(|m| m.playing),
            Action::MixerMute { what } => self.others.mixer.is_some_and(|m| m[place_of(*what)]),
            Action::HeadsetUse => self.others.headset_in_use,
            Action::HeadsetMute => self.others.headset_muted,
            _ => return key.state.min(key.looks.len() - 1),
        };
        usize::from(on).min(key.looks.len() - 1)
    }

    /// A sign over a key, for a while.
    pub fn mark(&mut self, key: u64, good: bool, time: Duration) {
        let marks = if good {
            &mut self.fine
        } else {
            &mut self.alerts
        };
        marks.insert(key, Instant::now() + time);
    }

    /// The plugins are of use: the device is here, or its keys are looked at.
    pub fn runs_plugins(&self) -> bool {
        self.link == Link::Ours || (self.viewed && self.link != Link::Off)
    }

    /// The plugin of an action, and what it says of it.
    pub fn plugin_of(&mut self, id: u64) -> Option<(&Arc<Plugin>, &About)> {
        let action = self.config.held(id)?.action.action.clone();
        let mut all = self.plugins.iter();
        all.find_map(|p| Some((p, p.action(&action)?)))
    }

    pub fn set_plugins(&mut self, load: u32, good: Vec<Plugin>, bad: Vec<(String, String)>) {
        self.plugin_load = load;
        self.plugins = good.into_iter().map(Arc::new).collect();
        self.unusable = bad;
        let before = self.config.clone();
        for (_, key) in self.config.keys_all() {
            for action in key.action.plugins_mut() {
                let found =
                    (self.plugins.iter()).find_map(|p| Some((p, p.action(&action.action)?)));
                if let Some((plugin, about)) = found {
                    plugin.describe(about, action);
                }
            }
        }
        if self.config != before {
            self.changed();
        }
    }

    /// The actions of plugins in the place in view.
    pub fn seen(&self) -> Vec<Seen> {
        let slots = 0..self.config.kind.slots();
        let keys = slots.filter_map(|s| Some((s, self.config.key(&self.place, s)?.0)));
        keys.flat_map(|(slot, key)| {
            let alone = matches!(key.action, Action::Plugin(_));
            let state = key.state.min(key.looks.len() - 1);
            key.action.plugins().into_iter().map(move |p| Seen {
                context: p.id,
                plugin: p.plugin.clone(),
                action: p.action.clone(),
                slot,
                alone,
                state,
                look: key.looks[state].clone(),
            })
        })
        .collect()
    }

    /// What the plugin put on the key, where the user put nothing.
    fn dress(&self, action: &PluginAction, state: usize, face: &mut Face) {
        let Some(look) = &mut face.look else { return };
        let worn = self.worn.get(&action.id);
        let about = self.plugins.iter().find_map(|p| p.action(&action.action));
        let usual = about.and_then(|a| a.states.get(state));
        if look.image.is_none() && look.glyph.is_none() {
            let usual = || {
                usual.filter(|s| !s.image.is_empty())?;
                Some(host::usual_picture(self.plugin_load, &action.action, state))
            };
            let set = worn.and_then(|w| w.images.get(&state).cloned());
            face.lent = set.or_else(usual);
        }
        if look.title.is_empty() {
            let set = worn.and_then(|w| w.titles.get(&state).cloned());
            look.title = set.unwrap_or_else(|| usual.map(|s| s.title.clone()).unwrap_or_default());
        }
    }

    /// The part of a picture behind all the keys that is behind this one.
    fn wall(&self, name: Option<&String>, slot: usize) -> Option<Wall> {
        let (kind, turns) = (self.config.kind, self.config.turns);
        let name = name.filter(|_| slot < kind.keys())?;
        Some(Wall {
            name: name.clone(),
            at: kind.seen_at(slot, turns),
            grid: kind.grid(turns),
        })
    }

    /// What is on the key at `slot` of the place in view.
    pub fn face(&self, slot: usize) -> Face {
        self.face_in(slot, None)
    }

    /// The same in one of its states, whatever the one it is in.
    pub fn face_in(&self, slot: usize, state: Option<usize>) -> Face {
        let background = self.config.page(&self.place).background.as_ref();
        let mut face = Face {
            wall: self.wall(background, slot),
            ..Face::default()
        };
        let Some((key, _)) = self.config.key(&self.place, slot) else {
            return face;
        };
        let state = state.unwrap_or_else(|| self.key_state(key));
        let state = state.min(key.looks.len() - 1);
        face.glyph = key.action.glyph(state);
        face.look = Some(key.looks[state].clone());
        if let Some(sign) = key.looks[state].glyph {
            face.glyph = sign;
        }
        face.words = match &key.action {
            Action::Timer { seconds, .. } => {
                let left = self.timers.get(&key.id).map(|t| t.left());
                // Rounded up: it starts from the whole time.
                let left = left.map(|l| l.as_millis().div_ceil(1000) as u64);
                Some(clock(left.unwrap_or(u64::from(*seconds))))
            }
            Action::PageIndicator => {
                let pages = self.config.profile(self.place.profile).pages.len();
                Some(format!("{}/{pages}", self.place.page + 1))
            }
            Action::GoToPage { page } => Some((page + 1).to_string()),
            _ => None,
        };
        if key.action == Action::Cover {
            face.lent = self.cover.clone();
        }
        if let Action::Plugin(action) = &key.action {
            self.dress(action, state, &mut face);
        }
        if self.config.show_progress {
            face.progress = self.progress.get(&key.id).copied();
        }
        face.alert = self.alerts.contains_key(&key.id);
        face.fine = self.fine.contains_key(&key.id);
        face
    }

    /// What is on the device: the keys, or what it shows while it sleeps.
    fn shown(&self, slot: usize) -> Face {
        if !self.asleep {
            return self.face(slot);
        }
        Face {
            wall: self.wall(self.config.screensaver.as_ref(), slot),
            ..Face::default()
        }
    }

    /// What is on each screen of the device.
    fn screens(&self) -> Vec<Screen> {
        let kind = self.config.kind;
        if kind.screen.is_none() {
            return Vec::new();
        }
        let key = |slot| Screen::Key(slot, Box::new(self.shown(slot)));
        let mut all: Vec<Screen> = (0..kind.keys()).map(key).collect();
        if kind.strip.is_some() {
            all.extend((0..kind.dials).map(|dial| {
                let parts = [Dial::Left, Dial::Press, Dial::Right];
                let slots = parts.map(|p| kind.number_of(Slot::Dial(dial, p)));
                let faces = slots.map(|s| self.shown(s.unwrap_or(usize::MAX)));
                Screen::Dial(dial, Box::new(faces))
            }));
        }
        if kind.bar.is_some() {
            let profile = self.config.profile(self.place.profile);
            let words = match (self.asleep, profile.pages.len()) {
                (true, _) => String::new(),
                (false, 1) => profile.name.clone(),
                (false, n) => format!("{} · {}/{n}", profile.name, self.place.page + 1),
            };
            all.push(Screen::Bar(words));
        }
        all
    }

    /// Some key in view follows the music.
    fn wants_music(&self) -> bool {
        let page = self.config.page(&self.place).keys.values();
        let pinned = self.config.profile(self.place.profile).pinned.values();
        page.chain(pinned).any(|k| {
            matches!(
                k.action,
                Action::Cover
                    | Action::Shuffle
                    | Action::Repeat
                    | Action::Multimedia {
                        key: Media::PlayPause
                    }
            )
        })
    }

    pub fn go(&mut self, place: Place) {
        self.place = self.config.valid(&place);
    }

    /// Pages go round.
    fn turn_page(&mut self, by: isize) {
        let pages = self.config.profile(self.place.profile).pages.len() as isize;
        let page = (self.place.page as isize + by).rem_euclid(pages) as usize;
        self.go(Place {
            page,
            folders: Vec::new(),
            ..self.place.clone()
        });
    }
}

fn place_of(what: Mixer) -> usize {
    Mixer::ALL.iter().position(|m| *m == what).unwrap_or(0)
}

pub struct Shared {
    state: Mutex<State>,
    pub pictures: Pictures,
    pub host: Host,
    /// The window, once there is one.
    ctx: OnceLock<egui::Context>,
    players: Players,
    stop: AtomicBool,
}

impl Shared {
    pub fn new(config: Config, images: PathBuf, host: Host) -> Self {
        Self {
            state: Mutex::new(State::new(config)),
            pictures: Pictures::new(images),
            host,
            ctx: OnceLock::new(),
            players: Players::default(),
            stop: AtomicBool::new(false),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn repaint(&self) {
        if let Some(ctx) = self.ctx.get() {
            ctx.request_repaint();
        }
    }
}

/// A screen of the device, and what is on it.
#[derive(Hash)]
enum Screen {
    Key(usize, Box<Face>),
    /// The part of the strip above a dial: what it does turned to the left,
    /// pressed, turned to the right.
    Dial(usize, Box<[Face; 3]>),
    Bar(String),
}

impl Screen {
    fn time(&mut self, pictures: &Pictures, ms: u64) {
        match self {
            Screen::Key(_, face) => {
                face.time(pictures, ms);
            }
            Screen::Dial(_, faces) => faces.iter_mut().for_each(|f| {
                f.time(pictures, ms);
            }),
            Screen::Bar(_) => {}
        }
    }

    /// What it shows, wherever it is: two equal ones have the same file.
    fn sum(&self, turns: u8) -> u64 {
        let mut hasher = DefaultHasher::new();
        turns.hash(&mut hasher);
        match self {
            Screen::Key(_, face) => face.hash(&mut hasher),
            Screen::Dial(_, faces) => faces.hash(&mut hasher),
            Screen::Bar(words) => words.hash(&mut hasher),
        }
        hasher.finish()
    }

    /// The file for the device.
    fn file(&self, kind: &Kind, turns: u8, pictures: &Pictures) -> Vec<u8> {
        let image = match self {
            Screen::Key(_, face) => {
                let (w, h) = kind.screen.unwrap_or((1, 1));
                let upright = face.paint(pictures, w.min(h) as u32);
                let turned = match turns {
                    1 => imageops::rotate270(&upright),
                    2 => imageops::rotate180(&upright),
                    3 => imageops::rotate90(&upright),
                    _ => upright,
                };
                on_screen(turned, (w, h), face)
            }
            Screen::Dial(_, faces) => {
                let (w, h) = part_of_strip(kind);
                let mut out = RgbaImage::from_pixel(w as u32, h as u32, Rgba([0, 0, 0, 255]));
                for (i, face) in faces.iter().enumerate() {
                    if face.look.is_none() {
                        continue;
                    }
                    let side = if i == 1 { h * 4 / 5 } else { h * 9 / 20 };
                    let middle = [w * 7 / 50, w / 2, w * 43 / 50][i];
                    let (x, y) = (middle - side / 2, (h - side) / 2);
                    let small = face.paint(pictures, side as u32);
                    imageops::overlay(&mut out, &small, x as i64, y as i64);
                }
                out
            }
            Screen::Bar(words) => {
                let (w, h) = kind.bar.unwrap_or((1, 1));
                draw::banner(words, w as u32, h as u32)
            }
        };
        let size = (image.width() as usize, image.height() as usize);
        let rgb = image::DynamicImage::ImageRgba8(image).into_rgb8();
        let points = kind.mounted(rgb.as_raw(), size);
        if kind.wants_bitmaps() {
            return device::bitmap(&points);
        }
        let mut out = Vec::new();
        let (w, h) = (points.size.0 as u32, points.size.1 as u32);
        let done = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode(
            &points.rgb,
            w,
            h,
            image::ExtendedColorType::Rgb8,
        );
        if let Err(e) = done {
            tracing::warn!(error = %e, "stream deck: picture not made");
        }
        out
    }

    fn send(&self, deck: &mut Deck, kind: &Kind, file: &[u8]) -> Result<(), String> {
        match self {
            Screen::Key(slot, _) => deck.picture(*slot, file),
            Screen::Dial(dial, _) => {
                let size = part_of_strip(kind);
                deck.strip(dial * size.0, size, file)
            }
            Screen::Bar(_) => deck.bar(file),
        }
    }
}

/// The room of a dial on the strip.
fn part_of_strip(kind: &Kind) -> (usize, usize) {
    let (w, h) = kind.strip.unwrap_or((1, 1));
    (w / kind.dials.max(1), h)
}

/// In the middle of a screen that is not a square, on its own colour.
fn on_screen(image: RgbaImage, (w, h): (usize, usize), face: &Face) -> RgbaImage {
    let (w, h) = (w as u32, h as u32);
    if image.dimensions() == (w, h) {
        return image;
    }
    let [r, g, b] = face.look.as_ref().map_or([0; 3], |l| l.background);
    let mut out = RgbaImage::from_pixel(w, h, Rgba([r, g, b, 255]));
    let (x, y) = ((w - image.width()) / 2, (h - image.height()) / 2);
    imageops::overlay(&mut out, &image, x.into(), y.into());
    out
}

/// Each model has its settings in a file of its own.
fn file_of(first: &Path, kind: &Kind) -> PathBuf {
    if kind == <&Kind>::default() {
        return first.to_owned();
    }
    first.with_file_name(format!("streamdeck-{}.json", kind.id))
}

pub enum Event {
    /// Something was done on the device.
    Input(Input),
    /// From the window: one key pressed or released.
    Press(usize, bool),
    /// The device does not answer any more.
    Lost,
    /// Some device came or went.
    Plugged,
}

pub struct Engine {
    pub shared: Arc<Shared>,
    pub tx: Sender<Event>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Engine {
    pub fn start(ctx: egui::Context, paths: &common::AppPaths) -> Self {
        let file = paths.streamdeck_file();
        let config = Config::load(&file, Default::default()).unwrap_or_default();
        let host = Host::new(
            paths.streamdeck_plugins_dir(),
            paths.streamdeck_browser_dir(),
        );
        let shared = Arc::new(Shared::new(config, paths.streamdeck_images_dir(), host));
        let _ = shared.ctx.set(ctx.clone());
        if let Err(e) = host::listen(shared.clone()) {
            tracing::error!(error = %e, "stream deck: no line for the plugins");
        }
        let (tx, rx) = mpsc::channel();
        let hands = Hands {
            shared: shared.clone(),
            ctx,
        };
        let work = Work {
            hands: hands.clone(),
            tx: tx.clone(),
            file,
            deck: None,
            shown: HashMap::new(),
            next: 0,
            made: HashMap::new(),
            brightness: None,
            down: HashMap::new(),
            tapped: HashMap::new(),
            last: Instant::now(),
            began: Instant::now(),
            chosen: None,
            seen: Vec::new(),
        };
        let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
            std::thread::Builder::new()
                .name(name.into())
                .spawn(f)
                .inspect_err(|e| tracing::error!(error = %e, name, "thread not started"))
                .ok()
        };
        let mut threads = Vec::new();
        threads.extend(spawn("streamdeck", Box::new(move || work.run(&rx))));
        let tended = shared.clone();
        let tend = Box::new(move || host::tend(&tended));
        threads.extend(spawn("streamdeck-plugins", tend));
        spawn("streamdeck-music", Box::new(move || hands.follow_music()));
        Self {
            shared,
            tx,
            threads,
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Does the actions.
#[derive(Clone)]
pub struct Hands {
    shared: Arc<Shared>,
    ctx: egui::Context,
}

impl Hands {
    /// On a thread of its own: some actions take their time.
    fn act(&self, id: u64, action: Action) {
        let hands = self.clone();
        std::thread::spawn(move || {
            pc::start_thread();
            if let Err(e) = hands.perform(id, &action) {
                let mut state = hands.shared.lock();
                state.alerts.insert(id, Instant::now() + ALERT);
                state.trouble = Some(format!("{}: {e}", action.name()));
            }
            hands.shared.lock().progress.remove(&id);
            hands.ctx.request_repaint();
        });
    }

    fn steps(&self, id: u64, steps: &[Action]) -> Result<(), String> {
        for (i, step) in steps.iter().enumerate() {
            let done = (i * 100 / steps.len()) as u8;
            self.shared.lock().progress.insert(id, done);
            self.perform(id, step)?;
        }
        Ok(())
    }

    /// The state a key with two is in; the next press finds the other.
    fn flip(&self, id: u64) -> usize {
        let mut state = self.shared.lock();
        let Some(key) = state.config.find_key(id) else {
            return 0;
        };
        let now = key.state.min(1);
        key.state = 1 - now;
        state.changed();
        now
    }

    fn ask(&self, ask: Ask) {
        self.shared.lock().asks.push(ask);
        self.ctx.request_repaint();
    }

    /// Tells a plugin of a press on a key of its own.
    fn plugin_key(&self, context: u64, down: bool) {
        let mut state = self.shared.lock();
        let Some(held) = state.config.held(context) else {
            return;
        };
        let message = held.message(if down { "keyDown" } else { "keyUp" });
        let (key, plugin) = (held.key, held.action.plugin.clone());
        let flips = held.alone && held.action.automatic && held.action.states == 2;
        let name = held.action.name.clone();
        if !self.shared.host.send(&plugin, &message) {
            if down {
                state.mark(key, false, ALERT);
                state.trouble = Some(format!("{name}: {}", host::not_running()));
            }
        } else if !down
            && flips
            && let Some(key) = state.config.find_key(key)
        {
            key.state = 1 - key.state.min(1);
            state.changed();
        }
    }

    fn perform(&self, id: u64, action: &Action) -> Result<(), String> {
        match action {
            // A step of another action: pressed and released.
            Action::Plugin(p) => {
                for event in ["keyDown", "keyUp"] {
                    let mut state = self.shared.lock();
                    let held = state.config.held(p.id);
                    let message = held.map(|h| h.message(event));
                    let host = &self.shared.host;
                    if !message.is_some_and(|m| host.send(&p.plugin, &m)) {
                        return Err(host::not_running());
                    }
                    drop(state);
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
            Action::Multi { steps } => self.steps(id, steps)?,
            Action::MultiSwitch { steps } => self.steps(id, &steps[self.flip(id)])?,
            Action::Random { steps } => {
                if let Some(i) = audio::chance(steps.len()) {
                    self.perform(id, &steps[i])?;
                }
            }
            // The press is told apart before coming here.
            Action::Logic { .. } => {}
            Action::Delay { ms } => {
                let end = Instant::now() + Duration::from_millis(u64::from(*ms));
                while Instant::now() < end && !self.shared.stopping() {
                    let left = end.saturating_duration_since(Instant::now());
                    std::thread::sleep(left.min(Duration::from_millis(100)));
                }
            }
            Action::Folder { id } => {
                let mut state = self.shared.lock();
                let mut place = state.place.clone();
                place.folders.push(*id);
                state.go(place);
            }
            Action::Back => {
                self.shared.lock().place.folders.pop();
            }
            Action::Profile { id, page } => {
                let mut state = self.shared.lock();
                if state.config.profiles.iter().any(|p| p.id == *id) {
                    state.go(Place {
                        profile: *id,
                        page: page.unwrap_or(0),
                        folders: Vec::new(),
                    });
                }
            }
            Action::PreviousPage => self.shared.lock().turn_page(-1),
            Action::NextPage => self.shared.lock().turn_page(1),
            Action::GoToPage { page } => {
                let mut state = self.shared.lock();
                let place = Place {
                    page: *page,
                    folders: Vec::new(),
                    ..state.place.clone()
                };
                state.go(place);
            }
            Action::PageIndicator => {}
            Action::PlayAudio(sound) => {
                let players = &self.shared.players;
                players.press(id, sound).map_err(|e| e.message())?;
            }
            Action::StopAudio => self.shared.players.stop_all(),
            Action::Timer { seconds, .. } => {
                let mut state = self.shared.lock();
                let whole = Duration::from_secs(u64::from(*seconds));
                let next = match state.timers.get(&id) {
                    Some(running @ Timer::Until(_)) => Timer::Left(running.left()),
                    Some(Timer::Left(left)) => Timer::Until(Instant::now() + *left),
                    None => Timer::Until(Instant::now() + whole),
                };
                state.timers.insert(id, next);
            }
            Action::Brightness { to } => {
                let mut state = self.shared.lock();
                let now = state.config.brightness;
                state.config.brightness = match to {
                    Bright::Up => now.saturating_add(10).min(100),
                    // Never dark: it would look broken.
                    Bright::Down => now.saturating_sub(10).max(5),
                    Bright::Max => 100,
                    Bright::High => 75,
                    Bright::Medium => 50,
                    Bright::Low => 25,
                    Bright::Min => 5,
                };
                state.changed();
            }
            Action::Sleep => self.shared.lock().asleep = true,
            Action::VirtualDeck => {
                let mut state = self.shared.lock();
                state.virtual_open = !state.virtual_open;
            }
            Action::Website { url, browser } => pc::website(url, *browser)?,
            Action::Hotkey { keys } => {
                for keys in keys.iter().filter(|k| !k.is_empty()) {
                    pc::tap(*keys);
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
            Action::HotkeySwitch { keys } => pc::tap(keys[self.flip(id)]),
            Action::Open { path, arguments } => pc::open(path, arguments)?,
            Action::OpenApp { id, exe, front, .. } => pc::open_app(id, exe, *front)?,
            Action::Close { path, force } => pc::close(path, *force),
            Action::Text { text, paste, enter } => {
                if *paste {
                    pc::paste_text(text);
                } else {
                    pc::type_text(text);
                }
                if *enter {
                    pc::key(0x0D, true);
                    pc::key(0x0D, false);
                }
            }
            Action::Multimedia { key } => pc::media(*key),
            Action::Cover => pc::media(Media::PlayPause),
            Action::Shuffle => {
                audio::toggle_shuffle();
            }
            Action::Repeat => {
                audio::toggle_repeat();
            }
            Action::MixerMute { what } => self.ask(Ask::Mixer(place_of(*what))),
            Action::HeadsetUse => self.ask(Ask::HeadsetUse),
            Action::HeadsetMute => self.ask(Ask::HeadsetMute),
        }
        Ok(())
    }

    /// Asks Windows about the music, while some key shows it.
    fn follow_music(&self) {
        pc::start_thread();
        let mut covered = String::new();
        while !self.shared.stopping() {
            std::thread::sleep(Duration::from_millis(700));
            if !self.shared.lock().wants_music() {
                continue;
            }
            let music = audio::music();
            let title = music.as_ref().map(|m| m.title.clone()).unwrap_or_default();
            let mut cover = None;
            if title != covered {
                let name = format!("cover:{title}");
                let bytes = audio::cover();
                let lent = bytes.is_some_and(|b| self.shared.pictures.lend(&name, &b));
                // Some programs give it a moment after the title.
                if lent || title.is_empty() {
                    self.shared.pictures.forget(&format!("cover:{covered}"));
                    covered = title;
                    cover = Some(lent.then_some(name));
                }
            }
            let mut state = self.shared.lock();
            if let Some(cover) = cover {
                state.cover = cover;
            }
            state.music = music;
        }
    }
}

/// A key held down.
struct Down {
    key: Key,
    since: Instant,
    /// Nothing is left to do when it is released.
    done: bool,
}

struct Work {
    hands: Hands,
    tx: Sender<Event>,
    /// That of the Mini; the others are beside it.
    file: PathBuf,
    deck: Option<Open>,
    /// What each screen shows, by its place among them.
    shown: HashMap<usize, u64>,
    /// The screen whose turn it is to be sent, if it changed.
    next: usize,
    /// Pictures ready for the device, by what they show.
    made: HashMap<u64, Vec<u8>>,
    brightness: Option<u8>,
    down: HashMap<usize, Down>,
    /// Pressed once: a second press may follow.
    tapped: HashMap<usize, (Key, Instant)>,
    /// The last time a key was touched.
    last: Instant,
    began: Instant,
    /// The profile chosen for the program in front, and the one before it.
    chosen: Option<(u64, u64)>,
    /// The actions the plugins were told are in view.
    seen: Vec<Seen>,
}

struct Open {
    deck: Deck,
    /// Told to stop when the device is let go.
    listening: Arc<AtomicBool>,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.listening.store(false, Ordering::Relaxed);
    }
}

impl Work {
    fn run(mut self, rx: &Receiver<Event>) {
        pc::start_thread();
        let tx = self.tx.clone();
        let _watch = device::watch(move || {
            let _ = tx.send(Event::Plugged);
        });
        let mut look_at = Some(Instant::now());
        let (mut check_at, mut front_at) = (Instant::now(), Instant::now());
        let mut there: Option<(HidInterface, &'static Kind)> = None;
        while !self.hands.shared.stopping() {
            let mut more = self.show();
            let wait = Duration::from_millis(if more { 0 } else { 15 });
            loop {
                match rx.recv_timeout(if more { Duration::ZERO } else { wait }) {
                    Ok(Event::Input(Input::Slots(slots))) => {
                        for (slot, down) in slots {
                            self.touch(slot, down);
                        }
                    }
                    Ok(Event::Input(Input::Pages(by))) => self.pass(by),
                    Ok(Event::Press(slot, down)) => self.touch(slot, down),
                    Ok(Event::Lost) => {
                        self.deck = None;
                        self.let_go();
                        look_at = Some(Instant::now() + Duration::from_millis(500));
                    }
                    // Windows says it once for each part of a device.
                    Ok(Event::Plugged) => {
                        look_at = Some(Instant::now() + Duration::from_millis(400));
                    }
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                more = true;
            }
            self.hold();
            host::show(&self.hands.shared, &mut self.seen);
            let now = Instant::now();
            if look_at.is_some_and(|t| t <= now) {
                look_at = None;
                let mut all = device::find().unwrap_or_else(|e| {
                    tracing::warn!(error = %e, "stream deck: devices not listed");
                    Vec::new()
                });
                // With more than one, the one there was stays.
                let same = |(i, _): &(HidInterface, _)| {
                    there.as_ref().is_some_and(|(t, _)| t.path == i.path)
                };
                let at = all.iter().position(same).unwrap_or(0);
                there = (at < all.len()).then(|| all.swap_remove(at));
                check_at = now;
            }
            if check_at <= now {
                check_at = now + Duration::from_secs(2);
                self.check(there.as_ref());
            }
            if front_at <= now {
                front_at = now + Duration::from_millis(500);
                self.follow_program();
            }
            self.keep_time();
            self.save(false);
        }
        if let Some(open) = &mut self.deck {
            let _ = open.deck.show_logo();
        }
        self.let_go();
        self.hands.shared.players.stop_all();
        self.save(true);
    }

    /// The device went with keys held down, and nobody will tell of their
    /// release: a shortcut must not stay pressed in Windows.
    fn let_go(&mut self) {
        for (_, down) in self.down.drain() {
            match &down.key.action {
                Action::Hotkey { keys } if keys.len() == 1 => pc::shortcut(keys[0], false),
                Action::Plugin(p) => self.hands.plugin_key(p.id, false),
                _ => {}
            }
        }
        self.hands.shared.lock().pressed = [false; MOST_SLOTS];
    }

    /// Takes the device, or lets it go.
    fn check(&mut self, there: Option<&(HidInterface, &'static Kind)>) {
        if let Some((_, kind)) = there {
            self.change_to(kind);
        }
        let enabled = self.hands.shared.lock().config.enabled;
        let link = match there {
            None => Link::Absent,
            Some(_) if !enabled => Link::Off,
            Some(_) if !device::elgato_program().is_empty() => Link::Elgato,
            Some(_) if self.deck.is_some() => Link::Ours,
            Some((iface, kind)) => match self.open(iface, kind) {
                Ok(()) => Link::Ours,
                Err(e) => Link::Failed(e),
            },
        };
        if link != Link::Ours
            && let Some(mut open) = self.deck.take()
        {
            self.let_go();
            if link == Link::Off {
                let _ = open.deck.show_logo();
            }
        }
        let mut state = self.hands.shared.lock();
        if state.link != link {
            tracing::info!(?link, "stream deck");
            state.link = link;
            state.pressed = [false; MOST_SLOTS];
            drop(state);
            self.hands.ctx.request_repaint();
        }
    }

    /// Takes up the settings of another model, and puts away those there
    /// were.
    fn change_to(&mut self, kind: &'static Kind) {
        if self.hands.shared.lock().config.kind == kind {
            return;
        }
        self.let_go();
        self.save(true);
        self.deck = None;
        let config = Config::load(&file_of(&self.file, kind), kind);
        let config = config.unwrap_or_else(|| Config::of(kind));
        {
            let mut state = self.hands.shared.lock();
            state.place = config.start();
            state.config = config;
            state.pressed = [false; MOST_SLOTS];
            state.firmware = None;
            state.asleep = false;
            state.timers.clear();
            tracing::info!(model = kind.name, "stream deck");
        }
        self.tapped.clear();
        self.made.clear();
        self.chosen = None;
        self.hands.shared.host.set_kind(kind);
        self.hands.ctx.request_repaint();
    }

    fn open(&mut self, iface: &HidInterface, kind: &'static Kind) -> Result<(), String> {
        let mut deck = Deck::open(iface, kind)?;
        let mut keys = Keys::open(iface, kind)?;
        self.hands.shared.lock().firmware = deck.firmware();
        let listening = Arc::new(AtomicBool::new(true));
        let (going, tx) = (listening.clone(), self.tx.clone());
        std::thread::spawn(move || {
            while going.load(Ordering::Relaxed) {
                let event = match keys.read(Duration::from_millis(250)) {
                    Ok(Some(input)) => Event::Input(input),
                    Ok(None) => continue,
                    Err(_) => Event::Lost,
                };
                let lost = matches!(event, Event::Lost);
                if tx.send(event).is_err() || lost {
                    break;
                }
            }
        });
        self.deck = Some(Open { deck, listening });
        self.shown.clear();
        self.brightness = None;
        self.last = Instant::now();
        Ok(())
    }

    /// Sends the brightness and one picture, if they changed; whether there
    /// is more to send.
    fn show(&mut self) -> bool {
        let Some(open) = &mut self.deck else {
            return false;
        };
        let shared = &self.hands.shared;
        let (mut screens, kind, turns, brightness) = {
            let state = shared.lock();
            // Asleep with nothing to show, it is dark.
            let dark = state.asleep && state.config.screensaver.is_none();
            let brightness = if dark { 0 } else { state.config.brightness };
            let config = &state.config;
            (state.screens(), config.kind, config.turns, brightness)
        };
        let mut sent = Ok(());
        if self.brightness != Some(brightness) {
            sent = open.deck.brightness(brightness);
            self.brightness = Some(brightness);
        }
        let ms = self.began.elapsed().as_millis() as u64;
        for screen in &mut screens {
            screen.time(&shared.pictures, ms);
        }
        let sums: Vec<u64> = screens.iter().map(|s| s.sum(turns)).collect();
        let n = screens.len();
        let old = |i: &usize| self.shown.get(i) != Some(&sums[*i]);
        let mut old = (0..n).map(|i| (i + self.next) % n).filter(old);
        let (first, more) = (old.next(), old.next().is_some());
        if let Some(i) = first
            && sent.is_ok()
        {
            // Enough for the animations of a page.
            if self.made.len() > 900 {
                self.made.clear();
            }
            let screen = &screens[i];
            let file = self
                .made
                .entry(sums[i])
                .or_insert_with(|| screen.file(kind, turns, &shared.pictures));
            sent = screen.send(&mut open.deck, kind, file);
            // Those after it have their turn first the next time.
            self.next = i + 1;
            self.shown.insert(i, sums[i]);
        }
        if let Err(e) = sent {
            tracing::warn!(error = %e, "stream deck: picture not sent");
            let _ = self.tx.send(Event::Lost);
            self.deck = None;
            return false;
        }
        more
    }

    /// A finger passed over the strip.
    fn pass(&mut self, by: isize) {
        self.last = Instant::now();
        let mut state = self.hands.shared.lock();
        if !std::mem::take(&mut state.asleep) {
            state.turn_page(by);
        }
        drop(state);
        self.hands.ctx.request_repaint();
    }

    fn touch(&mut self, slot: usize, down: bool) {
        if slot >= MOST_SLOTS {
            return;
        }
        let shared = self.hands.shared.clone();
        let mut state = shared.lock();
        if state.pressed[slot] == down {
            return;
        }
        state.pressed[slot] = down;
        self.last = Instant::now();
        if !down {
            drop(state);
            self.release(slot);
        } else if std::mem::take(&mut state.asleep) {
            // It only wakes up.
        } else if let Some((key, _)) = state.config.key(&state.place, slot) {
            let key = key.clone();
            drop(state);
            self.press(slot, key);
        }
        self.hands.ctx.request_repaint();
    }

    fn press(&mut self, slot: usize, key: Key) {
        let mut done = false;
        match &key.action {
            // Down for as long as the key is.
            Action::Hotkey { keys } if keys.len() == 1 => pc::shortcut(keys[0], true),
            Action::Logic { steps } => {
                let same = |(k, _): &(Key, Instant)| k.id == key.id;
                if self.tapped.get(&slot).is_some_and(same)
                    && self.tapped.remove(&slot).is_some()
                    && let Some(step) = &steps[1]
                {
                    self.hands.act(key.id, (**step).clone());
                    done = true;
                }
            }
            Action::Timer { .. } => {}
            Action::OpenApp { hold, .. } if *hold != Hold::None => {}
            // It is told of the release too.
            Action::Plugin(p) => self.hands.plugin_key(p.id, true),
            action => self.hands.act(key.id, action.clone()),
        }
        let since = Instant::now();
        self.down.insert(slot, Down { key, since, done });
    }

    fn release(&mut self, slot: usize) {
        let Some(down) = self.down.remove(&slot) else {
            return;
        };
        let key = down.key;
        match &key.action {
            Action::Hotkey { keys } if keys.len() == 1 => pc::shortcut(keys[0], false),
            _ if down.done => {}
            Action::Plugin(p) => self.hands.plugin_key(p.id, false),
            Action::Logic { steps } => {
                if steps[1].is_some() {
                    self.tapped.insert(slot, (key, Instant::now()));
                } else if let Some(step) = &steps[0] {
                    self.hands.act(key.id, (**step).clone());
                }
            }
            Action::OpenApp { hold, .. } if *hold != Hold::None => {
                self.hands.act(key.id, key.action.clone());
            }
            Action::Timer { .. } => self.hands.act(key.id, key.action.clone()),
            _ => {}
        }
    }

    /// Long presses, and presses no second one followed.
    fn hold(&mut self) {
        let hands = &self.hands;
        for down in self.down.values_mut().filter(|d| !d.done) {
            let held = down.since.elapsed();
            let id = down.key.id;
            match &down.key.action {
                Action::Logic { steps } if held >= LONG => {
                    if let Some(step) = &steps[2] {
                        hands.act(id, (**step).clone());
                        down.done = true;
                    }
                }
                Action::OpenApp { exe, hold, .. } if held >= VERY_LONG && *hold != Hold::None => {
                    let close = Action::Close {
                        path: exe.clone(),
                        force: *hold == Hold::Kill,
                    };
                    hands.act(id, close);
                    down.done = true;
                }
                Action::Timer { .. } if held >= VERY_LONG => {
                    hands.shared.lock().timers.remove(&id);
                    down.done = true;
                }
                _ => {}
            }
        }
        self.tapped.retain(|_, (key, at)| {
            let waits = at.elapsed() < DOUBLE;
            if !waits
                && let Action::Logic { steps } = &key.action
                && let Some(step) = &steps[0]
            {
                hands.act(key.id, (**step).clone());
            }
            waits
        });
    }

    /// Timers that run out, warnings that go away, sleep.
    fn keep_time(&mut self) {
        let now = Instant::now();
        let mut state = self.hands.shared.lock();
        let over = |t: &Timer| matches!(t, Timer::Until(end) if *end <= now);
        let done: Vec<u64> = (state.timers.iter())
            .filter(|(_, t)| over(t))
            .map(|(id, _)| *id)
            .collect();
        for id in done {
            state.timers.remove(&id);
            state.alerts.insert(id, now + ALERT * 2);
            let Some(Action::Timer { alarm, file, .. }) =
                state.config.find_key(id).map(|k| k.action.clone())
            else {
                continue;
            };
            let players = self.hands.shared.players.clone();
            std::thread::spawn(move || {
                pc::start_thread();
                if let Some(file) = audio::alarm_file(alarm, &file)
                    && let Err(e) = players.play_file(id, &file, 100)
                {
                    tracing::warn!(error = %e, "timer sound");
                }
            });
        }
        state.alerts.retain(|_, end| *end > now);
        state.fine.retain(|_, end| *end > now);
        let after = Duration::from_secs(u64::from(state.config.sleep_after) * 60);
        if !after.is_zero() && !state.asleep && self.last.elapsed() >= after {
            state.asleep = true;
        }
    }

    /// The profile of the program in front, if it has one.
    fn follow_program(&mut self) {
        let Some(front) = pc::front_program() else {
            return;
        };
        let ours = std::env::current_exe().unwrap_or_default();
        // While the user works on the keys the page stays.
        if front.eq_ignore_ascii_case(&ours.to_string_lossy()) {
            return;
        }
        let mut state = self.hands.shared.lock();
        let wanted = (state.config.profiles.iter())
            .find(|p| {
                p.app
                    .as_deref()
                    .is_some_and(|a| a.eq_ignore_ascii_case(&front))
            })
            .map(|p| p.id);
        let now = state.place.profile;
        let to = match (wanted, self.chosen) {
            (Some(new), Some((old, _))) if new == old => return,
            (Some(new), before) => {
                let back = before.map_or(now, |(_, back)| back);
                self.chosen = Some((new, back));
                new
            }
            (None, Some((old, back))) => {
                self.chosen = None;
                // Another one chosen by hand meanwhile stays.
                if now != old {
                    return;
                }
                back
            }
            (None, None) => return,
        };
        if to != now {
            state.go(Place {
                profile: to,
                ..Place::default()
            });
        }
    }

    fn save(&self, now: bool) {
        let config = {
            let mut state = self.hands.shared.lock();
            if !state
                .changed
                .is_some_and(|t| now || t.elapsed() >= SAVE_AFTER)
            {
                return;
            }
            state.changed = None;
            state.config.clone()
        };
        if let Err(e) = config.save(&file_of(&self.file, config.kind)) {
            let words = tr("Tasti non salvati", "Keys not saved");
            self.hands.shared.lock().trouble = Some(format!("{words}: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::{Look, Page};
    use super::*;

    fn hands(config: Config) -> Hands {
        let folder = std::env::temp_dir().join("cygnus-deck-none");
        let host = Host::new(folder.clone(), folder.clone());
        Hands {
            shared: Arc::new(Shared::new(config, folder, host)),
            ctx: egui::Context::default(),
        }
    }

    fn key(action: Action) -> Key {
        Key::new(action, &Look::default())
    }

    #[test]
    fn pages_profiles_and_folders_are_gone_through() {
        let mut config = Config::default();
        let first = config.first;
        config.profiles[0].pages = vec![Page::default(); 3];
        let folder = config.new_folder(first);
        let hands = hands(config);
        let go = |action: Action| {
            hands.perform(0, &action).unwrap();
            hands.shared.lock().place.clone()
        };
        assert_eq!(go(Action::NextPage).page, 1);
        assert_eq!(go(Action::GoToPage { page: 9 }).page, 2);
        assert_eq!(go(Action::NextPage).page, 0);
        assert_eq!(go(Action::PreviousPage).page, 2);
        assert_eq!(go(Action::Folder { id: 5 }).folders.len(), 0);
        assert_eq!(go(Action::Folder { id: folder }).folders, [folder]);
        let back = go(Action::Back);
        assert_eq!((back.page, back.folders.len()), (2, 0));
        let page = Some(1);
        assert_eq!(go(Action::Profile { id: 7, page }).page, 2);
        assert_eq!(go(Action::Profile { id: first, page }).page, 1);
    }

    #[test]
    fn a_key_with_two_states_changes_at_each_press() {
        let mut config = Config::default();
        let place = config.start();
        let steps = [vec![Action::Sleep], vec![Action::StopAudio]];
        let switch = key(Action::MultiSwitch { steps });
        assert_eq!(switch.looks.len(), 2);
        config.put(&place, 0, switch.clone());
        let hands = hands(config);
        hands.perform(switch.id, &switch.action).unwrap();
        assert!(std::mem::take(&mut hands.shared.lock().asleep));
        assert_eq!(
            hands.shared.lock().config.key(&place, 0).unwrap().0.state,
            1
        );
        hands.perform(switch.id, &switch.action).unwrap();
        assert!(!hands.shared.lock().asleep);
        assert_eq!(
            hands.shared.lock().config.key(&place, 0).unwrap().0.state,
            0
        );
    }

    #[test]
    fn a_timer_stops_and_goes_on() {
        let mut config = Config::default();
        let place = config.start();
        let timer = key((super::super::actions::GROUPS[3].items[0].make)());
        config.put(&place, 2, timer.clone());
        let hands = hands(config);
        let words = || hands.shared.lock().face(2).words.unwrap();
        assert_eq!(words(), "5:00");
        hands.perform(timer.id, &timer.action).unwrap();
        assert!(["5:00", "4:59"].contains(&words().as_str()));
        hands.perform(timer.id, &timer.action).unwrap();
        let stopped = hands.shared.lock().timers[&timer.id];
        assert!(matches!(stopped, Timer::Left(_)));
        assert_eq!(clock(3661), "1:01:01");
    }

    #[test]
    fn brightness_never_goes_dark() {
        let hands = hands(Config::default());
        for _ in 0..20 {
            let to = Bright::Down;
            hands.perform(0, &Action::Brightness { to }).unwrap();
        }
        assert_eq!(hands.shared.lock().config.brightness, 5);
    }

    #[test]
    fn other_devices_show_on_their_keys() {
        let mut config = Config::default();
        let place = config.start();
        let mute = Action::MixerMute { what: Mixer::Mic };
        config.put(&place, 0, key(mute.clone()));
        let hands = hands(config);
        let before = hands.shared.lock().face(0);
        hands.shared.lock().others.mixer = Some([false, false, false, true]);
        assert_ne!(hands.shared.lock().face(0), before);
        hands.perform(0, &mute).unwrap();
        assert_eq!(hands.shared.lock().asks, [Ask::Mixer(3)]);
    }

    fn work(hands: &Hands) -> Work {
        Work {
            hands: hands.clone(),
            tx: mpsc::channel().0,
            file: PathBuf::new(),
            deck: None,
            shown: HashMap::new(),
            next: 0,
            made: HashMap::new(),
            brightness: None,
            down: HashMap::new(),
            tapped: HashMap::new(),
            last: Instant::now(),
            began: Instant::now(),
            chosen: None,
            seen: Vec::new(),
        }
    }

    #[test]
    fn each_model_has_its_screens_and_its_file() {
        let pictures = Pictures::new(std::env::temp_dir().join("cygnus-deck-none"));
        for kind in &device::KINDS {
            let mut config = Config::of(kind);
            let place = config.start();
            for slot in 0..kind.slots() {
                config.put(&place, slot, key(Action::Sleep));
            }
            config.turns = 1;
            let hands = hands(config);
            let screens = hands.shared.lock().screens();
            let strip = if kind.strip.is_some() { kind.dials } else { 0 };
            let bar = usize::from(kind.bar.is_some());
            let keys = if kind.screen.is_some() {
                kind.keys()
            } else {
                0
            };
            assert_eq!(screens.len(), keys + strip + bar, "{}", kind.name);
            for screen in &screens {
                let file = screen.file(kind, 1, &pictures);
                let seen = image::load_from_memory(&file).unwrap();
                let size = (seen.width() as usize, seen.height() as usize);
                let want = match screen {
                    Screen::Key(..) => kind.screen.unwrap(),
                    Screen::Dial(..) => part_of_strip(kind),
                    Screen::Bar(_) => kind.bar.unwrap(),
                };
                // On its side, it is as tall as it was wide.
                assert!(size == want || size == (want.1, want.0), "{}", kind.name);
                assert!(seen.into_rgb8().pixels().any(|p| p[0] > 100));
            }
        }
        let first = Path::new("a").join("streamdeck.json");
        assert_eq!(file_of(&first, Default::default()), first);
        let xl = file_of(&first, Kind::with_id("xl").unwrap());
        assert_eq!(xl, Path::new("a").join("streamdeck-xl.json"));
    }

    #[test]
    fn another_model_leaves_the_keys_of_the_first() {
        let folder = std::env::temp_dir().join(format!("cygnus-kinds-{}", Config::default().first));
        let mut config = Config::default();
        let place = config.start();
        config.put(&place, 5, key(Action::Sleep));
        let hands = hands(config.clone());
        let mut work = work(&hands);
        work.file = folder.join("streamdeck.json");
        hands.shared.lock().changed();
        work.change_to(Kind::with_id("plus").unwrap());
        assert!(hands.shared.lock().config.key(&place, 5).is_none());
        {
            let mut state = hands.shared.lock();
            let place = state.config.start();
            let kind = state.config.kind;
            let press = kind.number_of(Slot::Dial(3, Dial::Press)).unwrap();
            state.config.put(&place, press, key(Action::NextPage));
            state.config.profiles[0].pages.push(Page::default());
            state.changed();
            drop(state);
            // A dial works as a key does; a finger on the strip turns pages.
            work.touch(press, true);
            work.touch(press, false);
            std::thread::sleep(Duration::from_millis(80));
            assert_eq!(hands.shared.lock().place.page, 1);
            work.pass(-1);
            assert_eq!(hands.shared.lock().place.page, 0);
        }
        work.change_to(Default::default());
        assert_eq!(hands.shared.lock().config, config);
        work.change_to(Kind::with_id("plus").unwrap());
        let state = hands.shared.lock();
        assert_eq!(state.config.profiles[0].pages[0].keys.len(), 1);
        drop(state);
        assert!(folder.join("streamdeck-plus.json").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn presses_are_told_apart() {
        let mut config = Config::default();
        let place = config.start();
        config.profiles[0].pages = vec![Page::default(); 9];
        let to = |to| Some(Box::new(Action::Brightness { to }));
        let logic = Action::Logic {
            steps: [to(Bright::Max), to(Bright::Medium), to(Bright::Low)],
        };
        config.put(&place, 0, key(logic));
        let hands = hands(config);
        let mut work = work(&hands);
        let after = |ms| std::thread::sleep(Duration::from_millis(ms));
        let settle = |work: &mut Work| {
            work.hold();
            after(80);
            hands.shared.lock().config.brightness
        };
        work.touch(0, true);
        work.touch(0, false);
        assert_eq!(settle(&mut work), 70, "a second press may come");
        after(300);
        assert_eq!(settle(&mut work), 100);
        for down in [true, false, true, false] {
            work.touch(0, down);
        }
        assert_eq!(settle(&mut work), 50);
        work.touch(0, true);
        after(520);
        assert_eq!(settle(&mut work), 25);
        work.touch(0, false);
        after(320);
        assert_eq!(settle(&mut work), 25);
    }

    #[test]
    fn a_plugin_is_told_of_the_presses() {
        let mut config = Config::default();
        let place = config.start();
        let lamp = PluginAction {
            id: 7,
            plugin: "org.lamp".into(),
            action: "org.lamp.on".into(),
            states: 2,
            automatic: true,
            in_multi: true,
            wanted: 1,
            ..Default::default()
        };
        config.put(&place, 0, key(Action::Plugin(lamp.clone())));
        let step = Action::Plugin(PluginAction { id: 8, ..lamp });
        let steps = vec![step.clone()];
        config.put(&place, 1, key(Action::Multi { steps }));
        let hands = hands(config);
        let mut work = work(&hands);
        let state = || hands.shared.lock().config.key(&place, 0).unwrap().0.state;

        // Nobody is there to hear.
        work.touch(0, true);
        assert!(hands.shared.lock().face(0).alert);
        work.touch(0, false);
        assert_eq!(state(), 0);
        assert!(hands.perform(0, &step).is_err());

        let told = hands.shared.host.stand_in("org.lamp");
        let next = || {
            let bytes = told.try_recv().expect("a message");
            let read = super::super::socket::read_message(&mut &bytes[..], &mut Vec::new());
            let super::super::socket::Message::Text(text) = read.unwrap() else {
                panic!("not text");
            };
            serde_json::from_str::<serde_json::Value>(&text).unwrap()
        };
        work.touch(0, true);
        assert_eq!((next()["event"].as_str(), state()), (Some("keyDown"), 0));
        work.touch(0, false);
        assert_eq!((next()["event"].as_str(), state()), (Some("keyUp"), 1));
        hands.perform(0, &step).unwrap();
        for event in ["keyDown", "keyUp"] {
            let message = next();
            assert_eq!(message["event"], event);
            assert_eq!(message["payload"]["isInMultiAction"], true);
            assert_eq!(message["payload"]["userDesiredState"], 1);
        }
        assert!(told.try_recv().is_err());

        // Unplugged with the key held: it is released all the same, once.
        work.touch(0, true);
        assert_eq!(next()["event"], "keyDown");
        work.let_go();
        assert_eq!(next()["event"], "keyUp");
        assert!(work.down.is_empty() && !hands.shared.lock().pressed[0]);
        work.touch(0, false);
        assert!(told.try_recv().is_err());
    }

    #[test]
    #[ignore = "draws on the device"]
    fn pictures_go_fast_enough() {
        let (iface, kind) = device::find().unwrap().pop().expect("a device");
        let mut deck = Deck::open(&iface, kind).unwrap();
        let pictures = Pictures::new(std::env::temp_dir().join("cygnus-deck-none"));
        let began = Instant::now();
        for i in 0..60 {
            let look = Look {
                background: [i * 4; 3],
                ..Look::default()
            };
            let face = Face {
                look: Some(look),
                ..Face::default()
            };
            let screen = Screen::Key(usize::from(i) % kind.keys(), Box::new(face));
            let file = screen.file(kind, 0, &pictures);
            screen.send(&mut deck, kind, &file).unwrap();
        }
        println!("{} ms for each picture", began.elapsed().as_millis() / 60);
        deck.show_logo().unwrap();
    }

    #[test]
    fn the_first_press_wakes_it() {
        let mut config = Config::default();
        let place = config.start();
        config.profiles[0].pages = vec![Page::default(); 2];
        config.put(&place, 0, key(Action::NextPage));
        let hands = hands(config);
        hands.shared.lock().asleep = true;
        let mut work = work(&hands);
        work.touch(0, true);
        work.touch(0, false);
        std::thread::sleep(Duration::from_millis(80));
        assert!(!hands.shared.lock().asleep);
        assert_eq!(hands.shared.lock().place.page, 0);
    }
}
