//! What the Stream Deck shows and does: profiles, pages, folders, keys and
//! their actions, as they are saved.

use super::package::STATES;
use i18n::tr;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use device::streamdeck::{Kind, Slot};

/// A list of options with their names in the two languages; the first is
/// the usual one.
macro_rules! choices {
    ($(#[$doc:meta])* $name:ident {
        $first:ident = $fit:literal / $fen:literal
        $(, $other:ident = $it:literal / $en:literal)* $(,)?
    }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
        pub enum $name {
            #[default]
            $first,
            $($other,)*
        }

        impl $name {
            pub const ALL: &'static [Self] = &[Self::$first $(, Self::$other)*];

            pub fn label(self) -> &'static str {
                match self {
                    Self::$first => tr($fit, $fen),
                    $(Self::$other => tr($it, $en),)*
                }
            }
        }
    };
}

pub(in crate::devices) use choices;

choices! {
    /// Where the title is written.
    Align {
        Bottom = "Sotto" / "Bottom",
        Middle = "Al centro" / "Middle",
        Top = "Sopra" / "Top",
    }
}

choices! {
    /// What another press does to a sound that is playing.
    PlayMode {
        StartStop = "Avvia e ferma" / "Start and stop",
        Overlap = "Riproduci di nuovo e sovrapponi" / "Replay and overlap",
        Restart = "Ricomincia da capo" / "Restart if playing",
        Loop = "Ripeti all'infinito e ferma" / "Loop and stop",
    }
}

choices! {
    Fade {
        None = "Nessuna" / "None",
        In = "All'inizio" / "Fade in",
        Out = "Alla fine" / "Fade out",
        Both = "All'inizio e alla fine" / "Fade in and out",
    }
}

choices! {
    Media {
        PlayPause = "Play / Pausa" / "Play / Pause",
        Previous = "Brano precedente" / "Previous track",
        Next = "Brano successivo" / "Next track",
        Stop = "Ferma" / "Stop",
        Mute = "Muto" / "Mute",
        VolumeUp = "Volume su" / "Volume up",
        VolumeDown = "Volume giù" / "Volume down",
    }
}

choices! {
    Bright {
        Up = "Aumenta" / "Increase",
        Down = "Diminuisci" / "Decrease",
        Max = "Massima" / "Maximum",
        High = "Alta" / "High",
        Medium = "Media" / "Medium",
        Low = "Bassa" / "Low",
        Min = "Minima" / "Minimum",
    }
}

choices! {
    /// Holding the key of a program.
    Hold {
        None = "Niente" / "Nothing",
        Quit = "Chiudi il programma" / "Quit the program",
        Kill = "Forza la chiusura" / "Force quit",
    }
}

choices! {
    /// When a timer runs out.
    Alarm {
        Bell = "Campanella" / "Bell",
        Chime = "Rintocco" / "Chime",
        Clock = "Sveglia" / "Alarm clock",
        Ring = "Squillo" / "Ring",
        Custom = "Un mio suono" / "Custom sound",
        None = "Nessuno" / "None",
    }
}

choices! {
    /// Of the GoXLR Mini.
    Mixer {
        Fader1 = "Cursore 1" / "Fader 1",
        Fader2 = "Cursore 2" / "Fader 2",
        Fader3 = "Cursore 3" / "Fader 3",
        Mic = "Tasto del microfono" / "Mic button",
    }
}

/// The keys held with another one, left and right told apart.
pub const MODIFIERS: [(u8, u16, &str); 8] = [
    (1, 0xA2, "Ctrl"),
    (2, 0xA0, "Shift"),
    (4, 0xA4, "Alt"),
    (8, 0x5B, "Win"),
    (16, 0xA3, "Ctrl dx"),
    (32, 0xA1, "Shift dx"),
    (64, 0xA5, "Alt Gr"),
    (128, 0x5C, "Win dx"),
];

/// Some keys together. `key` 0: only the modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcut {
    pub modifiers: u8,
    pub key: u16,
}

impl Shortcut {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    /// A file, or a folder to take one from by chance.
    pub path: String,
    pub mode: PlayMode,
    pub fade: Fade,
    /// Seconds.
    pub fade_len: f32,
    /// The device by name; empty: the default one.
    pub device: String,
    pub volume: Option<u8>,
}

