//! The page of the keys, laid out as in Elgato's program: the keys with the
//! bar of the pages, the options of the chosen one under them, the actions
//! on the right.

use super::Page;
use super::actions::{GROUPS, Item};
use super::audio;
use super::draw::{self, Face, Pictures};
use super::engine::{Engine, Event, Link, State};
use super::model::{self, Action, Config, Key, Place, Profile, Shortcut};
use super::package::{self, Plugin, Unpacked};
use super::shelf::Shelf;
use super::store;
use super::{pc, plan, transfer};
use crate::configurator::photo_view;
use crate::theme::{self, palette};
use crate::ui_kit::{self as kit, Icon};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, TextureHandle, Vec2, pos2, vec2,
};
use hub_device::streamdeck::{Dial, Kind, Slot};
use hub_i18n::tr;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

/// Older changes than these are not taken back.
const UNDO: usize = 40;

/// What a chosen file is for.
#[derive(Debug, Clone, PartialEq)]
pub enum Want {
    /// A field of the page, which finds it by its id.
    Field(Id),
    Image(u64, usize),
    PageBackground,
    Screensaver,
    ImportKey(Place, usize),
    ExportKey(Box<Key>),
    ImportProfile,
    ExportProfile(u64),
    Plugin,
}

/// The kinds of file to choose among.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Files {
    Any,
    Folder,
    Pictures,
    Sounds,
    Programs,
    Ours,
    SaveOurs,
    Plugins,
}

/// What the threads of the page bring back.
pub enum Arrival {
    /// A plugin to be looked at before it is installed.
    Unpacked(Result<Box<Unpacked>, String>),
    /// The same, from the store.
    Fetched(Result<Box<Unpacked>, String>),
    /// The catalogue of the store, an icon of it, and a plugin from there.
    Offers(Result<Vec<store::Offer>, String>),
    Cover(String, Option<store::Cover>),
    Got(Result<Box<Unpacked>, String>),
    /// A plugin was installed or removed.
    Shelved(Result<(), String>),
    /// The plugins of Elgato's program.
    Theirs(Vec<Plugin>),
    File(Want, PathBuf),
    /// The chooser is closed.
    NoFile,
    Icon(u64, image::RgbaImage),
    Apps(Vec<pc::App>),
    Outputs(Vec<String>),
    Elgato(transfer::Imported),
    ElgatoClosed(bool),
}

/// What is being dragged.
#[derive(Clone, Copy)]
enum Drag {
    Key(usize),
    /// An action of the list: its group, and its place there.
    New(usize, usize),
    /// The same, among the plugins.
    Plugin(usize, usize),
}

/// What stands before a name in the list.
#[derive(Clone, Copy)]
pub enum Sign<'a> {
    Glyph(u32),
    File(Option<&'a Path>),
}

/// The part of its side a key has round.
const ROUND: f32 = 0.15;

/// A key copied, and the profile its folders are in.
struct Copied {
    key: Key,
    from: Profile,
}

pub struct Desk {
    pub ctx: egui::Context,
    pub selected: Option<usize>,
    /// The look being edited, of a key with two.
    pub look: usize,
    search: String,
    /// The groups closed, by place.
    closed: [bool; GROUPS.len()],
    /// Those of plugins, by plugin.
    closed_plugins: HashSet<String>,
    /// Icons of plugins; those of one colour are written in the ink around.
    icons: HashMap<PathBuf, Option<(TextureHandle, bool)>>,
    icons_of: u32,
    pub shelf: Shelf,
    /// The action whose settings are to be opened.
    pub open_window: Option<u64>,
    copied: Option<Copied>,
    copied_page: Option<(model::Page, Profile)>,
    undo: Vec<Config>,
    undone_at: Option<Instant>,
    /// The page whose name is being written.
    naming: Option<(usize, String)>,
    textures: HashMap<u64, TextureHandle>,
    signs: HashMap<u32, TextureHandle>,
    began: Instant,
    tx: Sender<Arrival>,
    rx: Receiver<Arrival>,
    /// The file chooser is open.
    choosing: bool,
    /// Files chosen for a field.
    pub chosen: HashMap<Id, PathBuf>,
    pub recording: Option<Recording>,
    pub apps: Option<Vec<pc::App>>,
    pub outputs: Option<Vec<String>>,
    pub filter: String,
    pub step: Option<(usize, usize)>,
    pub prefs: super::prefs::Prefs,
    /// Something to say in the page, and whether it is well.
    pub said: Option<(String, bool)>,
    closing: bool,
    in_front: bool,
}

/// A shortcut being pressed for a field.
pub struct Recording {
    pub field: Id,
    pub keys: Shortcut,
    /// Nothing was held yet: keys down from before do not count.
    pub ready: bool,
}

