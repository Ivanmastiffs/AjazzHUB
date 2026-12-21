//! Profiles: a complete keyboard setup (lighting, keymaps, macros, display
//! picture) per JSON file in a folder.
//!
//! A profile is host-side state: the keyboard cannot report its colours or
//! keymaps back (see `catalog::RGB_READ`), so the file is the reference copy.
//! Version 1 files (lighting only, phase 7) still load: their `keys` and
//! `display` are absent, and applying them leaves keys and display unchanged.

use crate::keys::AppliedKeys;
use hub_protocol::ops::{LightingEffect, PerKeyColors};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Schema version written by this build.
pub const PROFILE_VERSION: u32 = 2;

/// Largest display picture embedded in an exported profile.
pub const MAX_EMBEDDED_PICTURE: usize = 8 * 1024 * 1024;

/// What a profile sets on the keyboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Lighting {
    /// One of the firmware effects (04 13).
    OnBoard { effect: LightingEffect },
    /// Static colour per key (mode 0x80 + 04 23); missing keys are off.
    PerKey {
        colors: PerKeyColors,
        brightness: u8,
    },
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting::OnBoard {
            effect: LightingEffect::default(),
        }
    }
}

/// How a picture that is not square fills the display (mirrors `hub_imaging::Fit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayFit {
    #[default]
    Cover,
    Contain,
}

/// The picture of the TFT display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayPicture {
    /// File name in the app's display media folder.
    pub file: String,
    pub fit: DisplayFit,
    /// The picture itself, base64, only in exported files so they travel
    /// with their picture. Stored profiles point at the media folder instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedded: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub version: u32,
    pub name: String,
    pub lighting: Lighting,
    /// Base layer, Fn layer and macros. `None` in version 1 files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<AppliedKeys>,
    /// `None`: the profile does not change the display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<DisplayPicture>,
}

