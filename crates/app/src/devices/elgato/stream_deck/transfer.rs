//! Keys and profiles from and to files: those of this app, with their
//! pictures inside, and the profiles of Elgato's program, which are only
//! read to be copied.

use super::draw::Pictures;
use super::model::{
    Action, Align, Bright, Config, Fade, Key, Look, Media, Page, PlayMode, PluginAction, Profile,
    Shortcut, Sound, new_id, profile_pictures,
};
use super::package::{self, Plugin};
use device::streamdeck::{Kind, Slot};
use i18n::tr;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What a file of this app holds.
#[derive(Serialize, Deserialize)]
struct Parcel {
    /// Tells the file from others.
    /// Older files are without it: what they hold tells them.
    #[serde(default)]
    cygnus_deck: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile: Option<Profile>,
    /// The model the profile is for; none: the Mini.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    /// Name and bytes, two letters each.
    pictures: BTreeMap<String, String>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let pairs = text.as_bytes().chunks(2);
    pairs
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok())
        .collect()
}

fn pack(pictures: &Pictures, names: Vec<&str>) -> BTreeMap<String, String> {
    let read = |n: &str| Some((n.to_owned(), hex(&pictures.read(n)?)));
    names.into_iter().filter_map(read).collect()
}

fn write(file: &Path, parcel: &Parcel) -> Result<(), String> {
    let text = serde_json::to_string(parcel).map_err(|e| e.to_string())?;
    std::fs::write(file, text).map_err(|e| e.to_string())
}

pub fn export_key(file: &Path, key: &Key, pictures: &Pictures) -> Result<(), String> {
    let names = key.looks.iter().filter_map(|l| l.image.as_deref());
    let parcel = Parcel {
        cygnus_deck: 1,
        pictures: pack(pictures, names.collect()),
        key: Some(key.clone()),
        profile: None,
        model: None,
    };
    write(file, &parcel)
}

pub fn export_profile(
    file: &Path,
    profile: &Profile,
    pictures: &Pictures,
    kind: &Kind,
) -> Result<(), String> {
    let parcel = Parcel {
        cygnus_deck: 1,
        model: Some(kind.id.to_owned()),
        pictures: pack(pictures, profile_pictures(profile)),
        key: None,
        profile: Some(profile.clone()),
    };
    write(file, &parcel)
}

fn read(file: &Path, pictures: &Pictures) -> Result<Parcel, String> {
    let wrong = || {
        tr(
            "Non è un file esportato da questa app.",
            "Not a file exported by this app.",
        )
        .to_owned()
    };
    let text = std::fs::read_to_string(file).map_err(|_| wrong())?;
    let parcel: Parcel = serde_json::from_str(&text).map_err(|_| wrong())?;
    if parcel.cygnus_deck == 0 && parcel.key.is_none() && parcel.profile.is_none() {
        return Err(wrong());
    }
    // Their names come from what they hold: they find themselves again.
    for bytes in parcel.pictures.values().filter_map(|p| unhex(p)) {
        pictures.add(&bytes)?;
    }
    Ok(parcel)
}

fn no_such(what: &'static str) -> String {
    tr!("Nel file non c'è {what}.", "The file has no {what}.")
}

pub fn import_key(file: &Path, pictures: &Pictures) -> Result<Key, String> {
    let key = read(file, pictures)?.key;
    let key = key.ok_or_else(|| no_such(tr("un tasto", "key")))?;
    if matches!(key.action, Action::Folder { .. }) {
        // What is in it stayed where it was.
        return Err(no_such(tr("il contenuto della cartella", "folder content")));
    }
    Ok(key.copy())
}

pub fn import_profile(
    file: &Path,
    pictures: &Pictures,
    kind: &'static Kind,
) -> Result<Profile, String> {
    let parcel = read(file, pictures)?;
    let profile = parcel.profile;
    let mut profile = profile.ok_or_else(|| no_such(tr("un profilo", "profile")))?;
    let from = parcel.model.as_deref().and_then(Kind::with_id);
    let from = from.unwrap_or_default();
    if from != kind {
        // Each key stays in its column and row, if they are here too.
        let pages = profile.pages.iter_mut().chain(profile.folders.values_mut());
        for keys in pages.map(|p| &mut p.keys).chain([&mut profile.pinned]) {
            let moved = std::mem::take(keys).into_iter();
            let moved = moved.filter(|(slot, _)| *slot < from.slots());
            *keys = moved
                .filter_map(|(slot, key)| Some((kind.number_of(from.slot(slot))?, key)))
                .collect();
        }
    }
    let name = profile.name.clone();
    Ok(copy_of(&profile, name, kind))
}