/// An action a plugin does.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginAction {
    /// The plugin knows it by this ("context").
    pub id: u64,
    pub plugin: String,
    /// The name the plugin gives it, for programs and for people.
    pub action: String,
    pub name: String,
    /// The group it is listed in.
    pub from: String,
    /// Of the plugin, which alone knows what they are.
    pub settings: Value,
    pub states: usize,
    /// With two states it changes at each press.
    pub automatic: bool,
    pub in_multi: bool,
    /// As a step of another action: the state it should bring.
    pub wanted: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Action {
    Multi {
        steps: Vec<Action>,
    },
    MultiSwitch {
        steps: [Vec<Action>; 2],
    },
    Random {
        steps: Vec<Action>,
    },
    /// One action each for a press, two presses, a long one.
    Logic {
        steps: [Option<Box<Action>>; 3],
    },
    /// Only among the steps of another one.
    Delay {
        ms: u32,
    },
    Folder {
        id: u64,
    },
    Back,
    Profile {
        id: u64,
        page: Option<usize>,
    },
    PreviousPage,
    NextPage,
    GoToPage {
        page: usize,
    },
    PageIndicator,
    PlayAudio(Sound),
    StopAudio,
    Timer {
        seconds: u32,
        alarm: Alarm,
        file: String,
    },
    Brightness {
        to: Bright,
    },
    Sleep,
    VirtualDeck,
    Website {
        url: String,
        browser: bool,
    },
    Hotkey {
        keys: Vec<Shortcut>,
    },
    HotkeySwitch {
        keys: [Shortcut; 2],
    },
    Open {
        path: String,
        arguments: String,
    },
    OpenApp {
        name: String,
        id: String,
        /// Its program file, if Windows tells.
        exe: String,
        front: bool,
        hold: Hold,
    },
    Close {
        path: String,
        force: bool,
    },
    Text {
        text: String,
        paste: bool,
        enter: bool,
    },
    Multimedia {
        key: Media,
    },
    Cover,
    Shuffle,
    Repeat,
    MixerMute {
        what: Mixer,
    },
    HeadsetUse,
    HeadsetMute,
    Plugin(PluginAction),
}

impl Action {
    /// Those of plugins: itself, or its steps.
    pub fn plugins(&self) -> Vec<&PluginAction> {
        let all: Vec<&Action> = match self {
            Action::Plugin(p) => return vec![p],
            Action::Multi { steps } | Action::Random { steps } => steps.iter().collect(),
            Action::MultiSwitch { steps } => steps.iter().flatten().collect(),
            Action::Logic { steps } => steps.iter().flatten().map(|s| &**s).collect(),
            _ => return Vec::new(),
        };
        all.into_iter().flat_map(Action::plugins).collect()
    }

    pub fn plugins_mut(&mut self) -> Vec<&mut PluginAction> {
        let all: Vec<&mut Action> = match self {
            Action::Plugin(p) => return vec![p],
            Action::Multi { steps } | Action::Random { steps } => steps.iter_mut().collect(),
            Action::MultiSwitch { steps } => steps.iter_mut().flatten().collect(),
            Action::Logic { steps } => steps.iter_mut().flatten().map(|s| &mut **s).collect(),
            _ => return Vec::new(),
        };
        all.into_iter().flat_map(Action::plugins_mut).collect()
    }

    /// How many looks a key with it has.
    pub fn states(&self) -> usize {
        match self {
            Action::Plugin(p) => p.states.clamp(1, STATES),
            _ if self.has_two_states() => 2,
            _ => 1,
        }
    }
}

/// An action of a plugin, and the key it is on.
pub struct Held<'a> {
    pub kind: &'static Kind,
    pub slot: usize,
    pub key: u64,
    pub state: usize,
    /// Not a step of another action.
    pub alone: bool,
    pub action: &'a mut PluginAction,
}

/// How a key looks, in one of its states.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub title: String,
    pub show_title: bool,
    pub align: Align,
    /// Empty: the usual one.
    pub font: String,
    pub size: u8,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub color: [u8; 3],
    /// A file in the folder of the pictures.
    pub image: Option<String>,
    /// A sign in the place of the action's own.
    pub glyph: Option<u32>,
    pub ink: [u8; 3],
    pub background: [u8; 3],
}