impl Profile {
    pub fn new(
        name: &str,
        lighting: Lighting,
        keys: Option<AppliedKeys>,
        display: Option<DisplayPicture>,
    ) -> Self {
        Self {
            version: PROFILE_VERSION,
            name: name.trim().to_owned(),
            lighting,
            keys,
            display,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid profile {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("profile {path} has schema version {found}, newer than {PROFILE_VERSION}")]
    UnsupportedVersion { path: PathBuf, found: u32 },
    #[error("invalid profile name")]
    InvalidName,
    #[error("a profile named Â«{0}Â» already exists")]
    Exists(String),
    #[error("the display picture of the profile is not valid")]
    InvalidPicture,
}

/// Profiles stored as `<name>.json` in one folder.
#[derive(Debug, Clone)]
pub struct ProfileStore {
    dir: PathBuf,
}

impl ProfileStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// File for a profile name, or `None` if the name cannot be a file name.
    pub fn path_for(&self, name: &str) -> Option<PathBuf> {
        let name = name.trim();
        let bad = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
        let reserved = name.starts_with('.') || name.ends_with('.');
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(bad) || reserved {
            return None;
        }
        Some(self.dir.join(format!("{name}.json")))
    }

    /// Names of the saved profiles, sorted case-insensitively. A missing folder is empty.
    pub fn list(&self) -> Result<Vec<String>, ProfileError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(ProfileError::Io {
                    path: self.dir.clone(),
                    source,
                });
            }
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        Ok(names)
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path_for(name).is_some_and(|p| p.exists())
    }

    pub fn load(&self, name: &str) -> Result<Profile, ProfileError> {
        let path = self.path_for(name).ok_or(ProfileError::InvalidName)?;
        let mut profile = read_profile(&path)?;
        // The file name is the profile's identity.
        profile.name = name.trim().to_owned();
        Ok(profile)
    }

    /// Writes `<name>.json` atomically, replacing a profile with the same name.
    pub fn save(&self, profile: &Profile) -> Result<PathBuf, ProfileError> {
        let path = self
            .path_for(&profile.name)
            .ok_or(ProfileError::InvalidName)?;
        fs::create_dir_all(&self.dir).map_err(|source| ProfileError::Io {
            path: self.dir.clone(),
            source,
        })?;
        let mut stored = profile.clone();
        stored.version = PROFILE_VERSION;
        stored.name = profile.name.trim().to_owned();
        if let Some(d) = &mut stored.display {
            d.embedded = None;
        }
        write_json(&path, &stored)?;
        Ok(path)
    }

    /// Renames a profile; refuses to replace another one.
    pub fn rename(&self, old: &str, new: &str) -> Result<(), ProfileError> {
        let from = self.path_for(old).ok_or(ProfileError::InvalidName)?;
        let to = self.path_for(new).ok_or(ProfileError::InvalidName)?;
        // Same file with a different case (Windows): just rewrite the name.
        let same_file = old.trim().eq_ignore_ascii_case(new.trim());
        if !same_file && to.exists() {
            return Err(ProfileError::Exists(new.trim().to_owned()));
        }
        let mut profile = self.load(old)?;
        profile.name = new.trim().to_owned();
        if same_file {
            fs::remove_file(&from).map_err(|source| ProfileError::Io {
                path: from.clone(),
                source,
            })?;
            self.save(&profile)?;
        } else {
            self.save(&profile)?;
            fs::remove_file(&from).map_err(|source| ProfileError::Io { path: from, source })?;
        }
        Ok(())
    }

    pub fn delete(&self, name: &str) -> Result<(), ProfileError> {
        let path = self.path_for(name).ok_or(ProfileError::InvalidName)?;
        fs::remove_file(&path).map_err(|source| ProfileError::Io { path, source })
    }

    /// A name based on `base` that no saved profile uses: `base`, `base (2)`, â€¦
    pub fn unique_name(&self, base: &str) -> String {
        let base = base.trim();
        let base = if self.path_for(base).is_some() {
            base.to_owned()
        } else {
            "Profilo".to_owned()
        };
        if !self.exists(&base) {
            return base;
        }
        (2..)
            .map(|n| format!("{base} ({n})"))
            .find(|n| !self.exists(n))
            .unwrap_or(base)
    }

    /// Writes a self-contained copy of profile `name` to `dest`, with its
    /// display picture (read from `media_dir`) embedded.
    pub fn export(&self, name: &str, media_dir: &Path, dest: &Path) -> Result<(), ProfileError> {
        let mut profile = self.load(name)?;
        if let Some(d) = &mut profile.display {
            let path = media_dir.join(&d.file);
            match fs::read(&path) {
                Ok(bytes) if bytes.len() <= MAX_EMBEDDED_PICTURE => {
                    d.embedded = Some(base64::encode(&bytes));
                }
                // A picture that is gone or too big is left out: the profile
                // still carries lighting and keys.
                _ => profile.display = None,
            }
        }
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(|source| ProfileError::Io {
                path: dir.to_owned(),
                source,
            })?;
        }
        write_json(dest, &profile)
    }

    /// Adds the profile in file `src` under a free name (its own name, else
    /// the file name). An embedded display picture is written to `media_dir`.
    /// Returns the name it was saved as.
    pub fn import(&self, src: &Path, media_dir: &Path) -> Result<String, ProfileError> {
        let mut profile = read_profile(src)?;
        let wanted = if self.path_for(&profile.name).is_some() {
            profile.name.clone()
        } else {
            src.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        profile.name = self.unique_name(&wanted);
        if let Some(d) = &mut profile.display {
            let file = safe_file_name(&d.file).ok_or(ProfileError::InvalidPicture)?;
            match d.embedded.take() {
                Some(data) => {
                    let bytes = base64::decode(&data).ok_or(ProfileError::InvalidPicture)?;
                    let target = free_path(media_dir, &file);
                    fs::create_dir_all(media_dir).map_err(|source| ProfileError::Io {
                        path: media_dir.to_owned(),
                        source,
                    })?;
                    fs::write(&target, bytes).map_err(|source| ProfileError::Io {
                        path: target.clone(),
                        source,
                    })?;
                    d.file = target
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or(file);
                }
                None => d.file = file,
            }
        }
        self.save(&profile)?;
        Ok(profile.name)
    }
}

fn read_profile(path: &Path) -> Result<Profile, ProfileError> {
    let text = fs::read_to_string(path).map_err(|source| ProfileError::Io {
        path: path.to_owned(),
        source,
    })?;
    let profile: Profile = serde_json::from_str(&text).map_err(|source| ProfileError::Parse {
        path: path.to_owned(),
        source,
    })?;
    if profile.version > PROFILE_VERSION {
        return Err(ProfileError::UnsupportedVersion {
            path: path.to_owned(),
            found: profile.version,
        });
    }
    Ok(profile)
}

fn write_json(path: &Path, profile: &Profile) -> Result<(), ProfileError> {
    let json = serde_json::to_string_pretty(profile).map_err(|source| ProfileError::Parse {
        path: path.to_owned(),
        source,
    })?;
    let tmp = path.with_extension("json.tmp");
    let io_err = |source| ProfileError::Io {
        path: path.to_owned(),
        source,
    };
    fs::write(&tmp, json).map_err(io_err)?;
    fs::rename(&tmp, path).map_err(io_err)
}