/// The same profile, with keys of its own.
pub fn copy_of(profile: &Profile, name: String, kind: &'static Kind) -> Profile {
    let mut new = profile.clone();
    new.id = new_id();
    new.name = name;
    let pages = new.pages.iter_mut().chain(new.folders.values_mut());
    for keys in pages.map(|p| &mut p.keys).chain([&mut new.pinned]) {
        keys.values_mut().for_each(|k| *k = k.copy());
    }
    // Through a whole configuration, which mends what is not right.
    let mut config = Config {
        kind,
        profiles: vec![new],
        ..Config::default()
    };
    config.mend();
    config.profiles.remove(0)
}

/// Where Elgato's program keeps its profiles, if there are some.
pub fn elgato_folder() -> Option<PathBuf> {
    let roaming = std::env::var_os("APPDATA")?;
    let folder = Path::new(&roaming).join(r"Elgato\StreamDeck\ProfilesV3");
    folder.is_dir().then_some(folder)
}

/// What was read from Elgato's program.
pub struct Imported {
    pub profiles: Vec<Profile>,
    /// Keys whose action this app does not have: they keep their looks.
    pub unknown: usize,
}

fn json(file: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// Copies the profiles; those files are only read.
pub fn from_elgato(
    folder: &Path,
    kind: &Kind,
    pictures: &Pictures,
    look: &Look,
    plugins: &[Arc<Plugin>],
) -> Imported {
    let mut out = Imported {
        profiles: Vec::new(),
        unknown: 0,
    };
    let Ok(all) = std::fs::read_dir(folder) else {
        return out;
    };
    let mut all: Vec<PathBuf> = all.flatten().map(|e| e.path()).collect();
    all.retain(|p| p.extension().is_some_and(|e| e == "sdProfile"));
    all.sort();
    // Its plugins are next to its profiles.
    let theirs = folder.parent().map(|f| f.join("Plugins"));
    let theirs = theirs.and_then(|f| std::fs::read_dir(f).ok());
    let theirs: Vec<Plugin> = theirs
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Plugin::read(&e.path()).ok())
        .collect();
    for folder in all {
        let Some(about) = json(&folder.join("manifest.json")) else {
            continue;
        };
        let reader = Reader {
            folder: folder.join("Profiles"),
            kind,
            pictures,
            look,
            plugins,
            theirs: &theirs,
            folders: BTreeMap::new(),
            unknown: 0,
        };
        let (profile, unknown) = reader.profile(&about);
        out.unknown += unknown;
        out.profiles.push(profile);
    }
    out
}

struct Reader<'a> {
    folder: PathBuf,
    kind: &'a Kind,
    pictures: &'a Pictures,
    look: &'a Look,
    /// Those there are here.
    plugins: &'a [Arc<Plugin>],
    /// Those of Elgato's program.
    theirs: &'a [Plugin],
    /// Its folders by its own ids, and ours.
    folders: BTreeMap<String, u64>,
    unknown: usize,
}

fn text<'a>(v: &'a Value, name: &str) -> &'a str {
    v[name].as_str().unwrap_or_default()
}

fn number(v: &Value, name: &str) -> Option<u64> {
    let v = &v[name];
    v.as_u64()
        .or_else(|| v.as_f64().map(|f| f.max(0.0) as u64))
        .or_else(|| v.as_str()?.parse().ok())
}

fn is_on(v: &Value, name: &str) -> bool {
    v[name].as_bool().unwrap_or(false)
}

/// `"C:\a b.exe" -x` in its two parts.
fn command(line: &str) -> (String, String) {
    let line = line.trim();
    match line.strip_prefix('"').and_then(|l| l.split_once('"')) {
        Some((path, rest)) => (path.to_owned(), rest.trim().to_owned()),
        None => (line.to_owned(), String::new()),
    }
}

fn color(text: &str) -> Option<[u8; 3]> {
    let bytes = unhex(text.strip_prefix('#')?)?;
    // With the transparency first when there are four.
    bytes[bytes.len().checked_sub(3)?..].try_into().ok()
}