impl Default for Look {
    fn default() -> Self {
        Self {
            title: String::new(),
            show_title: true,
            align: Align::Bottom,
            font: String::new(),
            size: 12,
            bold: false,
            italic: false,
            underline: false,
            color: [255; 3],
            image: None,
            glyph: None,
            ink: [255; 3],
            background: [0; 3],
        }
    }
}

impl Look {
    /// The way titles are written in `other`, over this one.
    pub fn write_as(&mut self, other: &Look) {
        *self = Look {
            title: std::mem::take(&mut self.title),
            image: self.image.take(),
            glyph: self.glyph,
            ink: self.ink,
            background: self.background,
            ..other.clone()
        };
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub id: u64,
    pub action: Action,
    /// One for each state; at least one.
    pub looks: Vec<Look>,
    #[serde(default)]
    pub state: usize,
}

impl Key {
    pub fn new(action: Action, look: &Look) -> Self {
        let mut look = look.clone();
        look.title.clear();
        look.image = None;
        let states = action.states();
        Self {
            id: new_id(),
            looks: vec![look; states],
            action,
            state: 0,
        }
    }

    /// Another one like it, on its own.
    pub fn copy(&self) -> Self {
        let mut new = self.clone();
        new.id = new_id();
        for action in new.action.plugins_mut() {
            action.id = new_id();
        }
        new
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub name: String,
    /// A picture behind all the keys.
    pub background: Option<String>,
    pub keys: BTreeMap<usize, Key>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub id: u64,
    pub name: String,
    /// Chosen by itself while this program is in front.
    pub app: Option<String>,
    /// Never empty.
    pub pages: Vec<Page>,
    pub folders: BTreeMap<u64, Page>,
    /// On every page.
    pub pinned: BTreeMap<usize, Key>,
}

impl Profile {
    pub fn new(name: String) -> Self {
        Self {
            id: new_id(),
            name,
            pages: vec![Page::default()],
            ..Self::default()
        }
    }

    /// A copy of a key of the profile `from`, for this one: with a copy of
    /// its folder, if it opens one.
    pub fn adopt(&mut self, key: &Key, from: &Profile) -> Key {
        let mut new = key.copy();
        if let Action::Folder { id } = &mut new.action {
            let theirs = std::mem::replace(id, new_id());
            // There first, for a folder that opens itself.
            self.folders.insert(*id, Page::default());
            let page = from.folders.get(&theirs).cloned().unwrap_or_default();
            // It is not found again from inside itself.
            let mut rest = from.clone();
            rest.folders.remove(&theirs);
            let page = self.adopt_page(&page, &rest);
            self.folders.insert(*id, page);
        }
        new
    }

    pub fn adopt_page(&mut self, page: &Page, from: &Profile) -> Page {
        let keys = page.keys.iter();
        Page {
            keys: keys.map(|(slot, k)| (*slot, self.adopt(k, from))).collect(),
            ..page.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// The model it is for: each has a file of its own.
    #[serde(skip)]
    pub kind: &'static Kind,
    pub version: u32,
    /// The app drives the device.
    pub enabled: bool,
    pub name: String,
    pub brightness: u8,
    /// Quarter turns clockwise.
    pub turns: u8,
    /// Minutes; 0: never.
    pub sleep_after: u32,
    pub screensaver: Option<String>,
    pub show_progress: bool,
    /// The plugins kept still.
    pub plugins_off: Vec<String>,
    /// How titles are written on new keys.
    pub look: Look,
    /// Never empty.
    pub profiles: Vec<Profile>,
    /// The one to start from.
    pub first: u64,
}

impl Default for Config {
    fn default() -> Self {
        let profile = Profile::new(tr("Profilo predefinito", "Default profile").to_owned());
        let kind = <&Kind>::default();
        Self {
            kind,
            version: 1,
            enabled: true,
            name: kind.name.to_owned(),
            brightness: 70,
            turns: 0,
            sleep_after: 0,
            screensaver: None,
            show_progress: true,
            plugins_off: Vec::new(),
            look: Look::default(),
            first: profile.id,
            profiles: vec![profile],
        }
    }
}

/// What is on the device now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Place {
    pub profile: u64,
    pub page: usize,
    /// The folders opened, one in the other.
    pub folders: Vec<u64>,
}

/// Different from every other.
pub fn new_id() -> u64 {
    static LAST: Mutex<u64> = Mutex::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_micros() as u64);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    *last = now.max(*last + 1);
    *last
}

impl Config {
    /// What a model starts with.
    pub fn of(kind: &'static Kind) -> Self {
        let mut new = Self {
            kind,
            name: kind.name.to_owned(),
            ..Self::default()
        };
        // Its sensors go through the pages, as they do with Elgato's program.
        let actions = [Action::PreviousPage, Action::NextPage];
        for (i, action) in actions.into_iter().enumerate() {
            if let Some(slot) = kind.number_of(Slot::Sensor(i)) {
                let key = Key::new(action, &new.look);
                new.profiles[0].pinned.insert(slot, key);
            }
        }
        new
    }

