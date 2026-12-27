//! The plugins on the disk: what each says of itself, and how one is taken
//! from its file or folder. Written after the documents Elgato publishes
//! for those who make plugins (docs.elgato.com/streamdeck/sdk).

use super::model::{Action, PluginAction, new_id};
use hub_i18n::tr;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// Of a whole plugin, unpacked.
const LARGEST: u64 = 1 << 30;
const MOST_FILES: usize = 50_000;
/// A key can have this many looks.
pub const STATES: usize = 12;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Manifest {
    #[serde(rename = "UUID")]
    uuid: String,
    name: String,
    author: String,
    description: String,
    version: String,
    icon: String,
    category: String,
    category_icon: String,
    code_path: String,
    code_path_win: String,
    /// By kind of computer: only in plugins of the OpenAction project
    /// (openaction.amankhanna.me/manifest.html).
    code_paths: std::collections::HashMap<String, Option<String>>,
    property_inspector_path: String,
    applications_to_monitor: Applications,
    nodejs: Option<Node>,
    #[serde(rename = "OS")]
    os: Vec<System>,
    actions: Vec<About>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Applications {
    windows: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Node {
    version: Value,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct System {
    platform: String,
}

/// An action, as its plugin tells of it.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct About {
    #[serde(rename = "UUID")]
    pub uuid: String,
    pub name: String,
    pub icon: String,
    pub tooltip: String,
    controllers: Vec<String>,
    #[serde(rename = "OS")]
    os: Vec<String>,
    pub property_inspector_path: String,
    pub states: Vec<StateAbout>,
    disable_automatic_states: bool,
    supported_in_multi_actions: bool,
    visible_in_actions_list: bool,
}

impl Default for About {
    fn default() -> Self {
        Self {
            uuid: String::new(),
            name: String::new(),
            icon: String::new(),
            tooltip: String::new(),
            controllers: Vec::new(),
            os: Vec::new(),
            property_inspector_path: String::new(),
            states: Vec::new(),
            disable_automatic_states: false,
            supported_in_multi_actions: true,
            visible_in_actions_list: true,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct StateAbout {
    pub image: String,
    pub name: String,
    pub title: String,
}

/// How its program is run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Code {
    Program(PathBuf),
    /// With the major version of Node.js it was made for.
    Node(PathBuf, u32),
    /// A page, run by a browser nobody sees.
    Page(String),
    /// Only pictures: nothing to run.
    None,
}

#[derive(Debug, Clone)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    pub version: String,
    pub icon: Option<PathBuf>,
    /// The name and the icon of its group in the list.
    pub category: String,
    pub category_icon: Option<PathBuf>,
    pub folder: PathBuf,
    pub code: Code,
    /// The programs it wants to know of.
    pub watches: Vec<String>,
    pub actions: Vec<About>,
}

/// Letters, digits, dots and the like: a folder is named after it.
pub fn is_id(id: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    !id.is_empty()
        && id.len() < 120
        && id.chars().all(plain)
        && !id.starts_with('.')
        && !id.ends_with('.')
}

/// `name` inside `folder`, whatever slashes it has; never outside it.
pub fn inside(folder: &Path, name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    let name = name.trim_start_matches("./");
    let path = Path::new(name);
    let plain = |c: Component| match c {
        // A colon would name a disk or a hidden part of a file.
        Component::Normal(n) => !n.to_string_lossy().contains(':'),
        Component::CurDir => true,
        _ => false,
    };
    (!name.is_empty() && path.components().all(plain)).then(|| folder.join(path))
}

/// The picture named without its ending: the finer one first.
pub fn picture(folder: &Path, name: &str) -> Option<PathBuf> {
    let base = inside(folder, name)?;
    let with = |end: &str| {
        let mut path = base.clone().into_os_string();
        path.push(end);
        PathBuf::from(path)
    };
    let ends = [
        "@2x.png", ".svg", ".png", ".gif", "@2x.jpg", ".jpg", ".jpeg", "",
    ];
    ends.iter().map(|e| with(e)).find(|p| p.is_file())
}

fn protected() -> String {
    tr(
        "Questo plugin è protetto da Elgato: funziona solo nel suo programma.",
        "This plugin is protected by Elgato: it only works in its program.",
    )
    .to_owned()
}

impl Plugin {
    pub fn read(folder: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(folder.join("manifest.json")).map_err(|_| {
            tr(
                "Non è un plugin dello Stream Deck: manca manifest.json.",
                "Not a Stream Deck plugin: manifest.json is missing.",
            )
            .to_owned()
        })?;
        let text = std::str::from_utf8(&bytes).map_err(|_| protected())?;
        let text = text.trim_start_matches('\u{feff}').trim_start();
        if !text.starts_with('{') {
            return Err(protected());
        }
        let about: Manifest = serde_json::from_str(text).map_err(|e| {
            tr!(
                "Il manifest.json del plugin non è leggibile: {e}",
                "The manifest.json of the plugin is not readable: {e}"
            )
        })?;
        // Older ones are only named by their folder.
        let named = folder.file_name().unwrap_or_default().to_string_lossy();
        let named = named.strip_suffix(".sdPlugin").unwrap_or(&named);
        let id = if about.uuid.is_empty() {
            named.to_owned()
        } else {
            about.uuid.clone()
        };
        if !is_id(&id) {
            return Err(tr!(
                "Il plugin ha un nome non valido: {id}",
                "The plugin has an invalid name: {id}"
            ));
        }
        if !about.os.is_empty() && !about.os.iter().any(|o| is_windows(&o.platform)) {
            return Err(tr(
                "Questo plugin non è fatto per Windows.",
                "This plugin is not made for Windows.",
            )
            .to_owned());
        }
        let code = code(folder, &about)?;
        let mut actions = about.actions;
        for action in &mut actions {
            action.states.truncate(STATES);
            if action.property_inspector_path.is_empty() {
                action
                    .property_inspector_path
                    .clone_from(&about.property_inspector_path);
            }
        }
        let names = [&about.category, &about.name, &id];
        let category = names.into_iter().find(|c| !c.is_empty()).cloned();
        Ok(Self {
            category: category.unwrap_or_default(),
            category_icon: picture(folder, &about.category_icon),
            icon: picture(folder, &about.icon).or(picture(folder, &about.category_icon)),
            name: if about.name.is_empty() {
                id.clone()
            } else {
                about.name
            },
            id,
            author: about.author,
            description: about.description,
            version: about.version,
            folder: folder.to_owned(),
            code,
            watches: about.applications_to_monitor.windows,
            actions,
        })
    }

    pub fn action(&self, uuid: &str) -> Option<&About> {
        // Elgato's program does not mind the case.
        self.actions
            .iter()
            .find(|a| a.uuid.eq_ignore_ascii_case(uuid))
    }

    /// Those to choose from: on keys, on this system.
    pub fn listed(&self) -> impl Iterator<Item = &About> {
        self.actions.iter().filter(|a| {
            a.visible_in_actions_list
                && (a.controllers.is_empty() || a.controllers.iter().any(|c| c == "Keypad"))
                && (a.os.is_empty() || a.os.iter().any(|o| is_windows(o)))
        })
    }

    /// A new action of a key.
    pub fn make(&self, about: &About) -> Action {
        let mut action = PluginAction {
            id: new_id(),
            action: about.uuid.clone(),
            settings: Value::Object(Default::default()),
            ..PluginAction::default()
        };
        self.describe(about, &mut action);
        Action::Plugin(action)
    }

    /// Puts in `action` what the plugin says of it now.
    pub fn describe(&self, about: &About, action: &mut PluginAction) {
        action.plugin.clone_from(&self.id);
        action.action.clone_from(&about.uuid);
        action.name.clone_from(&about.name);
        action.from.clone_from(&self.category);
        action.states = about.states.len().max(1);
        action.automatic = !about.disable_automatic_states;
        action.in_multi = about.supported_in_multi_actions;
    }
}

fn is_windows(name: &str) -> bool {
    name.eq_ignore_ascii_case("windows")
}

fn code(folder: &Path, about: &Manifest) -> Result<Code, String> {
    let ours = about.code_paths.get("x86_64-pc-windows-msvc");
    let name = [
        ours.and_then(Option::as_ref),
        Some(&about.code_path_win),
        Some(&about.code_path),
    ];
    let name = (name.into_iter().flatten().find(|n| !n.is_empty())).unwrap_or(&about.code_path);
    if name.is_empty() {
        return Ok(Code::None);
    }
    let missing = || {
        tr!(
            "Nel plugin manca il suo programma: {name}",
            "The program of the plugin is missing: {name}"
        )
    };
    let file = inside(folder, name).ok_or_else(missing)?;
    let start = read_start(&file).ok_or_else(missing)?;
    let kind = file.extension().unwrap_or_default().to_string_lossy();
    match kind.to_ascii_lowercase().as_str() {
        "exe" if start.starts_with(b"MZ") => Ok(Code::Program(file)),
        "exe" => Err(protected()),
        "js" | "mjs" | "cjs" | "html" | "htm" if start.contains(&0) => Err(protected()),
        "js" | "mjs" | "cjs" => {
            let version = about.nodejs.as_ref().map(|n| match &n.version {
                Value::String(s) => s.split('.').next().and_then(|v| v.parse().ok()),
                v => v.as_u64().map(|v| v as u32),
            });
            Ok(Code::Node(file, version.flatten().unwrap_or(20)))
        }
        "html" | "htm" => Ok(Code::Page(name.replace('\\', "/"))),
        other => Err(tr!(
            "Il plugin usa un tipo di programma sconosciuto: {other}",
            "The plugin uses an unknown kind of program: {other}"
        )),
    }
}

fn read_start(file: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut start = Vec::new();
    let file = std::fs::File::open(file).ok()?;
    file.take(4096).read_to_end(&mut start).ok()?;
    Some(start)
}

/// The plugins in a folder, by name; those that cannot be used apart, with
/// the reason.
pub fn read_all(folder: &Path) -> (Vec<Plugin>, Vec<(String, String)>) {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".sdPlugin").filter(|n| is_id(n)) else {
            continue;
        };
        match Plugin::read(&path) {
            Ok(plugin) => good.push(plugin),
            Err(why) => bad.push((id.to_owned(), why)),
        }
    }
    good.sort_by_key(|p| p.name.to_lowercase());
    bad.sort();
    (good, bad)
}

/// Where Elgato's program keeps its plugins, in the roaming folder.
pub const ELGATO: &str = r"Elgato\StreamDeck\Plugins";

pub fn elgato_folder() -> Option<PathBuf> {
    let roaming = std::env::var_os("APPDATA")?;
    let folder = Path::new(&roaming).join(ELGATO);
    folder.is_dir().then_some(folder)
}

/// A plugin unpacked and looked at, not yet put with the others.
#[derive(Debug)]
pub struct Unpacked {
    pub plugin: Plugin,
    /// Gone with this, if the plugin is not installed.
    folder: PathBuf,
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Copies or unpacks `from`, a file or a folder, beside the plugins.
pub fn unpack(from: &Path, plugins: &Path) -> Result<Unpacked, String> {
    if from.is_dir() {
        let name = from.file_name().ok_or("?")?;
        return fill(plugins, |folder| {
            copy(from, &folder.join(name), &mut { LARGEST }, 0)
        });
    }
    let size = std::fs::metadata(from).map_err(|e| e.to_string())?.len();
    if size > LARGEST {
        return Err(too_large());
    }
    unpack_bytes(&std::fs::read(from).map_err(|e| e.to_string())?, plugins)
}

/// The same, from what is in the file.
pub fn unpack_bytes(bytes: &[u8], plugins: &Path) -> Result<Unpacked, String> {
    fill(plugins, |folder| unzip(bytes, folder))
}

fn fill(
    plugins: &Path,
    with: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<Unpacked, String> {
    let folder = plugins.join(format!(".new-{}", new_id()));
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    // From here on it is cleaned up whatever happens.
    let mut out = Unpacked {
        plugin: blank(),
        folder: folder.clone(),
    };
    with(&folder)?;
    let root = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("manifest.json").is_file());
    out.plugin = Plugin::read(&root.unwrap_or(folder.join("none")))?;
    Ok(out)
}

fn blank() -> Plugin {
    Plugin {
        id: String::new(),
        name: String::new(),
        author: String::new(),
        description: String::new(),
        version: String::new(),
        icon: None,
        category: String::new(),
        category_icon: None,
        folder: PathBuf::new(),
        code: Code::None,
        watches: Vec::new(),
        actions: Vec::new(),
    }
}

/// Puts it with the others, in the place of an older one. Its program must
/// not be running.
pub fn install(new: &Unpacked, plugins: &Path) -> Result<(), String> {
    let place = plugins.join(format!("{}.sdPlugin", new.plugin.id));
    let old = new.folder.join(".old");
    if place.exists() {
        std::fs::rename(&place, &old).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&new.plugin.folder, &place).map_err(|e| {
        let _ = std::fs::rename(&old, &place);
        e.to_string()
    })
}

fn too_large() -> String {
    tr("Il plugin è troppo grande.", "The plugin is too large.").to_owned()
}

fn copy(from: &Path, to: &Path, left: &mut u64, depth: usize) -> Result<(), String> {
    let wrong = |e: std::io::Error| e.to_string();
    if depth > 40 {
        return Err(too_large());
    }
    std::fs::create_dir_all(to).map_err(wrong)?;
    for entry in std::fs::read_dir(from).map_err(wrong)? {
        let entry = entry.map_err(wrong)?;
        let kind = entry.file_type().map_err(wrong)?;
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if kind.is_dir() {
            copy(&from, &to, left, depth + 1)?;
        } else if kind.is_file() {
            let size = std::fs::copy(&from, &to).map_err(wrong)?;
            *left = left.checked_sub(size).ok_or_else(too_large)?;
        }
    }
    Ok(())
}

fn number(bytes: &[u8], at: usize, len: usize) -> Option<usize> {
    let part = bytes.get(at..at.checked_add(len)?)?;
    Some(part.iter().rev().fold(0, |n, b| n << 8 | usize::from(*b)))
}

struct Packed<'a> {
    name: String,
    method: usize,
    size: usize,
    bytes: &'a [u8],
}

/// What stands for a number too large for its place in a zip file, which is
/// then elsewhere (ZIP64). Elgato's tool always writes them so.
const ELSEWHERE: usize = 0xFFFF_FFFF;

/// The numbers kept elsewhere: in the part marked 1 of `extra`.
fn large_ones(extra: &[u8]) -> Option<&[u8]> {
    let mut at = 0;
    loop {
        let (kind, length) = (number(extra, at, 2)?, number(extra, at + 2, 2)?);
        let part = extra.get(at + 4..at + 4 + length)?;
        if kind == 1 {
            return Some(part);
        }
        at += 4 + length;
    }
}

/// What a zip file lists at its end.
fn list(bytes: &[u8]) -> Option<Vec<Packed<'_>>> {
    let from = bytes.len().checked_sub(22)?;
    let end = (from.saturating_sub(0xFFFF)..=from)
        .rev()
        .find(|at| bytes[*at..].starts_with(b"PK\x05\x06"))?;
    let mut count = number(bytes, end + 10, 2)?;
    let mut at = number(bytes, end + 16, 4)?;
    if count == 0xFFFF || at == ELSEWHERE {
        let pointer = end.checked_sub(20)?;
        let large = number(bytes, pointer + 8, 8)?;
        if !bytes[pointer..].starts_with(b"PK\x06\x07")
            || !bytes.get(large..)?.starts_with(b"PK\x06\x06")
        {
            return None;
        }
        count = number(bytes, large.checked_add(32)?, 8)?;
        at = number(bytes, large.checked_add(48)?, 8)?;
        if count > MOST_FILES {
            return None;
        }
    }
    let mut out = Vec::new();
    for _ in 0..count {
        // So that no sum below is too large.
        if at > bytes.len() || number(bytes, at, 4)? != 0x0201_4B50 {
            return None;
        }
        let [name, extra, comment] = [28, 30, 32].map(|o| number(bytes, at + o, 2));
        let (name, method) = (name?, number(bytes, at + 10, 2)?);
        let extra = extra?;
        let names = at + 46 + name;
        let mut large = large_ones(bytes.get(names..names + extra)?).unwrap_or_default();
        // In this order, only those that are missing.
        let [size, packed, head] = [24, 20, 42].map(|o| {
            let here = number(bytes, at + o, 4)?;
            if here != ELSEWHERE {
                return Some(here);
            }
            let there = number(large, 0, 8)?;
            large = &large[8..];
            Some(there)
        });
        let (size, packed, head) = (size?, packed?, head?);
        if head > bytes.len() {
            return None;
        }
        // Encrypted ones have the first of these set.
        if number(bytes, at + 8, 2)? & 1 != 0 || number(bytes, head, 4)? != 0x0403_4B50 {
            return None;
        }
        let start = head + 30 + number(bytes, head + 26, 2)? + number(bytes, head + 28, 2)?;
        out.push(Packed {
            name: String::from_utf8_lossy(bytes.get(at + 46..at + 46 + name)?).into_owned(),
            method,
            size,
            bytes: bytes.get(start..start.checked_add(packed)?)?,
        });
        at = names + extra + comment?;
    }
    Some(out)
}