/// A bare picture file name from an imported profile (no folders, no tricks).
fn safe_file_name(name: &str) -> Option<String> {
    let name = Path::new(name).file_name()?.to_str()?.trim().to_owned();
    let bad = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    let ext_ok = Path::new(&name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "bmp" | "gif"
            )
        });
    (!name.starts_with('.') && !name.chars().any(bad) && ext_ok).then_some(name)
}

/// `dir/file`, or `dir/stem-2.ext`, â€¦ if it is taken.
fn free_path(dir: &Path, file: &str) -> PathBuf {
    let p = Path::new(file);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("immagine");
    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("png");
    let mut target = dir.join(file);
    let mut n = 2;
    while target.exists() {
        target = dir.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    target
}

/// Standard base64 (RFC 4648, with padding), enough for embedding a picture.
mod base64 {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(data: &[u8]) -> String {
        let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
        for chunk in data.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    pub fn decode(text: &str) -> Option<Vec<u8>> {
        let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        if !clean.len().is_multiple_of(4) {
            return None;
        }
        let mut out = Vec::with_capacity(clean.len() / 4 * 3);
        for chunk in clean.chunks(4) {
            let pad = chunk.iter().rev().take_while(|&&b| b == b'=').count();
            if pad > 2 {
                return None;
            }
            let mut n = 0u32;
            for (i, &c) in chunk.iter().enumerate() {
                let v = if i >= 4 - pad {
                    0
                } else {
                    ALPHABET.iter().position(|&a| a == c)? as u32
                };
                n = (n << 6) | v;
            }
            let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
            out.extend_from_slice(&bytes[..3 - pad]);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_protocol::ops::{KeyAction, Rgb};

    fn per_key() -> Lighting {
        let mut colors = PerKeyColors::default();
        colors.keys.insert("W".into(), Rgb(255, 0, 0));
        Lighting::PerKey {
            colors,
            brightness: 3,
        }
    }

    fn keys() -> AppliedKeys {
        let mut keys = AppliedKeys::default();
        keys.base.keys.insert(
            "Home".into(),
            KeyAction::Key {
                modifiers: 0,
                usage: 0x46,
            },
        );
        keys
    }

    /// "Inverso" is gone: a saved reversed rainbow reads as the rainbow,
    /// which is what the keyboard showed for it.
    #[test]
    fn saved_reversed_rainbow_reads_as_rainbow() {
        let json = serde_json::to_string(&LightingEffect::default())
            .unwrap()
            .replace("\"Fixed\"", "\"ReversedRainbow\"");
        let e: LightingEffect = serde_json::from_str(&json).unwrap();
        assert_eq!(
            e.colour_mode,
            hub_protocol::ops::lighting::ColourMode::Rainbow
        );
    }

    #[test]
    fn save_list_load_delete() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(dir.path().join("profiles"));
        assert!(store.list().unwrap().is_empty());

        let full = Profile::new("Gioco", per_key(), Some(keys()), None);
        store.save(&full).unwrap();
        store
            .save(&Profile::new("asse", Lighting::default(), None, None))
            .unwrap();
        assert_eq!(store.list().unwrap(), ["asse", "Gioco"]);

        let p = store.load("Gioco").unwrap();
        assert_eq!(p, full);
        assert_eq!(p.version, PROFILE_VERSION);

        store.delete("Gioco").unwrap();
        assert_eq!(store.list().unwrap(), ["asse"]);
    }

    #[test]
    fn version_1_light_profiles_still_load() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(dir.path());
        let v1 = r#"{ "version": 1, "name": "Verde",
            "lighting": { "kind": "per_key", "colors": { "keys": {} }, "brightness": 4 } }"#;
        fs::write(dir.path().join("Verde.json"), v1).unwrap();
        let p = store.load("Verde").unwrap();
        assert_eq!(p.keys, None);
        assert_eq!(p.display, None);
        assert!(matches!(p.lighting, Lighting::PerKey { brightness: 4, .. }));
    }

    #[test]
    fn rejects_unsafe_names() {
        let store = ProfileStore::new("p");
        for bad in ["", "  ", "a/b", r"a\b", "..", ".x", "x.", "a:b", "con?"] {
            assert!(store.path_for(bad).is_none(), "{bad:?}");
        }
        assert!(store.path_for("Profilo 1").is_some());
    }

    #[test]
    fn json_is_readable() {
        let json = serde_json::to_string(&Lighting::default()).unwrap();
        assert!(json.contains(r#""kind":"on_board""#), "{json}");
    }

    #[test]
    fn newer_version_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(dir.path());
        let path = store
            .save(&Profile::new("x", Lighting::default(), None, None))
            .unwrap();
        let text = fs::read_to_string(&path)
            .unwrap()
            .replace("\"version\": 2", "\"version\": 99");
        fs::write(&path, text).unwrap();
        assert!(matches!(
            store.load("x"),
            Err(ProfileError::UnsupportedVersion { found: 99, .. })
        ));
    }

    #[test]
    fn rename_refuses_to_replace_and_follows_case() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(dir.path());
        store
            .save(&Profile::new("a", Lighting::default(), None, None))
            .unwrap();
        store
            .save(&Profile::new("b", per_key(), None, None))
            .unwrap();
        assert!(matches!(
            store.rename("a", "b"),
            Err(ProfileError::Exists(_))
        ));
        store.rename("a", "Lavoro").unwrap();
        assert_eq!(store.list().unwrap(), ["b", "Lavoro"]);
        store.rename("Lavoro", "LAVORO").unwrap();
        assert_eq!(store.list().unwrap(), ["b", "LAVORO"]);
        assert_eq!(store.load("LAVORO").unwrap().name, "LAVORO");
    }

    #[test]
    fn unique_names() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(dir.path());
        assert_eq!(store.unique_name("Gioco"), "Gioco");
        store
            .save(&Profile::new("Gioco", Lighting::default(), None, None))
            .unwrap();
        assert_eq!(store.unique_name("Gioco"), "Gioco (2)");
        assert_eq!(store.unique_name("a/b"), "Profilo");
    }

    #[test]
    fn export_then_import_carries_keys_and_picture() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(dir.path().join("profiles"));
        let media = dir.path().join("media");
        fs::create_dir_all(&media).unwrap();
        let picture: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        fs::write(media.join("logo.png"), &picture).unwrap();
        let display = DisplayPicture {
            file: "logo.png".into(),
            fit: DisplayFit::Contain,
            embedded: None,
        };
        let full = Profile::new("Gioco", per_key(), Some(keys()), Some(display.clone()));
        store.save(&full).unwrap();

        let out = dir.path().join("export").join("Gioco.json");
        store.export("Gioco", &media, &out).unwrap();
        let text = fs::read_to_string(&out).unwrap();
        assert!(text.contains("\"embedded\""));
        // The stored profile does not carry the picture.
        let stored = fs::read_to_string(store.path_for("Gioco").unwrap()).unwrap();
        assert!(!stored.contains("\"embedded\""));

        // Imported on top of the same profile: new name, picture written next to the old one.
        let name = store.import(&out, &media).unwrap();
        assert_eq!(name, "Gioco (2)");
        let imported = store.load(&name).unwrap();
        assert_eq!(imported.keys, full.keys);
        assert_eq!(imported.lighting, full.lighting);
        let d = imported.display.unwrap();
        assert_eq!(d.file, "logo-2.png");
        assert_eq!(d.fit, DisplayFit::Contain);
        assert_eq!(d.embedded, None);
        assert_eq!(fs::read(media.join("logo-2.png")).unwrap(), picture);
    }

    #[test]
    fn import_refuses_unsafe_picture_names() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(dir.path().join("profiles"));
        let src = dir.path().join("evil.json");
        let mut p = Profile::new("x", Lighting::default(), None, None);
        p.display = Some(DisplayPicture {
            file: "..\\..\\evil.exe".into(),
            fit: DisplayFit::Cover,
            embedded: Some(base64::encode(b"MZ")),
        });
        fs::write(&src, serde_json::to_string(&p).unwrap()).unwrap();
        assert!(matches!(
            store.import(&src, &dir.path().join("media")),
            Err(ProfileError::InvalidPicture)
        ));
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn base64_round_trips() {
        for len in 0..10 {
            let data: Vec<u8> = (0..len).map(|i| (i * 37 + 5) as u8).collect();
            assert_eq!(base64::decode(&base64::encode(&data)).unwrap(), data);
        }
        assert_eq!(base64::encode(b"Man"), "TWFu");
        assert_eq!(base64::encode(b"Ma"), "TWE=");
        assert_eq!(base64::decode("TQ==").unwrap(), b"M");
        assert!(base64::decode("T!==").is_none());
    }
}
