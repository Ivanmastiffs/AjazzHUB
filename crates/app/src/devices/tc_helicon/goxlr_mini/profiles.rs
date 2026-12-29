//! The profiles: named copies of a part of the settings, all in one file
//! of ours. The first time they are those of the original app and those of
//! GoXLR Utility, whose own files are only read. The active one follows the settings: it is written down
//! again when another takes its place.

use super::import::{self, Found};
use super::{factory, settings};
use crate::share;
use i18n::tr;
use serde_json::{Map, Value, json};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// What the exported files are for.
pub const DEVICE: &str = "GoXLR Mini";
const LONGEST_NAME: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Volumes, faders, routing, lights.
    Mixer,
    /// The microphone and how it sounds.
    Mic,
}

impl Kind {
    /// The places in the settings that belong to a profile of this kind.
    /// Whatever is in neither belongs to the board.
    fn places(self) -> &'static [&'static str] {
        match self {
            Kind::Mixer => &[
                "/fader_status",
                "/levels/volumes",
                "/levels/output_monitor",
                "/router",
                "/cough_button",
                "/lighting",
            ],
            Kind::Mic => &["/mic_status", "/levels/bleep", "/levels/deess"],
        }
    }

    /// Its name in the files.
    fn key(self) -> &'static str {
        match self {
            Kind::Mixer => "mixer",
            Kind::Mic => "mic",
        }
    }

    /// Where the settings say which one is active.
    fn active_at(self) -> &'static str {
        match self {
            Kind::Mixer => "/active_profiles/mixer",
            Kind::Mic => "/active_profiles/mic",
        }
    }

    /// This part of `new` over that of `settings`.
    fn put(self, new: &Value, settings: &mut Value) {
        for at in self.places() {
            if let (Some(old), Some(new)) = (settings.pointer_mut(at), new.pointer(at)) {
                *old = new.clone();
            }
        }
    }

    fn part(self, settings: &Value) -> Value {
        let mut part = json!({});
        for at in self.places() {
            let Some(value) = settings.pointer(at) else {
                continue;
            };
            match at.rsplit_once('/') {
                Some(("/levels", key)) => part["levels"][key] = value.clone(),
                _ => part[&at[1..]] = value.clone(),
            }
        }
        part
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Names {
    pub mixer: Vec<String>,
    pub mic: Vec<String>,
    pub active_mixer: Option<String>,
    pub active_mic: Option<String>,
}

impl Names {
    pub fn of(&self, kind: Kind) -> (&[String], Option<&str>) {
        match kind {
            Kind::Mixer => (&self.mixer, self.active_mixer.as_deref()),
            Kind::Mic => (&self.mic, self.active_mic.as_deref()),
        }
    }
}

/// The profiles of one kind.
#[derive(Debug, Default, PartialEq)]
struct Set {
    profiles: Vec<(String, Value)>,
    /// Always one of `profiles`.
    active: Option<usize>,
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Set {
    fn new(profiles: Vec<(String, Value)>, active: Option<&str>) -> Self {
        let mut set = Self {
            profiles,
            active: None,
        };
        set.active = active.and_then(|name| set.place(name));
        set
    }

    fn place(&self, name: &str) -> Option<usize> {
        self.profiles.iter().position(|(n, _)| same(n, name))
    }

    fn find(&self, name: &str) -> Result<usize, String> {
        self.place(name).ok_or_else(|| {
            tr!(
                "Il profilo «{name}» non c'è più",
                "The profile “{name}” is no longer there"
            )
        })
    }

    /// The name as it will be written. `but` is the profile that already
    /// has it and may keep it.
    fn new_name(&self, name: &str, but: Option<usize>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(tr(
                "Scrivi un nome per il profilo",
                "Write a name for the profile",
            )
            .into());
        }
        if name.chars().count() > LONGEST_NAME {
            return Err(tr!(
                "Il nome può avere al massimo {LONGEST_NAME} caratteri",
                "The name can have at most {LONGEST_NAME} characters"
            ));
        }
        match self.place(name) {
            Some(place) if Some(place) != but => Err(tr!(
                "C'è già un profilo «{name}»",
                "There is already a profile “{name}”"
            )),
            _ => Ok(name.to_owned()),
        }
    }

    /// `name`, or the same with the first free number.
    fn free_name(&self, name: &str) -> String {
        (1..)
            .map(|n| match n {
                1 => name.to_owned(),
                n => format!("{name} {n}"),
            })
            .find(|name| self.place(name).is_none())
            .unwrap_or_default()
    }

    fn keep(&mut self, part: Value) {
        if let Some(active) = self.active {
            self.profiles[active].1 = part;
        }
    }

    fn names(&self) -> (Vec<String>, Option<String>) {
        let mut names: Vec<String> = self.profiles.iter().map(|(n, _)| n.clone()).collect();
        names.sort_by_key(|n| n.to_lowercase());
        let active = self.active.map(|a| self.profiles[a].0.clone());
        (names, active)
    }

    fn to_json(&self) -> Value {
        let profiles: Map<String, Value> = self.profiles.iter().cloned().collect();
        json!({"active": self.names().1, "profiles": profiles})
    }

    fn from_json(value: &Value) -> Option<Self> {
        let profiles = value.get("profiles")?.as_object()?;
        if !profiles.values().all(Value::is_object) {
            return None;
        }
        let profiles = profiles
            .iter()
            .map(|(n, p)| (n.clone(), p.clone()))
            .collect();
        Some(Self::new(profiles, value["active"].as_str()))
    }
}

pub struct Profiles {
    file: PathBuf,
    mixer: Set,
    mic: Set,
    /// The file is there but could be neither read nor moved: not to be
    /// written over.
    locked: bool,
    /// Those of the original app were added once: one that is missing was
    /// deleted by the user.
    factory: bool,
}

impl Profiles {
    pub fn load(file: PathBuf) -> Self {
        let mut all = Self::load_or(file, import::find);
        all.add_factory();
        all
    }

    /// Those of the original app, once. A name already there is not touched:
    /// it may be the user's own version.
    fn add_factory(&mut self) {
        if std::mem::replace(&mut self.factory, true) {
            return;
        }
        let found = factory::all();
        for (set, new) in [(&mut self.mixer, found.mixer), (&mut self.mic, found.mic)] {
            for (name, profile) in new {
                if set.place(&name).is_none() {
                    set.profiles.push((name, profile));
                }
            }
        }
    }

    /// `first` gives the profiles to start from when there is no file.
    fn load_or(file: PathBuf, first: impl FnOnce() -> Found) -> Self {
        let problem = match std::fs::read(&file) {
            Ok(raw) => match Self::understand(&raw) {
                Some((mixer, mic, factory)) => {
                    return Self {
                        file,
                        mixer,
                        mic,
                        locked: false,
                        factory,
                    };
                }
                None => "not understood".to_owned(),
            },
            Err(e) if e.kind() == ErrorKind::NotFound => return Self::new(file, first()),
            Err(e) => e.to_string(),
        };
        tracing::warn!(error = %problem, "GoXLR profiles unusable, starting again");
        let locked = put_aside(&file)
            .inspect_err(|e| tracing::warn!(error = %e, "cannot put the GoXLR profiles aside"))
            .is_err();
        Self {
            locked,
            ..Self::new(file, first())
        }
    }

    fn new(file: PathBuf, found: Found) -> Self {
        Self {
            file,
            mixer: Set::new(found.mixer, found.active_mixer.as_deref()),
            mic: Set::new(found.mic, found.active_mic.as_deref()),
            locked: false,
            factory: false,
        }
    }

    fn understand(raw: &[u8]) -> Option<(Set, Set, bool)> {
        let value: Value = serde_json::from_slice(raw).ok()?;
        let mixer = Set::from_json(value.get("mixer")?)?;
        let mic = Set::from_json(value.get("mic")?)?;
        Some((mixer, mic, value["factory"] == json!(true)))
    }

    fn set(&mut self, kind: Kind) -> &mut Set {
        match kind {
            Kind::Mixer => &mut self.mixer,
            Kind::Mic => &mut self.mic,
        }
    }

    pub fn names(&self) -> Names {
        let (mixer, active_mixer) = self.mixer.names();
        let (mic, active_mic) = self.mic.names();
        Names {
            mixer,
            mic,
            active_mixer,
            active_mic,
        }
    }

    /// Agrees with the settings about the active profiles, which must always
    /// be there. The names written with the settings win: the two files are
    /// saved one after the other. `fresh`: the settings are only defaults,
    /// and take what the active profiles say.
    pub fn settle(&mut self, settings: &mut Value, fresh: bool) -> Result<(), String> {
        for kind in [Kind::Mixer, Kind::Mic] {
            let written = settings.pointer(kind.active_at()).and_then(Value::as_str);
            let written = written.unwrap_or_default().to_owned();
            let set = self.set(kind);
            if !written.is_empty() {
                set.active = set.place(&written);
            }
            if fresh && written.is_empty() && set.active.is_none() {
                set.active = set.place(factory::first(kind));
            }
            if fresh && let Some(place) = set.active {
                let new = settings::adopt(&set.profiles[place].1);
                // 48 V only when the user says so.
                if kind == Kind::Mic
                    && new.pointer("/mic_status/mic_type") == Some(&json!("Condenser"))
                {
                    set.active = None;
                } else {
                    kind.put(&new, settings);
                }
            }
            if set.active.is_none() {
                let name = if written.is_empty() {
                    tr("Il mio profilo", "My profile").to_owned()
                } else {
                    written
                };
                let name = set.free_name(&name);
                self.create(kind, &name, settings)?;
            }
        }
        self.write_names(settings);
        Ok(())
    }

    /// The active names, to be saved with the settings.
    pub fn write_names(&self, settings: &mut Value) {
        let names = self.names();
        for kind in [Kind::Mixer, Kind::Mic] {
            if let Some(old) = settings.pointer_mut(kind.active_at()) {
                *old = json!(names.of(kind).1.unwrap_or_default());
            }
        }
    }

    /// Changes to another profile: the settings as they are now stay in the
    /// one that was active.
    pub fn use_one(&mut self, kind: Kind, name: &str, settings: &mut Value) -> Result<(), String> {
        let set = self.set(kind);
        let place = set.find(name)?;
        set.keep(kind.part(settings));
        set.active = Some(place);
        // What the profile does not say goes back to its default.
        let new = settings::adopt(&set.profiles[place].1);
        kind.put(&new, settings);
        Ok(())
    }

    /// This microphone profile turns 48 V on.
    pub fn is_condenser(&self, name: &str) -> bool {
        self.mic.place(name).is_some_and(|place| {
            self.mic.profiles[place].1.pointer("/mic_status/mic_type") == Some(&json!("Condenser"))
        })
    }

    /// A new profile with the settings as they are now, active from here on.
    pub fn create(&mut self, kind: Kind, name: &str, settings: &Value) -> Result<(), String> {
        let set = self.set(kind);
        let name = set.new_name(name, None)?;
        let part = kind.part(settings);
        set.keep(part.clone());
        set.active = Some(set.profiles.len());
        set.profiles.push((name, part));
        Ok(())
    }

    pub fn rename(&mut self, kind: Kind, old: &str, new: &str) -> Result<(), String> {
        let set = self.set(kind);
        let place = set.find(old)?;
        set.profiles[place].0 = set.new_name(new, Some(place))?;
        Ok(())
    }

    pub fn delete(&mut self, kind: Kind, name: &str) -> Result<(), String> {
        let set = self.set(kind);
        let place = set.find(name)?;
        match &mut set.active {
            Some(active) if *active == place => {
                return Err(tr(
                    "Il profilo in uso non si può eliminare: prima scegline un altro",
                    "The profile in use cannot be deleted: choose another one first",
                )
                .into());
            }
            Some(active) if *active > place => *active -= 1,
            _ => {}
        }
        set.profiles.remove(place);
        Ok(())
    }

    /// Back to what the original app says; if it is the one in use, the
    /// settings follow.
    pub fn restore(&mut self, kind: Kind, name: &str, settings: &mut Value) -> Result<(), String> {
        let set = self.set(kind);
        let place = set.find(name)?;
        let original = factory::profile(kind, name).ok_or_else(|| {
            tr!(
                "«{name}» non è un profilo predefinito",
                "“{name}” is not a default profile"
            )
        })?;
        let new = settings::adopt(&original);
        set.profiles[place].1 = kind.part(&new);
        if set.active == Some(place) {
            kind.put(&new, settings);
        }
        Ok(())
    }

    /// Writes a profile to a file; the one in use as the settings are now.
    pub fn export(
        &self,
        kind: Kind,
        name: &str,
        settings: &Value,
        file: &Path,
    ) -> Result<(), String> {
        let set = match kind {
            Kind::Mixer => &self.mixer,
            Kind::Mic => &self.mic,
        };
        let place = set.find(name)?;
        let part = if set.active == Some(place) {
            kind.part(settings)
        } else {
            set.profiles[place].1.clone()
        };
        share::write(file, DEVICE, name, json!({kind.key(): part}))
    }

    /// Adds the profile of a file, ours or of the original app, under a free
    /// name, which is returned. It is not used yet.
    pub fn import(&mut self, kind: Kind, file: &Path) -> Result<String, String> {
        let original = |extension: &str| {
            file.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension))
        };
        let stem = || {
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            stem.trim().chars().take(LONGEST_NAME - 4).collect()
        };
        let (name, of, found): (String, Kind, Value) = if original("goxlr") {
            let raw = import::read_file(file)?;
            (stem(), Kind::Mixer, import::mixer_profile(&raw)?)
        } else if original("goxlrMicProfile") {
            let raw = import::read_file(file)?;
            let found = import::mic_profile(&String::from_utf8_lossy(&raw))?;
            (stem(), Kind::Mic, found)
        } else {
            let (name, mut content) = share::read(file, DEVICE)?;
            let of = if content[Kind::Mixer.key()].is_object() {
                Kind::Mixer
            } else {
                Kind::Mic
            };
            (name, of, content[of.key()].take())
        };
        if of != kind {
            return Err(match of {
                Kind::Mixer => tr("è un profilo del mixer", "it is a mixer profile"),
                Kind::Mic => tr("è un profilo del microfono", "it is a microphone profile"),
            }
            .into());
        }
        if !found.is_object() {
            return Err(tr("il file è rovinato", "the file is damaged").into());
        }
        let set = self.set(kind);
        let name = set.free_name(&name);
        let name = set.new_name(&name, None)?;
        // Only what is known, with nothing missing.
        let part = kind.part(&settings::adopt(&found));
        set.profiles.push((name.clone(), part));
        Ok(name)
    }

    pub fn save(&self) -> std::io::Result<()> {
        if self.locked {
            return Err(std::io::Error::other(tr(
                "il file dei profili non si può leggere, lo lascio com'è",
                "the profiles file cannot be read, leaving it as it is",
            )));
        }
        let all = json!({
            "mixer": self.mixer.to_json(),
            "mic": self.mic.to_json(),
            "factory": self.factory,
        });
        settings::save(&self.file, &all)
    }
}