    /// `None` if there is no file yet; one that cannot be read is put aside.
    pub fn load(file: &Path, kind: &'static Kind) -> Option<Self> {
        let text = std::fs::read_to_string(file).ok()?;
        match serde_json::from_str::<Self>(&text) {
            Ok(mut config) => {
                config.kind = kind;
                config.mend();
                Some(config)
            }
            Err(e) => {
                tracing::warn!(error = %e, "stream deck settings put aside");
                let _ = std::fs::rename(file, file.with_extension("json.invalid"));
                None
            }
        }
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let part = file.with_extension("json.tmp");
        std::fs::write(&part, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(part, file)
    }

    /// What the rest counts on, whatever was in the file.
    pub fn mend(&mut self) {
        if self.profiles.is_empty() {
            self.profiles = Self::default().profiles;
        }
        for profile in &mut self.profiles {
            if profile.pages.is_empty() {
                profile.pages.push(Page::default());
            }
            let pages = profile.pages.iter_mut().chain(profile.folders.values_mut());
            let keys = pages.map(|p| &mut p.keys);
            for keys in keys.chain([&mut profile.pinned]) {
                keys.retain(|slot, _| *slot < self.kind.slots());
                for key in keys.values_mut() {
                    let states = key.action.states();
                    key.looks.resize_with(states, Look::default);
                    key.state = key.state.min(states - 1);
                }
            }
        }
        if !self.profiles.iter().any(|p| p.id == self.first) {
            self.first = self.profiles[0].id;
        }
        self.brightness = self.brightness.min(100);
        self.turns %= 4;
    }

    pub fn start(&self) -> Place {
        Place {
            profile: self.first,
            ..Place::default()
        }
    }

    pub fn profile(&self, id: u64) -> &Profile {
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .unwrap_or(&self.profiles[0])
    }

    pub fn profile_mut(&mut self, id: u64) -> &mut Profile {
        let at = self.profiles.iter().position(|p| p.id == id);
        &mut self.profiles[at.unwrap_or(0)]
    }

    /// `place` with what is no longer there left out.
    pub fn valid(&self, place: &Place) -> Place {
        let profile = self.profile(place.profile);
        let there = |id: &&u64| profile.folders.contains_key(id);
        let same = profile.id == place.profile;
        Place {
            profile: profile.id,
            page: if same {
                place.page.min(profile.pages.len() - 1)
            } else {
                0
            },
            folders: if same {
                place.folders.iter().take_while(there).copied().collect()
            } else {
                Vec::new()
            },
        }
    }

    pub fn page(&self, place: &Place) -> &Page {
        let profile = self.profile(place.profile);
        place
            .folders
            .last()
            .and_then(|id| profile.folders.get(id))
            .unwrap_or_else(|| &profile.pages[place.page.min(profile.pages.len() - 1)])
    }

    pub fn page_mut(&mut self, place: &Place) -> &mut Page {
        let place = self.valid(place);
        let profile = self.profile_mut(place.profile);
        if let Some(id) = place.folders.last() {
            profile.folders.get_mut(id).expect("checked above")
        } else {
            &mut profile.pages[place.page]
        }
    }

    fn is_pinned(&self, place: &Place, slot: usize) -> bool {
        place.folders.is_empty() && self.profile(place.profile).pinned.contains_key(&slot)
    }

    /// The key there, and whether it is on every page.
    pub fn key(&self, place: &Place, slot: usize) -> Option<(&Key, bool)> {
        if self.is_pinned(place, slot) {
            let key = self.profile(place.profile).pinned.get(&slot)?;
            return Some((key, true));
        }
        self.page(place).keys.get(&slot).map(|k| (k, false))
    }

    fn keys_mut(&mut self, place: &Place, slot: usize) -> &mut BTreeMap<usize, Key> {
        if self.is_pinned(place, slot) {
            &mut self.profile_mut(place.profile).pinned
        } else {
            &mut self.page_mut(place).keys
        }
    }

    pub fn key_mut(&mut self, place: &Place, slot: usize) -> Option<&mut Key> {
        self.keys_mut(place, slot).get_mut(&slot)
    }

    /// Every key, with its place on its page.
    pub fn keys_all(&mut self) -> impl Iterator<Item = (usize, &mut Key)> {
        let keys = self.profiles.iter_mut().flat_map(|p| {
            let pages = p.pages.iter_mut().chain(p.folders.values_mut());
            pages.map(|p| &mut p.keys).chain([&mut p.pinned])
        });
        keys.flat_map(|k| k.iter_mut().map(|(slot, key)| (*slot, key)))
    }

    /// Wherever it is.
    pub fn find_key(&mut self, id: u64) -> Option<&mut Key> {
        self.keys_all().map(|(_, k)| k).find(|k| k.id == id)
    }

    /// The action of a plugin with this id, wherever it is.
    pub fn held(&mut self, id: u64) -> Option<Held<'_>> {
        let kind = self.kind;
        self.keys_all().find_map(|(slot, k)| {
            let (key, state) = (k.id, k.state);
            let alone = matches!(k.action, Action::Plugin(_));
            let action = k.action.plugins_mut().into_iter().find(|p| p.id == id)?;
            Some(Held {
                kind,
                slot,
                key,
                state,
                alone,
                action,
            })
        })
    }