impl Reader<'_> {
    fn profile(mut self, about: &Value) -> (Profile, usize) {
        let mut profile = Profile::new(text(about, "Name").to_owned());
        if profile.name.is_empty() {
            profile.name = "Stream Deck".to_owned();
        }
        let app = text(about, "AppIdentifier");
        if app.contains('\\') || app.contains('/') {
            profile.app = Some(app.replace('/', "\\"));
        }
        let pages = about["Pages"]["Pages"].as_array();
        let ids: Vec<&str> = pages
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let pages: Vec<Page> = ids.iter().map(|id| self.page(id)).collect();
        if !pages.is_empty() {
            profile.pages = pages;
        }
        // Each folder read may name others.
        loop {
            let left = |id: &&u64| !profile.folders.contains_key(id);
            let next = self.folders.iter().find(|(_, id)| left(id));
            let Some((theirs, ours)) = next.map(|(t, o)| (t.clone(), *o)) else {
                break;
            };
            let page = self.page(&theirs);
            profile.folders.insert(ours, page);
        }
        (profile, self.unknown)
    }

    fn page(&mut self, id: &str) -> Page {
        let mut page = Page::default();
        // Only a folder inside this one.
        if id.contains(['/', '\\', '.']) {
            return page;
        }
        let folder = self.folder.join(id);
        let Some(about) = json(&folder.join("manifest.json")) else {
            return page;
        };
        page.name = text(&about, "Name").to_owned();
        let controllers = about["Controllers"].as_array();
        let keypad = controllers
            .into_iter()
            .flatten()
            .find(|c| text(c, "Type") == "Keypad");
        let actions = keypad.and_then(|k| k["Actions"].as_object());
        for (place, key) in actions.into_iter().flatten() {
            let at = place.split_once(',');
            let at =
                at.and_then(|(x, y)| Some((x.parse::<usize>().ok()?, y.parse::<usize>().ok()?)));
            let Some((column, row)) = at else { continue };
            if let Some(slot) = self.kind.number_of(Slot::Key(column, row)) {
                let key = self.key(key, &folder);
                page.keys.insert(slot, key);
            }
        }
        page
    }

    fn key(&mut self, about: &Value, folder: &Path) -> Key {
        let action = self.action(about);
        // It does nothing, but is still there.
        let nothing = Action::Multi { steps: Vec::new() };
        let known = match &action {
            Some(Action::Plugin(p)) => self.plugins.iter().any(|x| x.action(&p.action).is_some()),
            action => action.is_some(),
        };
        let mut key = Key::new(action.unwrap_or(nothing), self.look);
        if !known {
            self.unknown += 1;
        }
        let states = about["States"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        for (i, look) in key.looks.iter_mut().enumerate() {
            // One picture for both when the other has none.
            let Some(state) = states.get(i).or(states.first()) else {
                continue;
            };
            if let Some(title) = state["Title"].as_str() {
                look.title = title.to_owned();
            }
            look.show_title = state["ShowTitle"].as_bool().unwrap_or(true);
            look.align = match text(state, "TitleAlignment") {
                "top" => Align::Top,
                "middle" => Align::Middle,
                _ => Align::Bottom,
            };
            look.font = text(state, "FontFamily").to_owned();
            if let Some(size) = number(state, "FontSize") {
                look.size = size.clamp(6, 40) as u8;
            }
            let style = text(state, "FontStyle");
            look.bold = style.contains("Bold");
            look.italic = style.contains("Italic");
            look.underline = is_on(state, "FontUnderline");
            look.color = color(text(state, "TitleColor")).unwrap_or(look.color);
            let image = Path::new(text(state, "Image"));
            if let (Some(name), true) = (image.file_name(), image.is_relative())
                && let Ok(bytes) = std::fs::read(folder.join("Images").join(name))
            {
                look.image = self.pictures.add(&bytes).ok();
            }
            // The usual one of a plugin that is not here.
            if look.image.is_none()
                && let Some(bytes) = self.usual(text(about, "UUID"), i)
            {
                look.image = self.pictures.add(&bytes).ok();
            }
        }
        let state = number(about, "State").unwrap_or(0) as usize;
        key.state = state.min(key.looks.len() - 1);
        key
    }

    /// The picture of an action only Elgato's program has the plugin of.
    fn usual(&self, id: &str, state: usize) -> Option<Vec<u8>> {
        if self.plugins.iter().any(|p| p.action(id).is_some()) {
            return None;
        }
        let mut all = self.theirs.iter();
        let (plugin, action) = all.find_map(|p| Some((p, p.action(id)?)))?;
        let state = action.states.get(state).or(action.states.first())?;
        std::fs::read(package::picture(&plugin.folder, &state.image)?).ok()
    }

    /// A lesson about that program: the page with its film, already on this
    /// PC.
    fn lesson(&self, id: &str) -> Option<Action> {
        let name = id.strip_prefix("com.elgato.tutorial.")?;
        let plugin = self.theirs.iter().find(|p| p.action(id).is_some())?;
        let page = package::inside(&plugin.folder, &format!("actions/{name}.html"))?;
        page.is_file().then(|| Action::Open {
            path: page.to_string_lossy().replace('/', "\\"),
            arguments: String::new(),
        })
    }

    /// The steps of an action made of others, in their groups.
    fn steps(&mut self, about: &Value) -> Vec<Vec<Action>> {
        let list = about["Actions"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let grouped = list.iter().any(|a| a["Actions"].is_array());
        let one = [about.clone()];
        let groups = if grouped { list } else { &one };
        let mut out = Vec::new();
        for group in groups {
            let steps = group["Actions"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let steps = steps.iter().filter_map(|s| self.action(s));
            out.push(steps.filter(Action::is_step).collect());
        }
        out
    }

    fn action(&mut self, about: &Value) -> Option<Action> {
        let s = &about["Settings"];
        let id = text(about, "UUID");
        let last = id.rsplit('.').next().unwrap_or_default();
        if let Some(lesson) = self.lesson(id) {
            return Some(lesson);
        }
        if !id.starts_with("com.elgato.streamdeck.") {
            // Without its plugin, what Windows can do of it.
            let found = self.plugins.iter().find_map(|p| Some((p, p.action(id)?)));
            return match (found, music(id, last)) {
                (Some((plugin, action)), _) => {
                    let mut new = strange(about);
                    plugin.describe(action, &mut new);
                    Some(Action::Plugin(new))
                }
                (None, Some(music)) => Some(music),
                // It works once its plugin is installed.
                (None, None) if !id.is_empty() => Some(Action::Plugin(strange(about))),
                _ => None,
            };
        }
        let to = |i: u64| {
            use Bright::{Down, High, Low, Max, Medium, Min, Up};
            [Up, Down, Max, High, Medium, Low, Min]
                .get(i as usize)
                .copied()
        };
        Some(match last {
            "routine" => Action::Multi {
                steps: self.steps(about).into_iter().flatten().collect(),
            },
            "routine2" => {
                let mut groups = self.steps(about).into_iter();
                let mut next = || groups.next().unwrap_or_default();
                Action::MultiSwitch {
                    steps: [next(), next()],
                }
            }
            "random" => Action::Random {
                steps: self.steps(about).into_iter().flatten().collect(),
            },
            "delay" => Action::Delay {
                ms: number(s, "delay")
                    .or(number(s, "Delay"))
                    .unwrap_or(1000)
                    .min(600_000) as u32,
            },
            "openchild" => {
                let theirs = text(s, "ProfileUUID").to_uppercase();
                let ours = *self.folders.entry(theirs).or_insert_with(new_id);
                Action::Folder { id: ours }
            }
            "backtoparent" => Action::Back,
            "previous" => Action::PreviousPage,
            "next" => Action::NextPage,
            // Counted from one there.
            "goto" => Action::GoToPage {
                page: number(s, "PageIndex").unwrap_or(1).saturating_sub(1) as usize,
            },
            "indicator" => Action::PageIndicator,
            "playaudio" => Action::PlayAudio(sound(s)),
            "stopaudio" => Action::StopAudio,
            "brightness" => Action::Brightness {
                to: to(number(s, "actionIdx").unwrap_or(0))?,
            },
            "sleep" => Action::Sleep,
            "website" => Action::Website {
                url: text(s, "path").to_owned(),
                browser: s["openInBrowser"].as_bool().unwrap_or(true),
            },
            "hotkey" => Action::Hotkey { keys: hotkeys(s) },
            "hotkeyswitch" => {
                let keys = hotkeys(s);
                let get = |i: usize| keys.get(i).copied().unwrap_or_default();
                Action::HotkeySwitch {
                    keys: [get(0), get(1)],
                }
            }
            "open" => {
                let (path, arguments) = command(text(s, "path"));
                Action::Open { path, arguments }
            }
            "close" => Action::Close {
                path: command(text(s, "path")).0,
                force: is_on(s, "forceQuit"),
            },
            "text" => Action::Text {
                text: text(s, "pastedText").to_owned(),
                paste: number(s, "typingMode") == Some(1),
                enter: is_on(s, "isSendingEnter"),
            },
            "multimedia" => {
                use Media::{Mute, Next, PlayPause, Previous, Stop, VolumeDown, VolumeUp};
                let all = [Previous, PlayPause, Next, Stop, Mute, VolumeUp, VolumeDown];
                let i = number(s, "actionIdx").unwrap_or(1) as usize;
                Action::Multimedia { key: *all.get(i)? }
            }
            _ => return None,
        })
    }
}

/// An action of a plugin, as Elgato's program saved it.
fn strange(about: &Value) -> PluginAction {
    let settings = &about["Settings"];
    PluginAction {
        id: new_id(),
        plugin: text(&about["Plugin"], "UUID").to_owned(),
        action: text(about, "UUID").to_owned(),
        name: text(about, "Name").to_owned(),
        from: text(&about["Plugin"], "Name").to_owned(),
        settings: if settings.is_object() {
            settings.clone()
        } else {
            Value::Object(Default::default())
        },
        states: about["States"].as_array().map_or(1, |s| s.len().max(1)),
        automatic: true,
        in_multi: true,
        wanted: number(about, "State").unwrap_or(0) as usize,
    }
}

/// The keys of a plugin about music that Windows can do on its own.
fn music(id: &str, last: &str) -> Option<Action> {
    if !id.to_lowercase().contains("spotify") {
        return None;
    }
    let media = |key| Some(Action::Multimedia { key });
    match last {
        "cover" => Some(Action::Cover),
        "playpause" => media(Media::PlayPause),
        "next" => media(Media::Next),
        "previous" | "prev" => media(Media::Previous),
        "shuffle" => Some(Action::Shuffle),
        "repeat" => Some(Action::Repeat),
        _ => None,
    }
}

fn sound(s: &Value) -> Sound {
    use PlayMode::{Loop, Overlap, Restart, StartStop};
    let mode = number(s, "actionType").unwrap_or(1) as usize;
    let fade = number(s, "fadeType").unwrap_or(0) as usize;
    let device = text(s, "outputType");
    Sound {
        path: text(s, "path").to_owned(),
        mode: *[Overlap, StartStop, Restart, Loop]
            .get(mode)
            .unwrap_or(&StartStop),
        fade: *Fade::ALL.get(fade).unwrap_or(&Fade::None),
        fade_len: s["fadeLen"].as_f64().unwrap_or(2.0) as f32,
        // A name in brackets is a choice of the program, not a device.
        device: if device.contains('(') {
            device.to_owned()
        } else {
            String::new()
        },
        volume: Some(number(s, "volume").unwrap_or(50).min(100) as u8),
    }
}

fn hotkeys(s: &Value) -> Vec<Shortcut> {
    let all = s["Hotkeys"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let one = |h: &Value| {
        let bit = |name, bit| if is_on(h, name) { bit } else { 0 };
        // Below zero: none.
        let key = h["VKeyCode"].as_i64().unwrap_or(-1);
        Shortcut {
            modifiers: bit("KeyCtrl", 1)
                | bit("KeyShift", 2)
                | bit("KeyOption", 4)
                | bit("KeyCmd", 8),
            key: if (1..=254).contains(&key) {
                key as u16
            } else {
                0
            },
        }
    };
    let mut keys: Vec<Shortcut> = all.iter().map(one).filter(|k| !k.is_empty()).collect();
    if keys.is_empty() {
        keys.push(Shortcut::default());
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("cygnus-{name}-{}", new_id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(2, 2)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn a_profile_goes_and_comes_back() {
        let here = folder("transfer");
        let pictures = Pictures::new(here.join("one"));
        let mut profile = Profile::new("Uno".into());
        let mut key = Key::new(Action::Sleep, &Look::default());
        key.looks[0].image = Some(pictures.add(&png()).unwrap());
        profile.pages[0].keys.insert(4, key.clone());
        let file = here.join("a.json");
        let mini = <&Kind>::default();
        export_profile(&file, &profile, &pictures, mini).unwrap();

        let others = Pictures::new(here.join("two"));
        // The second of the second row, wherever that is.
        for (model, slot) in [("xl", 9), ("plus", 5), ("mk2", 6)] {
            let there = import_profile(&file, &others, Kind::with_id(model).unwrap()).unwrap();
            let slots: Vec<usize> = there.pages[0].keys.keys().copied().collect();
            assert_eq!(slots, [slot], "{model}");
        }
        let pedal = Kind::with_id("pedal").unwrap();
        let there = import_profile(&file, &others, pedal).unwrap();
        assert!(there.pages[0].keys.is_empty());
        let back = import_profile(&file, &others, mini).unwrap();
        assert_ne!(back.id, profile.id);
        let found = &back.pages[0].keys[&4];
        assert_ne!(found.id, key.id);
        assert_eq!((&found.action, &found.looks), (&key.action, &key.looks));
        assert!(
            others
                .read(found.looks[0].image.as_ref().unwrap())
                .is_some()
        );
        assert!(import_key(&file, &others).is_err());

        export_key(&file, &key, &pictures).unwrap();
        assert_eq!(import_key(&file, &others).unwrap().looks, key.looks);
        std::fs::write(&file, "{}").unwrap();
        assert!(import_profile(&file, &others, mini).is_err());
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn a_profile_of_elgato_is_read() {
        let here = folder("elgato");
        let profile = here.join("A.sdProfile");
        let page = |id: &str, actions: Value| {
            let folder = profile.join("Profiles").join(id);
            std::fs::create_dir_all(folder.join("Images")).unwrap();
            let about =
                json!({"Controllers": [{"Type": "Keypad", "Actions": actions}], "Name": ""});
            std::fs::write(folder.join("manifest.json"), about.to_string()).unwrap();
            folder
        };
        let one = page(
            "P1",
            json!({
                "2,1": {
                    "UUID": "com.elgato.streamdeck.system.open",
                    "Settings": {"path": "\"C:\\a b.exe\" -x"},
                    "State": 0,
                    "States": [{"Title": "Ciao", "FontSize": 16, "FontStyle": "Bold",
                        "TitleAlignment": "top", "TitleColor": "#0a0b0c", "Image": "Images/i.png"}]
                },
                "0,0": {"UUID": "com.elgato.streamdeck.profile.openchild",
                    "Settings": {"ProfileUUID": "f1"}, "States": [{}]},
                "1,0": {"UUID": "com.other.lamp.on", "Settings": {}, "States": [{}]},
                "4,4": {"UUID": "com.elgato.streamdeck.page.next", "Settings": {}},
            }),
        );
        std::fs::write(one.join("Images").join("i.png"), png()).unwrap();
        page(
            "F1",
            json!({
                "0,0": {"UUID": "com.elgato.streamdeck.profile.backtoparent"},
                "1,0": {"UUID": "com.elgato.streamdeck.system.hotkey", "Settings": {"Hotkeys": [
                    {"KeyCmd": true, "VKeyCode": 190}, {"VKeyCode": -1}]}},
                "2,0": {"UUID": "com.example.spotify.playpause", "State": 1, "States": [{}, {}]},
            }),
        );
        let about = json!({"Name": "Mio", "Pages": {"Pages": ["P1"], "Current": "P1"}});
        std::fs::write(profile.join("manifest.json"), about.to_string()).unwrap();

        let pictures = Pictures::new(here.join("mine"));
        let xl = Kind::with_id("xl").unwrap();
        let large = from_elgato(&here, xl, &pictures, &Look::default(), &[]);
        assert!(large.profiles[0].pages[0].keys.contains_key(&10));
        let mini = <&Kind>::default();
        let mut found = from_elgato(&here, mini, &pictures, &Look::default(), &[]);
        assert_eq!((found.profiles.len(), found.unknown), (1, 1));
        let p = found.profiles.remove(0);
        let Action::Plugin(lamp) = &p.pages[0].keys[&1].action else {
            panic!("the action of a plugin");
        };
        assert_eq!(lamp.action, "com.other.lamp.on");
        assert_eq!(
            (p.name.as_str(), p.pages.len(), p.pages[0].keys.len()),
            ("Mio", 1, 3)
        );
        let open = &p.pages[0].keys[&5];
        let action = Action::Open {
            path: "C:\\a b.exe".into(),
            arguments: "-x".into(),
        };
        assert_eq!(open.action, action);
        let look = &open.looks[0];
        assert_eq!(
            (look.title.as_str(), look.size, look.bold),
            ("Ciao", 16, true)
        );
        assert_eq!((look.align, look.color), (Align::Top, [10, 11, 12]));
        assert!(look.image.is_some());
        let Action::Folder { id } = p.pages[0].keys[&0].action else {
            panic!("a folder");
        };
        let inside = &p.folders[&id].keys;
        assert_eq!(inside[&0].action, Action::Back);
        let keys = vec![Shortcut {
            modifiers: 8,
            key: 190,
        }];
        assert_eq!(inside[&1].action, Action::Hotkey { keys });
        assert_eq!((inside[&2].looks.len(), inside[&2].state), (2, 1));
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn lessons_keep_their_picture_and_film() {
        let here = folder("lessons");
        let plugin = here.join("Plugins").join("com.elgato.tutorial.sdPlugin");
        std::fs::create_dir_all(plugin.join("actions")).unwrap();
        std::fs::create_dir_all(plugin.join("icons")).unwrap();
        let about = json!({"Name": "Tutorial", "UUID": "com.elgato.tutorial", "Version": "1.0",
            "CodePath": "app.html", "Actions": [{"UUID": "com.elgato.tutorial.folders",
                "Name": "Folders", "States": [{"Image": "icons/tutorials"}]}]});
        std::fs::write(plugin.join("manifest.json"), about.to_string()).unwrap();
        std::fs::write(plugin.join("app.html"), "").unwrap();
        std::fs::write(plugin.join("actions").join("folders.html"), "").unwrap();
        std::fs::write(plugin.join("icons").join("tutorials@2x.png"), png()).unwrap();
        let profile = here.join("ProfilesV3").join("A.sdProfile");
        let page = profile.join("Profiles").join("P1");
        std::fs::create_dir_all(&page).unwrap();
        let about = json!({"Name": "Mio", "Pages": {"Pages": ["P1"]}});
        std::fs::write(profile.join("manifest.json"), about.to_string()).unwrap();
        let about = json!({"Controllers": [{"Type": "Keypad", "Actions": {
            "0,1": {"UUID": "com.elgato.tutorial.folders", "States": [{"Title": "Folders"}]},
        }}]});
        std::fs::write(page.join("manifest.json"), about.to_string()).unwrap();

        let pictures = Pictures::new(here.join("mine"));
        let mini = <&Kind>::default();
        let theirs = here.join("ProfilesV3");
        let found = from_elgato(&theirs, mini, &pictures, &Look::default(), &[]);
        assert_eq!(found.unknown, 0);
        let key = &found.profiles[0].pages[0].keys[&3];
        let Action::Open { path, .. } = &key.action else {
            panic!("its film");
        };
        assert!(path.ends_with(r"com.elgato.tutorial.sdPlugin\actions\folders.html"));
        assert_eq!(key.looks[0].title, "Folders");
        assert!(key.looks[0].image.is_some());
        std::fs::remove_dir_all(here).unwrap();
    }

    /// The profiles of this PC, only counted.
    #[test]
    #[ignore = "needs the profiles of Elgato's program"]
    fn the_profiles_of_this_pc_are_read() {
        let here = folder("mine");
        let pictures = Pictures::new(here.clone());
        let folder = elgato_folder().unwrap();
        let mini = <&Kind>::default();
        let found = from_elgato(&folder, mini, &pictures, &Look::default(), &[]);
        for p in &found.profiles {
            let pages = p.pages.iter().chain(p.folders.values());
            let keys: Vec<&Key> = pages.flat_map(|p| p.keys.values()).collect();
            let images = keys.iter().filter(|k| k.looks[0].image.is_some()).count();
            println!(
                "pages {} folders {} keys {} images {images} unknown {}",
                p.pages.len(),
                p.folders.len(),
                keys.len(),
                found.unknown
            );
        }
        std::fs::remove_dir_all(here).unwrap();
    }
}