fn unzip(bytes: &[u8], to: &Path) -> Result<(), String> {
    let wrong = || {
        tr(
            "Non è un plugin leggibile: il file è rovinato, oppure protetto da Elgato.",
            "Not a readable plugin: the file is damaged, or protected by Elgato.",
        )
        .to_owned()
    };
    let files = list(bytes).ok_or_else(wrong)?;
    let whole: u64 = files.iter().map(|f| f.size as u64).sum();
    if whole > LARGEST || files.len() > MOST_FILES {
        return Err(too_large());
    }
    for file in files {
        // Nothing may be written outside the folder.
        let path = inside(to, &file.name).ok_or_else(wrong)?;
        if file.name.ends_with(['/', '\\']) {
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        let plain;
        let bytes = match file.method {
            0 => file.bytes,
            8 => {
                plain = miniz_oxide::inflate::decompress_to_vec_with_limit(file.bytes, file.size)
                    .map_err(|_| wrong())?;
                &plain
            }
            _ => return Err(wrong()),
        };
        if bytes.len() != file.size {
            return Err(wrong());
        }
        std::fs::write(path, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// A folder of its own, gone at the end.
    pub struct Here(pub PathBuf);

    impl Here {
        pub fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("hub-{name}-{}", new_id()));
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Here {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub fn manifest() -> Value {
        json!({
            "Name": "Lamp", "Author": "Me", "Version": "1.2", "CodePath": "bin/run.js",
            "Nodejs": {"Version": "20"}, "Icon": "img/i",
            "PropertyInspectorPath": "ui/a.html",
            "OS": [{"Platform": "mac"}, {"Platform": "windows"}],
            "Actions": [
                {"UUID": "org.lamp.on", "Name": "On", "Icon": "img/i",
                 "States": [{"Image": "img/i", "Title": "off"}, {"Image": "img/i"}]},
                {"UUID": "org.lamp.dial", "Name": "Dial", "Controllers": ["Encoder"]},
                {"UUID": "org.lamp.old", "Name": "Old", "VisibleInActionsList": false,
                 "DisableAutomaticStates": true, "States": [{}]},
            ],
        })
    }

    pub fn plugin(folder: &Path, about: &Value) {
        for part in ["bin", "img", "ui"] {
            std::fs::create_dir_all(folder.join(part)).unwrap();
        }
        std::fs::write(folder.join("manifest.json"), about.to_string()).unwrap();
        std::fs::write(folder.join("bin/run.js"), "// nothing").unwrap();
        std::fs::write(folder.join("ui/a.html"), "<p>hi</p>").unwrap();
        std::fs::write(folder.join("img/i.svg"), "<svg/>").unwrap();
    }

    /// `method` 0: stored; 8: packed.
    fn zip(files: &[(&str, &[u8])], method: u16) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (name, bytes) in files {
            let packed = if method == 8 {
                miniz_oxide::deflate::compress_to_vec(bytes, 6)
            } else {
                bytes.to_vec()
            };
            let head = out.len() as u32;
            let mut about = Vec::new();
            about.extend([20, 0, 0, 0]);
            about.extend(method.to_le_bytes());
            about.extend([0; 8]);
            about.extend((packed.len() as u32).to_le_bytes());
            about.extend((bytes.len() as u32).to_le_bytes());
            about.extend((name.len() as u16).to_le_bytes());
            about.extend([0, 0]);
            out.extend(b"PK\x03\x04");
            out.extend(&about);
            out.extend(name.as_bytes());
            out.extend(packed);
            list.extend(b"PK\x01\x02\x14\x00");
            list.extend(&about);
            list.extend([0; 10]);
            list.extend(head.to_le_bytes());
            list.extend(name.as_bytes());
        }
        let (at, n) = (out.len() as u32, files.len() as u16);
        out.extend(&list);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend((list.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn a_plugin_tells_of_itself() {
        let here = Here::new("plugin");
        let folder = here.0.join("org.lamp.sdPlugin");
        plugin(&folder, &manifest());
        let lamp = Plugin::read(&folder).unwrap();
        // Its folder names it when the manifest does not.
        assert_eq!(
            (lamp.id.as_str(), lamp.category.as_str()),
            ("org.lamp", "Lamp")
        );
        assert_eq!(lamp.code, Code::Node(folder.join("bin/run.js"), 20));
        assert_eq!(lamp.icon, Some(folder.join("img/i.svg")));
        let listed: Vec<_> = lamp.listed().map(|a| a.name.as_str()).collect();
        assert_eq!(listed, ["On"]);
        let on = lamp.action("ORG.lamp.on").unwrap();
        assert_eq!(on.property_inspector_path, "ui/a.html");
        let Action::Plugin(made) = lamp.make(on) else {
            panic!("an action of a plugin");
        };
        assert_eq!(
            (made.states, made.automatic, made.in_multi),
            (2, true, true)
        );

        let mut mac = manifest();
        mac["OS"] = json!([{"Platform": "mac"}]);
        plugin(&folder, &mac);
        assert!(Plugin::read(&folder).is_err());
        std::fs::write(folder.join("manifest.json"), [0xFF, 0x00, 0x12]).unwrap();
        assert!(Plugin::read(&folder).is_err());
        let (good, bad) = read_all(&here.0);
        assert_eq!((good.len(), bad.len()), (0, 1));
    }

    #[test]
    fn a_file_is_unpacked_and_installed() {
        let here = Here::new("zip");
        let about = manifest().to_string();
        let files: [(&str, &[u8]); 3] = [
            ("org.lamp.sdPlugin/", b""),
            ("org.lamp.sdPlugin/manifest.json", about.as_bytes()),
            ("org.lamp.sdPlugin/bin/run.js", b"// nothing"),
        ];
        for method in [0, 8] {
            let file = here.0.join("a.streamDeckPlugin");
            std::fs::write(&file, zip(&files, method)).unwrap();
            let new = unpack(&file, &here.0).unwrap();
            // The second time over the first.
            install(&new, &here.0).unwrap();
            drop(new);
            let (good, bad) = read_all(&here.0);
            assert_eq!((good.len(), bad.len()), (1, 0));
            assert_eq!(std::fs::read_dir(&here.0).unwrap().count(), 2);
        }
        // From a folder, too.
        let from = here.0.join("org.lamp.sdPlugin");
        let other = here.0.join("other");
        let new = unpack(&from, &other).unwrap();
        assert_eq!(new.plugin.id, "org.lamp");
        drop(new);
        assert_eq!(std::fs::read_dir(&other).unwrap().count(), 0);
    }

    #[test]
    fn nothing_is_written_outside() {
        let here = Here::new("slip");
        let place = here.0.join("in");
        for name in ["../a.txt", "x/../../a.txt", "/a.txt", "C:/a.txt", "a.txt:b"] {
            assert!(unzip(&zip(&[(name, b"x")], 0), &place).is_err(), "{name}");
        }
        assert!(!here.0.join("a.txt").exists());
        assert!(unzip(b"PK nothing like it, but long enough", &place).is_err());
        let mut cut = zip(&[("a.txt", b"some words")], 8);
        cut.truncate(cut.len() - 30);
        assert!(unzip(&cut, &place).is_err());
    }

    /// OpenAction names the program of each kind of computer.
    #[test]
    fn the_program_for_windows_is_chosen() {
        let here = Here::new("paths");
        let folder = here.0.join("org.lamp.sdPlugin");
        let mut about = manifest();
        about["CodePath"] = json!("lamp-linux");
        about["CodePaths"] = json!({"x86_64-pc-windows-msvc": "ui/a.html", "mac": null});
        plugin(&folder, &about);
        let read = Plugin::read(&folder).unwrap();
        assert_eq!(read.code, Code::Page("ui/a.html".into()));
    }

    /// As Elgato's tool writes them, with every size kept elsewhere.
    #[test]
    fn large_numbers_are_read_too() {
        let (name, text) = ("org.lamp.sdPlugin/manifest.json", manifest().to_string());
        let packed = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6);
        let none = [0xFF; 4];
        let long = |n: usize| (n as u64).to_le_bytes();
        let mut extra = vec![9, 0, 1, 0, 7, 1, 0, 24, 0];
        extra.extend([long(text.len()), long(packed.len()), long(0)].concat());
        let lengths = [
            (name.len() as u16).to_le_bytes(),
            (extra.len() as u16).to_le_bytes(),
        ];
        let lengths = lengths.concat();
        let about = [&[45, 0, 0, 0, 8, 0][..], &[0; 8], &none, &none, &lengths].concat();
        let head = [b"PK\x03\x04", &about[..], name.as_bytes(), &extra, &packed].concat();
        let entry = [
            &b"PK\x01\x02\x2D\x00"[..],
            &about,
            &[0; 10],
            &none,
            name.as_bytes(),
            &extra,
        ]
        .concat();
        let size = long(entry.len());
        let (at, end) = (long(head.len()), long(head.len() + entry.len()));
        let one = long(1);
        let large = [
            &b"PK\x06\x06"[..],
            &long(44),
            &[0; 12],
            &one,
            &one,
            &size,
            &at,
        ]
        .concat();
        let pointer = [&b"PK\x06\x07"[..], &[0; 4], &end, &[1, 0, 0, 0]].concat();
        let last = [&b"PK\x05\x06\0\0\0\0"[..], &[0xFF; 12], &[0, 0]].concat();
        let file = [head, entry, large, pointer, last].concat();

        let here = Here::new("large");
        unzip(&file, &here.0).unwrap();
        assert_eq!(std::fs::read_to_string(here.0.join(name)).unwrap(), text);
        // Cut or spoilt anywhere: refused or read, never worse.
        for at in 0..file.len() {
            let _ = list(&file[..at]);
            let mut spoilt = file.clone();
            spoilt[at] = 0xFF;
            let _ = list(&spoilt);
        }
    }
}