    /// Puts a key there; the one in its place is given back.
    pub fn put(&mut self, place: &Place, slot: usize, key: Key) -> Option<Key> {
        self.keys_mut(place, slot).insert(slot, key)
    }

    pub fn take(&mut self, place: &Place, slot: usize) -> Option<Key> {
        self.keys_mut(place, slot).remove(&slot)
    }

    /// Two keys change places.
    pub fn swap(&mut self, place: &Place, a: usize, b: usize) {
        let (one, two) = (self.take(place, a), self.take(place, b));
        if let Some(key) = one {
            self.put(place, b, key);
        }
        if let Some(key) = two {
            self.put(place, a, key);
        }
    }

    /// On every page, or on this one only.
    pub fn pin(&mut self, place: &Place, slot: usize) {
        if self.is_pinned(place, slot) {
            let profile = self.profile_mut(place.profile);
            if let Some(key) = profile.pinned.remove(&slot) {
                self.page_mut(place).keys.insert(slot, key);
            }
        } else if let Some(key) = self.page_mut(place).keys.remove(&slot) {
            self.profile_mut(place.profile).pinned.insert(slot, key);
        }
    }

    /// A new folder, with the key that leads out of it.
    pub fn new_folder(&mut self, profile: u64) -> u64 {
        let id = new_id();
        let mut page = Page::default();
        page.keys.insert(0, Key::new(Action::Back, &self.look));
        self.profile_mut(profile).folders.insert(id, page);
        id
    }

    /// The key goes in a new folder, whose key takes its place.
    pub fn move_to_folder(&mut self, place: &Place, slot: usize) {
        let Some(key) = self.take(place, slot) else {
            return;
        };
        let id = self.new_folder(place.profile);
        let folder = Key::new(Action::Folder { id }, &self.look);
        self.put(place, slot, folder);
        let profile = self.profile_mut(place.profile);
        if let Some(page) = profile.folders.get_mut(&id) {
            page.keys.insert(1, key);
        }
    }