/// Moves the file to the first free name in `.bak`, `.bak2`, `.bak3`…
fn put_aside(file: &Path) -> std::io::Result<()> {
    let aside = (1..)
        .map(|n| match n {
            1 => file.with_extension("json.bak"),
            n => file.with_extension(format!("json.bak{n}")),
        })
        .find(|f| !f.exists());
    std::fs::rename(
        file,
        aside.unwrap_or_else(|| file.with_extension("json.bak")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found() -> Found {
        Found {
            mixer: vec![
                (
                    "night".into(),
                    json!({"levels": {"volumes": {"Music": 20}}}),
                ),
                (
                    "Day".into(),
                    json!({"levels": {"volumes": {"Music": 200}, "output_monitor": "LineOut"}}),
                ),
            ],
            mic: vec![("Desk".into(), json!({"levels": {"bleep": -9}}))],
            active_mixer: Some("day".into()),
            active_mic: Some("Gone".into()),
        }
    }

    fn profiles() -> Profiles {
        Profiles::new(PathBuf::from("unused.json"), found())
    }

    /// A folder of its own for each test.
    fn folder(test: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("goxlr-profiles-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_first_profiles_are_those_found() {
        let names = profiles().names();
        assert_eq!(
            names.of(Kind::Mixer),
            (&["Day".to_owned(), "night".to_owned()][..], Some("Day"))
        );
        assert_eq!(names.of(Kind::Mic), (&["Desk".to_owned()][..], None));
    }

    #[test]
    fn changing_profile_keeps_what_was_there() {
        let mut all = profiles();
        let mut now = settings::default();
        now["levels"]["volumes"]["Music"] = json!(77);
        now["levels"]["volumes"]["Game"] = json!(5);
        now["levels"]["bleep"] = json!(-3);
        now["mic_status"]["mic_type"] = json!("Jack");
        now["settings"]["mute_hold_duration"] = json!(900);
        let before = now.clone();

        all.use_one(Kind::Mixer, "night", &mut now).unwrap();
        assert_eq!(now["levels"]["volumes"]["Music"], 20);
        assert_eq!(now["levels"]["volumes"]["Game"], 128, "nothing old is left");
        for at in ["/levels/bleep", "/mic_status", "/settings"] {
            assert_eq!(now.pointer(at), before.pointer(at), "{at} is not the mixer");
        }
        assert_eq!(all.names().active_mixer.as_deref(), Some("night"));

        all.use_one(Kind::Mixer, "Day", &mut now).unwrap();
        assert_eq!(now, before, "as it was left, not as it was found");

        all.use_one(Kind::Mic, "Desk", &mut now).unwrap();
        assert_eq!(now["levels"]["bleep"], -9);
        assert_eq!(now["mic_status"], settings::default()["mic_status"]);
        assert_eq!(now["levels"]["volumes"], before["levels"]["volumes"]);
    }

    #[test]
    fn the_same_or_an_unknown_profile_changes_nothing() {
        let mut all = profiles();
        let mut now = settings::default();
        let before = now.clone();
        all.use_one(Kind::Mixer, "Day", &mut now).unwrap();
        assert_eq!(now, before);
        assert!(all.use_one(Kind::Mixer, "Desk", &mut now).is_err());
        assert_eq!(now, before);
        assert_eq!(all.names().active_mixer.as_deref(), Some("Day"));
    }

    #[test]
    fn those_of_the_original_app_are_added_once() {
        let folder = folder("factory");
        let file = folder.join("goxlr-profiles.json");
        let mine = || Found {
            mixer: vec![(
                "default".into(),
                json!({"levels": {"volumes": {"Music": 9}}}),
            )],
            ..Found::default()
        };
        let mut all = Profiles::load_or(file.clone(), mine);
        all.add_factory();
        assert_eq!(
            all.names().mixer,
            [
                "default",
                "Default - Red",
                "Default - Teal Blue",
                "Default - Vaporwave",
                "Sleep"
            ]
        );
        assert_eq!(all.names().mic, ["DEFAULT"]);
        let mut now = settings::default();
        all.use_one(Kind::Mixer, "default", &mut now).unwrap();
        assert_eq!(*music(&now), 9, "the user's own version is kept");
        // Restored while in use, and while not.
        all.restore(Kind::Mixer, "default", &mut now).unwrap();
        assert_eq!(*music(&now), 123);
        let before = now.clone();
        all.restore(Kind::Mixer, "Sleep", &mut now).unwrap();
        assert_eq!(now, before);
        assert!(all.restore(Kind::Mixer, "nobody", &mut now).is_err());
        // One deleted does not come back.
        all.delete(Kind::Mixer, "Sleep").unwrap();
        all.save().unwrap();
        let mut again = Profiles::load_or(file, || panic!("not the first time"));
        again.add_factory();
        assert_eq!(again.names().mixer.len(), 4);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn who_starts_now_starts_from_the_original_default() {
        let mut all = with(Set::default(), Set::default());
        all.add_factory();
        let mut now = settings::default();
        all.settle(&mut now, true).unwrap();
        assert_eq!(
            now["active_profiles"],
            json!({"mixer": "Default", "mic": "DEFAULT"})
        );
        assert_eq!(*music(&now), 123);
        assert_eq!(now["mic_status"]["mic_gains"]["Dynamic"], 30);
    }

    #[test]
    fn a_new_profile_is_a_copy_and_active() {
        let mut all = profiles();
        let mut now = settings::default();
        now["levels"]["volumes"]["Music"] = json!(77);
        all.create(Kind::Mixer, "  Party ", &now).unwrap();
        assert_eq!(all.names().mixer, ["Day", "night", "Party"]);
        assert_eq!(all.names().active_mixer.as_deref(), Some("Party"));
        now["levels"]["volumes"]["Music"] = json!(1);
        all.use_one(Kind::Mixer, "Day", &mut now).unwrap();
        assert_eq!(now["levels"]["volumes"]["Music"], 77);
        all.use_one(Kind::Mixer, "Party", &mut now).unwrap();
        assert_eq!(now["levels"]["volumes"]["Music"], 1);
        // The microphones have names of their own.
        all.create(Kind::Mic, "Party", &now).unwrap();
        assert_eq!(all.names().active_mic.as_deref(), Some("Party"));
    }

    #[test]
    fn names_are_checked() {
        let mut all = profiles();
        let now = settings::default();
        for wrong in ["", "   ", "NIGHT", " day", &"x".repeat(65)] {
            assert!(all.create(Kind::Mixer, wrong, &now).is_err(), "{wrong:?}");
            assert!(all.rename(Kind::Mixer, "Day", wrong).is_err() || wrong == " day");
        }
        assert_eq!(all.names().mixer.len(), 2);
        all.create(Kind::Mixer, &"è".repeat(64), &now).unwrap();
    }

    #[test]
    fn renaming_and_deleting_follow_the_active_one() {
        let mut all = profiles();
        all.rename(Kind::Mixer, "Day", "DAY").unwrap();
        assert_eq!(all.names().active_mixer.as_deref(), Some("DAY"));
        assert!(all.delete(Kind::Mixer, "DAY").is_err());
        // It comes before the active one.
        all.delete(Kind::Mixer, "night").unwrap();
        assert_eq!(all.names().mixer, ["DAY"]);
        assert_eq!(all.names().active_mixer.as_deref(), Some("DAY"));
        assert!(all.delete(Kind::Mixer, "night").is_err());
        assert!(all.rename(Kind::Mixer, "night", "x").is_err());
    }

    #[test]
    fn the_file_is_read_back() {
        let folder = folder("back");
        let file = folder.join("goxlr-profiles.json");
        let mut all = Profiles::load_or(file.clone(), found);
        all.create(Kind::Mic, "Sofa", &settings::default()).unwrap();
        all.save().unwrap();
        all.save().unwrap();
        let again = Profiles::load_or(file, || panic!("not the first time"));
        assert_eq!(again.names(), all.names());
        let (mut a, mut b) = (settings::default(), settings::default());
        let mut again = again;
        all.use_one(Kind::Mixer, "night", &mut a).unwrap();
        again.use_one(Kind::Mixer, "night", &mut b).unwrap();
        assert_eq!(a, b);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_damaged_file_is_put_aside() {
        let folder = folder("damaged");
        let file = folder.join("goxlr-profiles.json");
        for (content, aside) in [
            ("{", "goxlr-profiles.json.bak"),
            (r#"{"mixer": 3}"#, "goxlr-profiles.json.bak2"),
        ] {
            std::fs::write(&file, content).unwrap();
            let all = Profiles::load_or(file.clone(), found);
            assert_eq!(all.names().mixer.len(), 2);
            all.save().unwrap();
            let kept = std::fs::read_to_string(folder.join(aside)).unwrap();
            assert_eq!(kept, content);
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let folder = folder("locked");
        let mut all = Profiles::new(folder.join("goxlr-profiles.json"), found());
        all.locked = true;
        assert!(all.save().is_err());
        assert!(!folder.join("goxlr-profiles.json").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_profile_that_powers_the_microphone_is_told() {
        let mic = |kind: &str| json!({"mic_status": {"mic_type": kind}});
        let profiles = Profiles {
            file: PathBuf::new(),
            mixer: Set::default(),
            mic: Set::new(
                vec![("a".into(), mic("Condenser")), ("b".into(), mic("Dynamic"))],
                None,
            ),
            locked: false,
            factory: false,
        };
        let told = ["a", "b", "c"].map(|n| profiles.is_condenser(n));
        assert_eq!(told, [true, false, false]);
    }

    #[test]
    fn a_profile_goes_through_a_file() {
        let folder = folder("share");
        let file = folder.join("mine.json");
        let mut all = profiles();
        let mut now = settings::default();
        *now.pointer_mut("/levels/volumes/Music").unwrap() = json!(77);
        // In use: as it is now, not as it was kept.
        all.export(Kind::Mixer, "Day", &now, &file).unwrap();
        assert!(all.import(Kind::Mic, &file).is_err(), "of the mixer");
        assert_eq!(all.import(Kind::Mixer, &file).unwrap(), "Day 2");
        assert_eq!(all.names().active_mixer.as_deref(), Some("Day"));
        let mut then = settings::default();
        all.use_one(Kind::Mixer, "Day 2", &mut then).unwrap();
        assert_eq!(*music(&then), 77);
        // Not in use.
        all.export(Kind::Mic, "Desk", &now, &file).unwrap();
        assert_eq!(all.import(Kind::Mic, &file).unwrap(), "Desk 2");
        all.use_one(Kind::Mic, "Desk 2", &mut then).unwrap();
        assert_eq!(then["levels"]["bleep"], -9);
        assert!(all.export(Kind::Mic, "Nobody", &now, &file).is_err());
        std::fs::write(&file, "{}").unwrap();
        assert!(all.import(Kind::Mixer, &file).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn files_of_the_original_app_are_imported() {
        let assets =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/tc-helicon/goxlr-mini/profiles");
        let mut all = with(Set::default(), Set::default());
        let mut now = settings::default();
        let red = assets.join("Default - Red.goxlr");
        assert_eq!(all.import(Kind::Mixer, &red).unwrap(), "Default - Red");
        assert!(all.import(Kind::Mic, &red).is_err());
        all.use_one(Kind::Mixer, "Default - Red", &mut now).unwrap();
        let light = "/lighting/faders/A/colours/colour_two";
        assert_eq!(now.pointer(light), Some(&json!("FF0000")));
        let mic = assets.join("DEFAULT.goxlrMicProfile");
        assert_eq!(all.import(Kind::Mic, &mic).unwrap(), "DEFAULT");
    }

    fn with(mixer: Set, mic: Set) -> Profiles {
        Profiles {
            file: PathBuf::new(),
            mixer,
            mic,
            locked: false,
            factory: false,
        }
    }

    fn music(settings: &Value) -> &Value {
        &settings["levels"]["volumes"]["Music"]
    }

    #[test]
    fn default_settings_never_cover_the_profile_in_use() {
        let loud = json!({"levels": {"volumes": {"Music": 77}}});
        let powered = json!({"mic_status": {"mic_type": "Condenser"}});
        let mut profiles = with(
            Set::new(vec![("mine".into(), loud)], Some("mine")),
            Set::new(vec![("studio".into(), powered)], Some("studio")),
        );
        let mut settings = settings::default();
        profiles.settle(&mut settings, true).unwrap();
        assert_eq!(*music(&settings), 77);
        assert_eq!(settings["active_profiles"]["mixer"], "mine");
        assert_eq!(settings["mic_status"]["mic_type"], "Dynamic", "no 48 V");
        assert!(profiles.is_condenser("studio"), "and it is still there");
        assert_eq!(profiles.names().mic.len(), 2);
    }

    #[test]
    fn the_names_saved_with_the_settings_win() {
        let volume = |v: u8| json!({"levels": {"volumes": {"Music": v}}});
        // Saved only here, the change to "b" never reached the settings.
        let set = Set::new(
            vec![("a".into(), volume(1)), ("b".into(), volume(2))],
            Some("b"),
        );
        let mut profiles = with(set, Set::default());
        let mut settings = settings::default();
        settings["active_profiles"]["mixer"] = json!("a");
        settings["levels"]["volumes"]["Music"] = json!(9);
        profiles.settle(&mut settings, false).unwrap();
        assert_eq!(profiles.names().active_mixer.as_deref(), Some("a"));
        profiles.use_one(Kind::Mixer, "b", &mut settings).unwrap();
        assert_eq!(*music(&settings), 2);
        profiles.use_one(Kind::Mixer, "a", &mut settings).unwrap();
        assert_eq!(*music(&settings), 9);
        // One that is only in the settings is made again.
        settings["active_profiles"]["mixer"] = json!("lost");
        profiles.settle(&mut settings, false).unwrap();
        assert_eq!(profiles.names().active_mixer.as_deref(), Some("lost"));
    }
}