impl Desk {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            ctx,
            selected: None,
            look: 0,
            search: String::new(),
            closed: [false; GROUPS.len()],
            closed_plugins: HashSet::new(),
            icons: HashMap::new(),
            icons_of: 0,
            shelf: Shelf::default(),
            open_window: None,
            copied: None,
            copied_page: None,
            undo: Vec::new(),
            undone_at: None,
            naming: None,
            textures: HashMap::new(),
            signs: HashMap::new(),
            began: Instant::now(),
            tx,
            rx,
            choosing: false,
            chosen: HashMap::new(),
            recording: None,
            apps: None,
            outputs: None,
            filter: String::new(),
            step: None,
            prefs: Default::default(),
            said: None,
            closing: false,
            in_front: false,
        }
    }

    /// Another model is there: what was about the keys of the one before is
    /// left.
    pub fn start_again(&mut self) {
        self.select(None);
        self.undo.clear();
        self.copied_page = None;
        self.naming = None;
    }

    pub fn work(&self, job: impl FnOnce() -> Option<Arrival> + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            if let Some(arrival) = job() {
                let _ = tx.send(arrival);
                ctx.request_repaint();
            }
        });
    }

    /// Opens the file chooser of Windows, beside the page.
    pub fn choose(&mut self, want: Want, files: Files, name: &str) {
        if std::mem::replace(&mut self.choosing, true) {
            return;
        }
        let name = name.to_owned();
        self.work(move || {
            pc::start_window_thread();
            let new = rfd::FileDialog::new;
            let ours = tr("Stream Deck di AJAZZ HUB", "AJAZZ HUB Stream Deck");
            let file = match files {
                Files::Any => new().pick_file(),
                Files::Folder => new().pick_folder(),
                Files::Pictures => new()
                    .add_filter(
                        tr("Immagini", "Pictures"),
                        &["png", "jpg", "jpeg", "bmp", "gif"],
                    )
                    .pick_file(),
                Files::Sounds => new()
                    .add_filter(tr("Suoni", "Sounds"), &audio::SOUNDS)
                    .pick_file(),
                Files::Programs => new()
                    .add_filter(tr("Programmi", "Programs"), &["exe"])
                    .pick_file(),
                Files::Plugins => new()
                    .add_filter(
                        tr("Plugin dello Stream Deck", "Stream Deck plugins"),
                        &["streamDeckPlugin"],
                    )
                    .pick_file(),
                Files::Ours => new().add_filter(ours, &["json"]).pick_file(),
                Files::SaveOurs => new()
                    .add_filter(ours, &["json"])
                    .set_file_name(format!("{name}.json"))
                    .save_file(),
            };
            Some(file.map_or(Arrival::NoFile, |f| Arrival::File(want, f)))
        });
    }

    /// The picture of a program or file, for a key that has none.
    pub fn fetch_icon(&self, key: u64, path: String) {
        self.work(move || {
            pc::start_thread();
            pc::icon(&path).map(|i| Arrival::Icon(key, i))
        });
    }

    pub fn fetch_apps(&self) {
        self.work(|| {
            pc::start_thread();
            Some(Arrival::Apps(pc::apps().unwrap_or_default()))
        });
    }

    pub fn fetch_outputs(&self) {
        self.work(|| {
            pc::start_thread();
            Some(Arrival::Outputs(audio::outputs().unwrap_or_default()))
        });
    }

    /// Reads the profiles of Elgato's program.
    pub fn fetch_elgato(&self, engine: &Engine) {
        let shared = engine.shared.clone();
        self.work(move || {
            let (kind, look, plugins) = {
                let state = shared.lock();
                let config = &state.config;
                (config.kind, config.look.clone(), state.plugins.clone())
            };
            let folder = transfer::elgato_folder()?;
            let read = transfer::from_elgato(&folder, kind, &shared.pictures, &look, &plugins);
            Some(Arrival::Elgato(read))
        });
    }

    fn close_elgato(&mut self) {
        self.closing = true;
        self.work(|| {
            let pids = hub_device::streamdeck::elgato_program();
            Some(Arrival::ElgatoClosed(pc::quit(&pids)))
        });
    }

    /// Takes in what the threads brought; what went wrong, in words.
    pub fn arrivals(&mut self, engine: &Engine) -> Option<String> {
        let mut told = None;
        while let Ok(arrival) = self.rx.try_recv() {
            let done = match arrival {
                Arrival::Unpacked(new) => {
                    self.shelf.busy = false;
                    new.map(|new| self.shelf.new = Some(*new))
                }
                Arrival::Fetched(new) => {
                    self.shelf.awaited = None;
                    self.shelf.calls = true;
                    // Now it is among those of Elgato's program too.
                    self.shelf.asked = false;
                    new.map(|new| self.shelf.new = Some(*new))
                }
                Arrival::Offers(offers) => {
                    self.shelf.store.offers = Some(offers);
                    Ok(())
                }
                Arrival::Cover(id, cover) => {
                    self.keep_cover(id, cover);
                    Ok(())
                }
                Arrival::Got(new) => {
                    self.shelf.busy = false;
                    self.shelf.store.getting = None;
                    new.map(|new| self.shelf.new = Some(*new))
                }
                Arrival::Shelved(done) => {
                    self.shelf.busy = false;
                    done
                }
                Arrival::Theirs(all) => {
                    self.shelf.theirs = Some(all);
                    Ok(())
                }
                Arrival::NoFile => {
                    self.choosing = false;
                    Ok(())
                }
                Arrival::File(want, file) => {
                    self.choosing = false;
                    self.file(want, file, engine)
                }
                Arrival::Icon(id, icon) => {
                    let name = engine.shared.pictures.add_image(&icon);
                    let mut state = engine.shared.lock();
                    if let (Ok(name), Some(key)) = (name, state.config.find_key(id))
                        && key.looks[0].image.is_none()
                    {
                        key.looks[0].image = Some(name);
                        state.changed();
                    }
                    Ok(())
                }
                Arrival::Apps(apps) => {
                    self.apps = Some(apps);
                    Ok(())
                }
                Arrival::Outputs(outputs) => {
                    self.outputs = Some(outputs);
                    Ok(())
                }
                Arrival::Elgato(read) => {
                    self.adopt(read, engine);
                    Ok(())
                }
                Arrival::ElgatoClosed(done) => {
                    self.closing = false;
                    if done {
                        Ok(())
                    } else {
                        Err(tr(
                            "Il programma Elgato è ancora aperto: chiudilo dalla sua icona vicino all'orologio.",
                            "Elgato's program is still open: quit it from its icon near the clock.",
                        )
                        .to_owned())
                    }
                }
            };
            if let Err(e) = done {
                told = Some(e);
            }
        }
        told
    }

    fn file(&mut self, want: Want, file: PathBuf, engine: &Engine) -> Result<(), String> {
        let pictures = &engine.shared.pictures;
        let picture = |file: &PathBuf| {
            let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
            pictures.add(&bytes)
        };
        match want {
            Want::Plugin => self.unpack(file, engine),
            Want::Field(id) => {
                self.chosen.insert(id, file);
            }
            Want::Image(id, look) => {
                let name = picture(&file)?;
                let mut state = engine.shared.lock();
                if let Some(look) = (state.config.find_key(id)).and_then(|k| k.looks.get_mut(look))
                {
                    look.image = Some(name);
                    state.changed();
                }
            }
            Want::PageBackground => {
                let name = picture(&file)?;
                let mut state = engine.shared.lock();
                let place = state.place.clone();
                state.config.page_mut(&place).background = Some(name);
                state.changed();
            }
            Want::Screensaver => {
                let name = picture(&file)?;
                let mut state = engine.shared.lock();
                state.config.screensaver = Some(name);
                state.changed();
            }
            Want::ImportKey(place, slot) => {
                let key = transfer::import_key(&file, pictures)?;
                let mut state = engine.shared.lock();
                state.config.put(&place, slot, key);
                state.changed();
            }
            Want::ExportKey(key) => transfer::export_key(&file, &key, pictures)?,
            Want::ImportProfile => {
                let kind = engine.shared.lock().config.kind;
                let profile = transfer::import_profile(&file, pictures, kind)?;
                let mut state = engine.shared.lock();
                state.config.profiles.push(profile);
                state.changed();
            }
            Want::ExportProfile(id) => {
                let (kind, profile) = {
                    let config = &engine.shared.lock().config;
                    (config.kind, config.profile(id).clone())
                };
                transfer::export_profile(&file, &profile, pictures, kind)?;
            }
        }
        Ok(())
    }

    /// The profiles of Elgato's program join those there are.
    fn adopt(&mut self, read: transfer::Imported, engine: &Engine) {
        let keys = |p: &Profile| -> usize {
            let pages = p.pages.iter().chain(p.folders.values());
            pages.map(|p| p.keys.len()).sum()
        };
        let n: usize = read.profiles.iter().map(keys).sum();
        let mut words = tr!(
            "Copiati {} profili e {n} tasti dal programma Elgato.",
            "Copied {} profiles and {n} keys from Elgato's program.",
            read.profiles.len()
        );
        if read.unknown > 0 {
            words.push(' ');
            words.push_str(&tr!(
                "{} tasti usano funzioni che qui non ci sono: tengono solo l'immagine.",
                "{} keys use features missing here: they only keep their picture.",
                read.unknown
            ));
        }
        self.said = Some((words, true));
        let mut state = engine.shared.lock();
        let Some(first) = read.profiles.first().map(|p| p.id) else {
            return;
        };
        // An empty profile nobody used makes room.
        if let [only] = &state.config.profiles[..]
            && keys(only) == 0
        {
            state.config.profiles.clear();
        }
        state.config.profiles.extend(read.profiles);
        state.changed();
        state.go(Place {
            profile: first,
            ..Place::default()
        });
        if state
            .config
            .profiles
            .iter()
            .all(|p| p.id != state.config.first)
        {
            state.config.first = first;
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, page: Page, engine: &Engine) {
        let shared = engine.shared.clone();
        let mut guard = shared.lock();
        let state = &mut *guard;
        state.viewed = true;
        let before = state.config.clone();
        match page {
            Page::Plugins => self.plugins_page(ui, state, engine),
            Page::Keys => self.keys_page(ui, state, engine),
            Page::Profiles => self.profiles_page(ui, state, engine),
            Page::Settings => self.settings_page(ui, state, engine),
        }
        if state.config != before {
            state.config.drop_lost_folders();
            state.changed();
            // What is written letter by letter goes back in one step.
            let new = self
                .undone_at
                .is_none_or(|t| t.elapsed() > Duration::from_secs(1));
            if new && self.undo.last() != Some(&before) {
                self.undo.push(before);
                if self.undo.len() > UNDO {
                    self.undo.remove(0);
                }
            }
            self.undone_at = Some(Instant::now());
        }
        drop(guard);
        if let Some(id) = self.open_window.take()
            && let Err(e) = shared.host.open_window(&shared, id)
        {
            self.said = Some((e, false));
        }
    }

    fn keys_page(&mut self, ui: &mut egui::Ui, state: &mut State, engine: &Engine) {
        let connected = state.link == Link::Ours;
        let name = state.config.name.clone();
        kit::page_header_with(ui, tr("Tasti", "Keys"), Some((&name, connected)), |ui| {
            self.profile_choice(ui, state);
        });
        self.banner(ui, state);
        let area = ui.available_rect_before_wrap();
        let list = (area.width() * 0.27).clamp(190.0, 290.0);
        let slide = photo_view_out(ui);
        egui::Panel::right(Id::unique("deck-actions"))
            .resizable(false)
            .exact_size(list)
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 14,
                ..Default::default()
            }))
            .show(ui, |ui| {
                kit::slid(ui, vec2(slide * (list + 40.0), 0.0), |ui| {
                    self.action_list(ui, state)
                });
            });
        let low = (area.height() * 0.4).clamp(150.0, 330.0);
        egui::Panel::bottom(Id::unique("deck-options"))
            .resizable(false)
            .exact_size(low)
            .show_separator_line(false)
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                kit::slid(ui, vec2(0.0, slide * (low + 60.0)), |ui| {
                    self.inspector(ui, state, &engine.shared.pictures);
                });
            });
        self.board(ui, state, engine);
        self.shortcuts(ui, state);
    }

    fn profile_choice(&mut self, ui: &mut egui::Ui, state: &mut State) {
        let mut now = state.place.profile;
        let profiles = &state.config.profiles;
        let options: Vec<(u64, &str)> = profiles.iter().map(|p| (p.id, p.name.as_str())).collect();
        if kit::dropdown(ui, "deck-profile", &mut now, &options) {
            state.go(Place {
                profile: now,
                ..Place::default()
            });
            self.selected = None;
        }
    }

    /// Why the device does not show these keys.
    fn banner(&mut self, ui: &mut egui::Ui, state: &mut State) {
        let words = match &state.link {
            Link::Elgato => tr(
                "Il programma Elgato è aperto e comanda lui lo Stream Deck. Qui puoi già preparare i tasti.",
                "Elgato's program is open and drives the Stream Deck. You can already prepare the keys here.",
            )
            .to_owned(),
            Link::Off => tr(
                "Lo Stream Deck non è comandato da questa app.",
                "The Stream Deck is not driven by this app.",
            )
            .to_owned(),
            Link::Failed(e) => tr!("Lo Stream Deck non risponde: {e}", "The Stream Deck does not answer: {e}"),
            Link::Ours | Link::Absent => {
                if let Some((words, _)) = self.said.clone() {
                    kit::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(words);
                            if ui.button("OK").clicked() {
                                self.said = None;
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
                return;
            }
        };
        kit::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(words);
                match state.link {
                    Link::Elgato => {
                        let text = if self.closing {
                            tr("Chiusura…", "Closing…")
                        } else {
                            tr("Chiudilo e usa questa app", "Quit it and use this app")
                        };
                        let button = kit::primary_button(ui, text);
                        if ui.add_enabled(!self.closing, button).clicked() {
                            self.close_elgato();
                        }
                    }
                    Link::Off => {
                        let button = kit::primary_button(ui, tr("Usa questa app", "Use this app"));
                        if ui.add(button).clicked() {
                            state.config.enabled = true;
                        }
                    }
                    _ => {}
                }
            });
        });
        ui.add_space(8.0);
    }

    pub fn texture(&mut self, face: &mut Face, pictures: &Pictures) -> TextureHandle {
        let ms = self.began.elapsed().as_millis() as u64;
        if face.time(pictures, ms) {
            self.ctx.request_repaint_after(Duration::from_millis(33));
        }
        let mut hasher = DefaultHasher::new();
        face.hash(&mut hasher);
        // Enough for the animations of a page.
        if self.textures.len() > 900 {
            self.textures.clear();
        }
        let ctx = &self.ctx;
        self.textures
            .entry(hasher.finish())
            .or_insert_with(|| {
                let mut image = face.paint(pictures, draw::FINE);
                draw::round(&mut image, ROUND);
                photo_view::mipmapped(ctx, "deck-key", &image)
            })
            .clone()
    }

    /// The sign of an action, in the colour of the words around it.
    pub fn sign(&mut self, ui: &mut egui::Ui, glyph: u32, size: f32, color: Color32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        self.sign_at(ui.painter(), rect, glyph, color);
    }

    fn sign_at(&mut self, painter: &egui::Painter, rect: Rect, glyph: u32, color: Color32) {
        let ctx = &self.ctx;
        let texture = self.signs.entry(glyph).or_insert_with(|| {
            let image = draw::sign_alone(glyph, 48);
            photo_view::mipmapped(ctx, "deck-sign", &image)
        });
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        painter.image(texture.id(), rect, whole, color);
    }

    /// What each key shows now; nothing on the empty ones.
    pub fn shown(&mut self, engine: &Engine) -> (&'static Kind, Vec<Option<TextureHandle>>) {
        let (kind, faces): (_, Vec<Option<Face>>) = {
            let state = engine.shared.lock();
            let face = |slot| {
                let face = state.face(slot);
                (face.look.is_some() || face.wall.is_some()).then_some(face)
            };
            let kind = state.config.kind;
            (kind, (0..kind.slots()).map(face).collect())
        };
        let faces = faces.into_iter();
        let shown = faces.map(|f| f.map(|mut f| self.texture(&mut f, &engine.shared.pictures)));
        (kind, shown.collect())
    }

    pub fn paint_sign(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        sign: Sign<'_>,
        ink: Color32,
    ) {
        let file = match sign {
            Sign::Glyph(glyph) => return self.sign_at(painter, rect, glyph, ink),
            Sign::File(file) => file,
        };
        let ctx = &self.ctx;
        let icon = file.and_then(|file| {
            let kept = self.icons.entry(file.to_owned());
            kept.or_insert_with(|| {
                let (image, plain) = draw::icon(&std::fs::read(file).ok()?)?;
                Some((photo_view::mipmapped(ctx, "deck-icon", &image), plain))
            })
            .clone()
        });
        let Some((texture, plain)) = icon else {
            return self.sign_at(painter, rect, 0xEA86, ink);
        };
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        let tint = if plain { ink } else { Color32::WHITE };
        painter.image(texture.id(), rect, whole, tint);
    }

    /// The keys and, under them, the pages.
    fn board(&mut self, ui: &mut egui::Ui, state: &mut State, engine: &Engine) {
        const BAR: f32 = 44.0;
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        let (kind, turns) = (state.config.kind, state.config.turns);
        let plan = plan::of(kind);
        let photo = plan.size();
        let size = if turns.is_multiple_of(2) {
            photo
        } else {
            photo.yx()
        };
        let room = vec2(area.width() - 24.0, area.height() - BAR - 20.0);
        // Not larger than the photo is.
        let scale = (room.x / size.x).min(room.y / size.y).clamp(0.1, 1.0);
        let centre = pos2(area.center().x, area.top() + 6.0 + room.y / 2.0);
        let whole = Rect::from_center_size(centre, size * scale);
        // The photo of the home screen comes here upright.
        if turns == 0 {
            photo_view::remember_page_photo(ui.ctx(), whole);
        }
        // While it flies its place stays empty.
        if !photo_view::photo_hidden(ui.ctx()) {
            if let Some(cut) = plan::picture(ui.ctx(), kind) {
                let mut mesh = egui::Mesh::with_texture(cut.texture.id());
                for uv in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: turned_on(whole, uv, turns),
                        uv: uv.into(),
                        color: Color32::WHITE,
                    });
                }
                mesh.indices.extend([0, 1, 2, 0, 2, 3]);
                ui.painter().add(mesh);
            }
            for (slot, spot) in plan.spots.iter().enumerate() {
                let at = spot.center();
                let at = turned_on(whole, [at.x / photo.x, at.y / photo.y], turns);
                let size = spot.size() * scale;
                let size = if turns.is_multiple_of(2) {
                    size
                } else {
                    size.yx()
                };
                let rect = Rect::from_center_size(at, size);
                self.key(ui, state, engine, slot, rect);
            }
        }
        let bar = Rect::from_min_max(
            pos2(area.left(), whole.bottom() + 12.0),
            pos2(area.right(), whole.bottom() + 12.0 + BAR),
        );
        self.pages(ui, state, bar);
    }

    fn key(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut State,
        engine: &Engine,
        slot: usize,
        rect: Rect,
    ) {
        let p = palette(ui);
        let place = state.place.clone();
        let id = ui.scope_id().with(("deck-key", slot));
        let response = ui
            .interact(rect, id, Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        let there = state
            .config
            .key(&place, slot)
            .map(|(k, pinned)| (k.clone(), pinned));
        let name = there
            .as_ref()
            .map_or(tr("Vuoto", "Empty"), |(k, _)| k.action.name());
        let extra = extra(state.config.kind.slot(slot));
        let response = match &extra {
            Some((_, words)) if there.is_none() => response.on_hover_text(words),
            _ => response,
        };
        response.widget_info(|| {
            let own = extra.as_ref().map(|(_, words)| words.clone());
            let own = own.unwrap_or_else(|| format!("{} {}", tr("Tasto", "Key"), slot + 1));
            let label = format!("{own}: {name}");
            let on = self.selected == Some(slot);
            egui::WidgetInfo::selected(egui::Role::Button, true, on, label)
        });
        let radius = CornerRadius::from(rect.width() * ROUND);
        let seen = if state.pressed[slot] {
            rect.shrink(rect.width() * 0.03)
        } else {
            rect
        };
        let mut face = state.face(slot);
        if there.is_some() || face.wall.is_some() {
            let texture = self.texture(&mut face, &engine.shared.pictures);
            egui::Image::from_texture(&texture)
                .corner_radius(radius)
                .fit_to_exact_size(seen.size())
                .paint_at(ui, seen);
        } else if let Some((sign, _)) = &extra {
            // It says what it is for as long as it does nothing.
            let sign_at = Rect::from_center_size(seen.center(), seen.size() * 0.42);
            self.sign_at(ui.painter(), sign_at, *sign, Color32::from_gray(110));
        }
        let over = response.dnd_hover_payload::<Drag>().is_some();
        let stroke = if self.selected == Some(slot) || over {
            Stroke::new(2.5, p.accent)
        } else if response.hovered() {
            Stroke::new(1.5, p.text_muted)
        } else {
            Stroke::NONE
        };
        ui.painter()
            .rect_stroke(seen, radius, stroke, StrokeKind::Outside);
        if there.as_ref().is_some_and(|(_, pinned)| *pinned) {
            let dot = seen.right_top() + vec2(-9.0, 9.0);
            self.sign_at(
                ui.painter(),
                Rect::from_center_size(dot, Vec2::splat(12.0)),
                0xE718,
                Color32::WHITE,
            );
        }

        if there.is_some() {
            response.dnd_set_drag_payload(Drag::Key(slot));
        }
        if response.dragged()
            && there.is_some()
            && let Some(at) = ui.ctx().pointer_interact_pos()
        {
            let texture = self.texture(&mut face, &engine.shared.pictures);
            let ghost = Rect::from_center_size(at, rect.size() * 0.8);
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            above(ui).image(texture.id(), ghost, whole, Color32::from_white_alpha(200));
        }
        if response.clicked() || response.secondary_clicked() || response.drag_started() {
            self.select(Some(slot));
        }
        if response.double_clicked()
            && let Some((key, _)) = &there
        {
            // Folders open, as they do on the device.
            let mut inside = place.clone();
            match key.action {
                Action::Folder { id } => inside.folders.push(id),
                Action::Back => {
                    inside.folders.pop();
                }
                _ => {}
            }
            if inside != place {
                state.go(inside);
                self.select(None);
            }
        }
        if let Some(drag) = response.dnd_release_payload::<Drag>() {
            match *drag {
                Drag::Key(from) if from != slot => state.config.swap(&place, from, slot),
                Drag::Key(_) => {}
                Drag::New(group, item) => {
                    self.put_new(state, slot, (GROUPS[group].items[item].make)());
                }
                Drag::Plugin(plugin, action) => {
                    // They may have changed meanwhile.
                    let made = (state.plugins.get(plugin))
                        .and_then(|p| Some(p.make(p.listed().nth(action)?)));
                    if let Some(made) = made {
                        self.put_new(state, slot, made);
                    }
                }
            }
            self.select(Some(slot));
        }
        self.key_menu(&response, state, slot, there);
    }

    fn select(&mut self, slot: Option<usize>) {
        if self.selected != slot {
            self.selected = slot;
            self.look = 0;
            self.step = None;
            self.recording = None;
        }
    }

    /// A new key for that action.
    fn put_new(&mut self, state: &mut State, slot: usize, mut action: Action) {
        let place = state.place.clone();
        match &mut action {
            Action::Folder { id } => *id = state.config.new_folder(place.profile),
            Action::Profile { id, .. } => {
                let other = state.config.profiles.iter().find(|p| p.id != place.profile);
                *id = other.map_or(place.profile, |p| p.id);
            }
            _ => {}
        }
        // Between the leaving and the new one, only the looks may be kept.
        let key = Key::new(action, &state.config.look);
        state.config.put(&place, slot, key);
    }

    fn key_menu(
        &mut self,
        response: &Response,
        state: &mut State,
        slot: usize,
        there: Option<(Key, bool)>,
    ) {
        response.context_menu(|ui| {
            ui.set_min_width(210.0);
            let place = state.place.clone();
            if let Some((key, pinned)) = there {
                if place.folders.is_empty() {
                    let pin = if pinned {
                        tr("Togli da tutte le pagine", "Unpin")
                    } else {
                        tr("Fissa su tutte le pagine", "Pin")
                    };
                    if ui.button(pin).clicked() {
                        state.config.pin(&place, slot);
                    }
                    ui.separator();
                }
                if ui.button(tr("Taglia", "Cut")).clicked() {
                    self.copy(state, &key);
                    state.config.take(&place, slot);
                }
                if ui.button(tr("Copia", "Copy")).clicked() {
                    self.copy(state, &key);
                }
                self.paste_item(ui, state, slot);
                ui.separator();
                if ui
                    .button(tr("Sposta in una cartella", "Move to Folder"))
                    .clicked()
                {
                    state.config.move_to_folder(&place, slot);
                }
                if key.action.is_step() {
                    let step = key.action.clone();
                    let multi = tr("Sposta in un'azione multipla", "Move to Multi Action");
                    if ui.button(multi).clicked() {
                        self.wrap(
                            state,
                            slot,
                            Action::Multi {
                                steps: vec![step.clone()],
                            },
                        );
                    }
                    let logic = tr("Sposta in una logica del tasto", "Move to Key Logic");
                    if ui.button(logic).clicked() {
                        let steps = [Some(Box::new(step)), None, None];
                        self.wrap(state, slot, Action::Logic { steps });
                    }
                }
                ui.separator();
                let import = Want::ImportKey(place.clone(), slot);
                if ui.button(tr("Importa tasto…", "Import Action…")).clicked() {
                    self.choose(import, Files::Ours, "");
                }
                if ui.button(tr("Esporta tasto…", "Export Action…")).clicked() {
                    let name = key
                        .action
                        .name()
                        .replace(['/', '\\', ':', '?', '*', '"'], " ");
                    self.choose(Want::ExportKey(Box::new(key)), Files::SaveOurs, &name);
                }
                self.background_items(ui, state);
                ui.separator();
                if ui.button(tr("Elimina", "Delete")).clicked() {
                    state.config.take(&place, slot);
                }
            } else {
                self.paste_item(ui, state, slot);
                if ui.button(tr("Importa tasto…", "Import Action…")).clicked() {
                    self.choose(Want::ImportKey(place, slot), Files::Ours, "");
                }
                self.background_items(ui, state);
            }
        });
    }

    fn background_items(&mut self, ui: &mut egui::Ui, state: &mut State) {
        ui.separator();
        if ui
            .button(tr("Sfondo della pagina…", "Page background…"))
            .clicked()
        {
            self.choose(Want::PageBackground, Files::Pictures, "");
        }
        let place = state.place.clone();
        if state.config.page(&place).background.is_some()
            && ui
                .button(tr("Togli lo sfondo", "Remove the background"))
                .clicked()
        {
            state.config.page_mut(&place).background = None;
        }
    }

    fn paste_item(&mut self, ui: &mut egui::Ui, state: &mut State, slot: usize) {
        let button = egui::Button::new(tr("Incolla", "Paste"));
        if ui.add_enabled(self.copied.is_some(), button).clicked() {
            self.paste(state, slot);
        }
    }

    /// The action of a key becomes `action`, which holds it; its looks stay.
    fn wrap(&mut self, state: &mut State, slot: usize, action: Action) {
        let place = state.place.clone();
        if let Some(key) = state.config.key_mut(&place, slot) {
            // The sign of what it does goes on showing.
            let sign = key.action.glyph(0);
            for look in &mut key.looks {
                look.glyph = look.glyph.or(Some(sign));
            }
            key.action = action;
        }
    }

    fn copy(&mut self, state: &State, key: &Key) {
        self.copied = Some(Copied {
            key: key.clone(),
            from: state.config.profile(state.place.profile).clone(),
        });
    }

    fn paste(&mut self, state: &mut State, slot: usize) {
        if let Some(copied) = &self.copied {
            let place = state.place.clone();
            let profile = state.config.profile_mut(place.profile);
            let key = profile.adopt(&copied.key, &copied.from);
            state.config.put(&place, slot, key);
        }
    }

    /// Copy, paste, delete and undo from the keyboard, outside the fields.
    fn shortcuts(&mut self, ui: &mut egui::Ui, state: &mut State) {
        if ui.ctx().egui_wants_keyboard_input() || self.recording.is_some() {
            return;
        }
        let (mut copy, mut cut, mut paste, mut delete, mut undo) = Default::default();
        ui.input(|i| {
            for event in &i.events {
                match event {
                    egui::Event::Copy => copy = true,
                    egui::Event::Cut => cut = true,
                    egui::Event::Paste(_) => paste = true,
                    _ => {}
                }
            }
            delete = i.key_pressed(egui::Key::Delete);
            undo = i.modifiers.command && i.key_pressed(egui::Key::Z);
        });
        if undo && let Some(old) = self.undo.pop() {
            state.config = old;
            state.changed();
            // It is not a change to take back in turn.
            self.undone_at = Some(Instant::now());
            return;
        }
        let Some(slot) = self.selected else { return };
        let place = state.place.clone();
        if copy || cut {
            let key = state.config.key(&place, slot).map(|(k, _)| k.clone());
            if let Some(key) = key {
                // Windows tells of a paste only if there is some text.
                ui.ctx().copy_text(key.action.name().to_owned());
                self.copy(state, &key);
            }
        }
        if cut || delete {
            state.config.take(&place, slot);
        }
        if paste {
            self.paste(state, slot);
        }
    }

    /// The bar of the pages; inside a folder, the way out.
    fn pages(&mut self, ui: &mut egui::Ui, state: &mut State, bar: Rect) {
        const SIDE: f32 = 28.0;
        let p = palette(ui);
        if let Some(id) = state.place.folders.last() {
            let name = state.config.profile(state.place.profile).folders.get(id);
            let name = name.map(|f| f.name.clone()).filter(|n| !n.is_empty());
            let name = name.unwrap_or_else(|| tr("Cartella", "Folder").to_owned());
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_center_size(bar.center(), vec2(240.0, SIDE)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let back = tr("Esci dalla cartella", "Leave the folder");
            if kit::icon_button(&mut child, Icon::ArrowLeft, back, true, false).clicked() {
                state.place.folders.pop();
                self.select(None);
            }
            child.label(RichText::new(name).color(p.text));
            return;
        }
        let profile = state.config.profile(state.place.profile);
        let names: Vec<String> = profile.pages.iter().map(|p| p.name.clone()).collect();
        let n = names.len();
        let step = SIDE + 6.0;
        // One more for the button that adds a page.
        let width = (n + 1) as f32 * step;
        let mut x = bar.center().x - width / 2.0;
        for (i, name) in names.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(x, bar.top() + 4.0), Vec2::splat(SIDE));
            x += step;
            let on = i == state.place.page;
            let id = ui.scope_id().with(("deck-page", i));
            let label = if name.is_empty() {
                format!("{} {}", tr("Pagina", "Page"), i + 1)
            } else {
                name.clone()
            };
            let response = ui
                .interact(rect, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(&label);
            response
                .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &label));
            let fill = if on {
                p.accent_soft
            } else if response.hovered() {
                p.hover
            } else {
                p.raised
            };
            let ink = if on { p.text } else { p.text_secondary };
            ui.painter().rect_filled(rect, 7.0, fill);
            if on {
                let line = Stroke::new(1.0, p.accent.gamma_multiply(0.55));
                ui.painter()
                    .rect_stroke(rect, 7.0, line, StrokeKind::Inside);
            }
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                i + 1,
                theme::semibold(13.0),
                ink,
            );
            if response.clicked() || response.secondary_clicked() {
                let place = Place {
                    page: i,
                    ..state.place.clone()
                };
                state.go(place);
                self.select(None);
            }
            // A key held over a page goes there.
            if let Some(drag) = response.dnd_release_payload::<Drag>()
                && let Drag::Key(from) = *drag
                && i != state.place.page
            {
                self.send_to_page(state, from, i);
            }
            self.page_menu(&response, state, i);
        }
        let plus = Rect::from_min_size(pos2(x, bar.top() + 4.0), Vec2::splat(SIDE));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(plus.expand2(vec2(3.0, 1.0))));
        let add = tr("Aggiungi una pagina", "Add a page");
        if kit::icon_button(&mut child, Icon::Plus, add, true, false).clicked() {
            let place = state.place.clone();
            state
                .config
                .profile_mut(place.profile)
                .pages
                .push(model::Page::default());
            state.go(Place { page: n, ..place });
            self.select(None);
        }
        self.name_page(ui, state);
    }

    /// To its place there, or to the first free one.
    fn send_to_page(&mut self, state: &mut State, slot: usize, page: usize) {
        let from = state.place.clone();
        let to = Place {
            page,
            ..from.clone()
        };
        let free = |s: &usize| state.config.key(&to, *s).is_none();
        let keys = 0..state.config.kind.keys();
        let Some(at) = [slot].into_iter().chain(keys).find(free) else {
            self.said = Some((
                tr("Quella pagina è piena.", "That page is full.").into(),
                false,
            ));
            return;
        };
        if let Some(key) = state.config.take(&from, slot) {
            state.config.put(&to, at, key);
        }
        self.select(None);
    }

    fn page_menu(&mut self, response: &Response, state: &mut State, i: usize) {
        response.context_menu(|ui| {
            ui.set_min_width(190.0);
            let id = state.place.profile;
            let profile = state.config.profile(id).clone();
            let n = profile.pages.len();
            if ui.button(tr("Rinomina…", "Rename…")).clicked() {
                self.naming = Some((i, profile.pages[i].name.clone()));
            }
            if ui.button(tr("Duplica", "Duplicate")).clicked() {
                let own = state.config.profile_mut(id);
                let page = own.adopt_page(&profile.pages[i], &profile);
                own.pages.insert(i + 1, page);
            }
            if ui.button(tr("Copia", "Copy")).clicked() {
                self.copied_page = Some((profile.pages[i].clone(), profile.clone()));
            }
            let paste = egui::Button::new(tr("Incolla dopo questa", "Paste after this one"));
            if ui.add_enabled(self.copied_page.is_some(), paste).clicked()
                && let Some((page, from)) = &self.copied_page
            {
                let own = state.config.profile_mut(id);
                let page = own.adopt_page(page, from);
                own.pages.insert(i + 1, page);
            }
            ui.separator();
            let mut to = None;
            if ui
                .add_enabled(
                    i > 0,
                    egui::Button::new(tr("Sposta a sinistra", "Move left")),
                )
                .clicked()
            {
                to = Some(i - 1);
            }
            if ui
                .add_enabled(
                    i + 1 < n,
                    egui::Button::new(tr("Sposta a destra", "Move right")),
                )
                .clicked()
            {
                to = Some(i + 1);
            }
            if let Some(to) = to {
                state.config.profile_mut(id).pages.swap(i, to);
                state.place.page = to;
            }
            self.background_items(ui, state);
            ui.separator();
            if ui
                .add_enabled(n > 1, egui::Button::new(tr("Elimina", "Delete")))
                .clicked()
            {
                state.config.profile_mut(id).pages.remove(i);
            }
        });
    }

    fn name_page(&mut self, ui: &mut egui::Ui, state: &mut State) {
        let Some((i, text)) = &mut self.naming else {
            return;
        };
        let mut done = None;
        let modal = egui::Modal::new(Id::unique("deck-page-name")).show(ui.ctx(), |ui| {
            ui.set_width(280.0);
            kit::section_title(ui, tr("Nome della pagina", "Page name"));
            let field = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
            field.request_focus();
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(kit::primary_button(ui, "OK")).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    done = Some(true);
                }
                if ui.button(tr("Annulla", "Cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        if modal.should_close() {
            done = Some(false);
        }
        if done == Some(true)
            && let Some(page) = state
                .config
                .profile_mut(state.place.profile)
                .pages
                .get_mut(*i)
        {
            page.name = text.trim().to_owned();
        }
        if done.is_some() {
            self.naming = None;
        }
    }

    /// The actions, by group: dragged on a key, or clicked for the chosen one.
    fn action_list(&mut self, ui: &mut egui::Ui, state: &mut State) {
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text(tr("Cerca un'azione", "Search actions"))
                .desired_width(f32::INFINITY)
                .margin(vec2(10.0, 7.0)),
        );
        ui.add_space(8.0);
        let search = self.search.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 8.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                for (g, group) in GROUPS.iter().enumerate() {
                    let fits = |i: &&Item| {
                        search.is_empty()
                            || i.name().to_lowercase().contains(&search)
                            || group.name().to_lowercase().contains(&search)
                    };
                    if !group.items.iter().any(|i| fits(&i)) {
                        continue;
                    }
                    let open = !self.closed[g] || !search.is_empty();
                    let sign = Sign::Glyph(group.glyph);
                    if self.list_row(ui, sign, group.name(), Some(open)).clicked() {
                        self.closed[g] = !self.closed[g];
                    }
                    if !open {
                        continue;
                    }
                    for (i, item) in group.items.iter().enumerate().filter(|(_, i)| fits(i)) {
                        let sign = Sign::Glyph(item.glyph);
                        let row = self.list_row(ui, sign, item.name(), None);
                        row.dnd_set_drag_payload(Drag::New(g, i));
                        if row.dragged()
                            && let Some(at) = ui.ctx().pointer_interact_pos()
                        {
                            self.ghost(ui, sign, at);
                        }
                        if row.clicked() {
                            self.clicked_action(state, (item.make)());
                        }
                        let place = tr(
                            "Trascinala su un tasto, o cliccala per metterla sul tasto vuoto scelto",
                            "Drag it on a key, or click it to put it on the chosen empty key",
                        );
                        row.on_hover_text(place);
                    }
                    ui.add_space(4.0);
                }
                self.plugin_actions(ui, state, &search);
            });
    }

    /// Those of the plugins, a group each.
    fn plugin_actions(&mut self, ui: &mut egui::Ui, state: &mut State, search: &str) {
        if self.icons_of != state.plugin_load {
            self.icons_of = state.plugin_load;
            self.icons.clear();
        }
        for (g, plugin) in state.plugins.clone().iter().enumerate() {
            let group = plugin.category.to_lowercase().contains(search);
            let fits = |name: &str| group || name.to_lowercase().contains(search);
            let off = state.config.plugins_off.contains(&plugin.id);
            if off || !plugin.listed().any(|a| fits(&a.name)) {
                continue;
            }
            let open = !self.closed_plugins.contains(&plugin.id) || !search.is_empty();
            let icon = plugin.category_icon.as_deref().or(plugin.icon.as_deref());
            if self
                .list_row(ui, Sign::File(icon), &plugin.category, Some(open))
                .clicked()
                && !self.closed_plugins.remove(&plugin.id)
            {
                self.closed_plugins.insert(plugin.id.clone());
            }
            if !open {
                continue;
            }
            for (i, about) in plugin.listed().enumerate().filter(|(_, a)| fits(&a.name)) {
                let file = package::picture(&plugin.folder, &about.icon);
                let sign = Sign::File(file.as_deref());
                let row = self.list_row(ui, sign, &about.name, None);
                row.dnd_set_drag_payload(Drag::Plugin(g, i));
                if row.dragged()
                    && let Some(at) = ui.ctx().pointer_interact_pos()
                {
                    self.ghost(ui, sign, at);
                }
                if row.clicked() {
                    self.clicked_action(state, plugin.make(about));
                }
                if !about.tooltip.is_empty() {
                    row.on_hover_text(&about.tooltip);
                }
            }
            ui.add_space(4.0);
        }
    }

    fn ghost(&mut self, ui: &egui::Ui, sign: Sign<'_>, at: Pos2) {
        let painter = above(ui);
        let rect = Rect::from_center_size(at, Vec2::splat(64.0));
        painter.rect_filled(rect, 11.0, Color32::from_black_alpha(220));
        let rect = Rect::from_center_size(at, Vec2::splat(30.0));
        self.paint_sign(&painter, rect, sign, Color32::WHITE);
    }

    /// On the chosen key if it is empty; as one more step if it has some.
    fn clicked_action(&mut self, state: &mut State, action: Action) {
        let place = state.place.clone();
        let mut keys = 0..state.config.kind.keys();
        let free = keys.find(|s| state.config.key(&place, *s).is_none());
        let Some(slot) = self.selected.or(free) else {
            return;
        };
        match state.config.key_mut(&place, slot) {
            None => {
                self.put_new(state, slot, action);
                self.select(Some(slot));
            }
            Some(key) if action.is_step() => match &mut key.action {
                Action::Multi { steps } | Action::Random { steps } => {
                    steps.push(action);
                    self.step = Some((0, steps.len() - 1));
                }
                Action::MultiSwitch { steps } => {
                    let group = &mut steps[self.look.min(1)];
                    group.push(action);
                    self.step = Some((self.look.min(1), group.len() - 1));
                }
                Action::Logic { steps } => {
                    if let Some(i) = steps.iter().position(Option::is_none) {
                        steps[i] = Some(Box::new(action));
                        self.step = Some((i, 0));
                    }
                }
                _ => {}
            },
            Some(_) => {}
        }
    }

    /// `open`: a group, with its arrow; none: an action.
    fn list_row(
        &mut self,
        ui: &mut egui::Ui,
        mark: Sign<'_>,
        name: &str,
        open: Option<bool>,
    ) -> Response {
        let p = palette(ui);
        let sense = if open.is_some() {
            Sense::click()
        } else {
            Sense::click_and_drag()
        };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), sense);
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if response.hovered() {
            ui.painter().rect_filled(rect, 7.0, p.hover);
        }
        let mut x = rect.left() + if open.is_some() { 8.0 } else { 26.0 };
        let ink = if open.is_some() {
            p.text
        } else {
            p.text_secondary
        };
        let sign = Rect::from_center_size(pos2(x + 8.0, rect.center().y), Vec2::splat(16.0));
        self.paint_sign(ui.painter(), sign, mark, ink);
        x += 26.0;
        let font = if open.is_some() {
            theme::semibold(13.5)
        } else {
            egui::FontId::proportional(13.5)
        };
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - x - 22.0);
        let words = ui.painter().layout_job(job);
        let top = rect.center().y - words.size().y / 2.0;
        ui.painter().galley(pos2(x, top), words, ink);
        if let Some(open) = open {
            let at = pos2(rect.right() - 14.0, rect.center().y);
            let icon = if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            let at = Rect::from_center_size(at, Vec2::splat(14.0));
            kit::paint_icon(ui.painter(), at, icon, p.text_muted);
        }
        response
    }

    /// The keys in a small window of their own, above the others.
    pub fn virtual_deck(&mut self, ctx: &egui::Context, engine: &Engine) {
        const GAP: f32 = 12.0;
        let (open, kind, turns) = {
            let state = engine.shared.lock();
            (state.virtual_open, state.config.kind, state.config.turns)
        };
        if !open {
            self.in_front = false;
            return;
        }
        let (columns, rows) = kind.grid(turns);
        let side = if columns.max(rows) > 5 { 60.0 } else { 84.0 };
        let size = vec2(columns as f32, rows as f32) * (side + GAP) + Vec2::splat(GAP);
        let title = tr("Stream Deck virtuale", "Virtual Stream Deck");
        let window = egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size(size)
            .with_resizable(false)
            .with_minimize_button(false)
            .with_maximize_button(false)
            .with_active(false)
            .with_always_on_top();
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("deck"), window, |ui, _| {
            let p = palette(ui);
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(p.canvas))
                .show(ui, |ui| {
                    let from = ui.max_rect().min + Vec2::splat(GAP);
                    for slot in 0..kind.keys() {
                        let (column, row) = kind.seen_at(slot, turns);
                        let min = from + vec2(column as f32, row as f32) * (side + GAP);
                        let rect = Rect::from_min_size(min, Vec2::splat(side));
                        self.virtual_key(ui, engine, slot, rect);
                    }
                });
            if ui.input(|i| i.viewport().close_requested()) {
                engine.shared.lock().virtual_open = false;
            }
        });
        // The keys pressed there are for the program in front.
        if !self.in_front {
            self.in_front = pc::never_in_front(title);
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn virtual_key(&mut self, ui: &mut egui::Ui, engine: &Engine, slot: usize, rect: Rect) {
        let p = palette(ui);
        let id = ui.scope_id().with(("deck-virtual", slot));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let (mut face, empty, held) = {
            let state = engine.shared.lock();
            let empty = state.config.key(&state.place, slot).is_none();
            (state.face(slot), empty, state.pressed[slot])
        };
        let radius = CornerRadius::same(13);
        let seen = if held { rect.shrink(3.0) } else { rect };
        if empty && face.wall.is_none() {
            ui.painter().rect_filled(seen, radius, p.surface);
        } else {
            let texture = self.texture(&mut face, &engine.shared.pictures);
            egui::Image::from_texture(&texture)
                .corner_radius(radius)
                .fit_to_exact_size(seen.size())
                .paint_at(ui, seen);
        }
        let down = response.is_pointer_button_down_on();
        let id = response.id.with("down");
        let was = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        if down != was {
            ui.data_mut(|d| d.insert_temp(id, down));
            let _ = engine.tx.send(Event::Press(slot, down));
        }
    }
}