    /// The folders no key opens any more go away.
    pub fn drop_lost_folders(&mut self) {
        for profile in &mut self.profiles {
            loop {
                let used: Vec<u64> = (profile.pages.iter())
                    .chain(profile.folders.values())
                    .map(|p| &p.keys)
                    .chain([&profile.pinned])
                    .flat_map(|k| k.values())
                    .filter_map(|k| match k.action {
                        Action::Folder { id } => Some(id),
                        _ => None,
                    })
                    .collect();
                let before = profile.folders.len();
                profile.folders.retain(|id, _| used.contains(id));
                if profile.folders.len() == before {
                    break;
                }
            }
        }
    }
}

pub fn profile_pictures(profile: &Profile) -> Vec<&str> {
    let pages = || profile.pages.iter().chain(profile.folders.values());
    let keys = pages().map(|p| &p.keys).chain([&profile.pinned]);
    keys.flat_map(|k| k.values())
        .flat_map(|k| k.looks.iter().filter_map(|l| l.image.as_deref()))
        .chain(pages().filter_map(|p| p.background.as_deref()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Key {
        let action = Action::Text {
            text: t.into(),
            paste: false,
            enter: false,
        };
        Key::new(action, &Look::default())
    }

    #[test]
    fn it_is_saved_and_read_back() {
        let folder = std::env::temp_dir().join(format!("cygnus-deck-{}", new_id()));
        let file = folder.join("streamdeck.json");
        let mini = <&Kind>::default();
        assert!(Config::load(&file, mini).is_none());
        let mut config = Config::default();
        let place = config.start();
        config.put(&place, 3, text("a"));
        for item in super::super::actions::all() {
            config.put(&place, 0, Key::new((item.make)(), &Look::default()));
            config.save(&file).unwrap();
            assert_eq!(Config::load(&file, mini).unwrap(), config);
        }
        std::fs::write(&file, "{").unwrap();
        assert!(Config::load(&file, mini).is_none());
        assert!(file.with_extension("json.invalid").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn each_model_keeps_all_its_keys() {
        for kind in &device::streamdeck::KINDS {
            let mut config = Config::of(kind);
            let place = config.start();
            let last = kind.slots() - 1;
            config.put(&place, last, text("a"));
            config.put(&place, last + 1, text("b"));
            config.mend();
            assert!(config.key(&place, last).is_some(), "{}", kind.name);
            assert!(config.key(&place, last + 1).is_none(), "{}", kind.name);
        }
        let neo = Config::of(Kind::with_id("neo").unwrap());
        let next = neo.key(&neo.start(), 9).unwrap();
        assert_eq!((&next.0.action, next.1), (&Action::NextPage, true));
        assert_eq!(Config::of(<&Kind>::default()).profiles[0].pinned.len(), 0);
    }

    #[test]
    fn what_is_missing_is_mended() {
        let mut config: Config = serde_json::from_str(r#"{"profiles":[],"turns":9}"#).unwrap();
        config.mend();
        assert_eq!(config.profiles.len(), 1);
        assert_eq!(config.first, config.profiles[0].id);
        assert_eq!(config.turns, 1);
        let place = Place {
            profile: 1,
            page: 9,
            folders: vec![4],
        };
        assert_eq!(config.valid(&place), config.start());
    }

    #[test]
    fn keys_move_pin_and_go_in_folders() {
        let mut c = Config::default();
        let place = c.start();
        let key = text("a");
        c.put(&place, 0, key.clone());
        c.swap(&place, 0, 5);
        assert!(c.key(&place, 0).is_none());
        assert_eq!(c.key(&place, 5), Some((&key, false)));

        c.profile_mut(place.profile).pages.push(Page::default());
        let second = Place {
            page: 1,
            ..place.clone()
        };
        c.pin(&place, 5);
        assert_eq!(c.key(&second, 5), Some((&key, true)));
        c.pin(&second, 5);
        assert_eq!(c.key(&second, 5), Some((&key, false)));
        assert!(c.key(&place, 5).is_none());

        c.move_to_folder(&second, 5);
        let Action::Folder { id } = c.key(&second, 5).unwrap().0.action else {
            panic!("a folder is there");
        };
        let inside = Place {
            folders: vec![id],
            ..second.clone()
        };
        assert_eq!(c.key(&inside, 0).unwrap().0.action, Action::Back);
        assert_eq!(c.key(&inside, 1), Some((&key, false)));
        assert!(c.find_key(key.id).is_some());
        c.drop_lost_folders();
        assert_eq!(c.valid(&inside), inside);
        c.take(&second, 5);
        c.drop_lost_folders();
        assert_eq!(c.valid(&inside), second);
    }

    #[test]
    fn ids_never_repeat() {
        let ids: std::collections::HashSet<u64> = (0..5000).map(|_| new_id()).collect();
        assert_eq!(ids.len(), 5000);
    }
}