/// Over everything, for what is being dragged.
fn above(ui: &egui::Ui) -> egui::Painter {
    let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("deck-drag"));
    ui.ctx().layer_painter(layer)
}

/// How far the page has left on its way home.
fn photo_view_out(ui: &egui::Ui) -> f32 {
    crate::configurator::layout::panel_out(ui.ctx())
}

/// Where a point of the photo is, from 0 to 1 on each side, with the device
/// turned.
fn turned_on(whole: Rect, [x, y]: [f32; 2], turns: u8) -> Pos2 {
    let at = match turns {
        1 => vec2(1.0 - y, x),
        2 => vec2(1.0 - x, 1.0 - y),
        3 => vec2(y, 1.0 - x),
        _ => vec2(x, y),
    };
    whole.min + at * whole.size()
}

/// The sign and the name of a slot that is not a key.
fn extra(slot: Slot) -> Option<(u32, String)> {
    Some(match slot {
        Slot::Key(..) => return None,
        Slot::Dial(i, part) => {
            let (sign, what) = match part {
                Dial::Left => (0xE7A7, tr("a sinistra", "to the left")),
                Dial::Press => (0xE7C9, tr("premuta", "pressed")),
                Dial::Right => (0xE7A6, tr("a destra", "to the right")),
            };
            let dial = i + 1;
            (sign, tr!("Manopola {dial} {what}", "Dial {dial} {what}"))
        }
        Slot::Sensor(0) => (0xE76B, tr("Sensore sinistro", "Left sensor").to_owned()),
        Slot::Sensor(_) => (0xE76C, tr("Sensore destro", "Right sensor").to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_of_the_photo_turn_as_the_device() {
        let unit = Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0));
        for (kind, turns) in hub_device::streamdeck::KINDS
            .iter()
            .flat_map(|k| (0..4).map(move |t| (k, t)))
        {
            let plan = plan::of(kind);
            let spots = plan.spots[..kind.keys()].iter().map(|s| s.center());
            let size = plan.size();
            let places: Vec<Pos2> = spots
                .map(|p| turned_on(unit, [p.x / size.x, p.y / size.y], turns))
                .collect();
            for (a, one) in places.iter().enumerate() {
                assert!(unit.contains(*one));
                for (b, two) in places.iter().enumerate() {
                    let (a, b) = (kind.seen_at(a, turns), kind.seen_at(b, turns));
                    assert!(a.0 >= b.0 || one.x < two.x);
                    assert!(a.1 >= b.1 || one.y < two.y);
                }
            }
        }
    }
}
