//! An onboard profile as a file: lighting, keys and the macros they play,
//! which the file numbers on its own. The per-key colours are one table for all the profiles: they
//! are in the file only when the profile shows them.

use super::link::State;
use super::{Ak33, Event};
use hub_i18n::tr;
use hub_protocol::ak33::{
    Action, Colors, Config, Direction, Effect, KEYS, KeyMap, StoredMacro, TeamColour,
};
use hub_protocol::ops::Macro;
use serde_json::{Value, json};

pub const DEVICE: &str = "AK33 RGB";

/// A profile read from a file, not written yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub name: String,
    lighting: Value,
    /// Only the keys that do something else than out of the box.
    keys: Vec<(&'static str, Action)>,
    /// The macros the keys play; `Action::Macro` is a position in here.
    macros: Vec<StoredMacro>,
    colors: Option<Vec<(&'static str, [u8; 3])>>,
}

/// The active profile, and how many keys could not be told.
pub fn export(state: &State) -> (Value, usize) {
    let c = state.config();
    let mut left = 0;
    let mut played: Vec<u8> = Vec::new();
    let mut keys = json!({});
    let mut colors = json!({});
    for k in &KEYS {
        colors[k.id] = json!(state.colors.get(k));
        match state.keymap().action(k, &state.default_keys) {
            Some(Action::Macro(n)) if usize::from(n) < state.macros.0.len() => {
                let at = played.iter().position(|p| *p == n).unwrap_or_else(|| {
                    played.push(n);
                    played.len() - 1
                });
                keys[k.id] = json!(Action::Macro(at as u8).entry());
            }
            Some(Action::Macro(_) | Action::Other(_)) => left += 1,
            Some(a) if a != Action::Key(k.usage) => keys[k.id] = json!(a.entry()),
            _ => {}
        }
    }
    let mut content = json!({
        "lighting": {
            "effect": c.effect().map(Effect::number),
            "brightness": c.brightness(),
            "speed": c.speed(),
            "second_direction": c.direction() == Direction::Second,
            "multicolour": c.multicolour(),
            "colour": c.colour(),
            "team": c.team() as u8,
        },
        "keys": keys,
    });
    if !played.is_empty() {
        content["macros"] = played
            .iter()
            .map(|n| {
                let m = &state.macros.0[usize::from(*n)];
                let name = if m.name.is_empty() {
                    format!("Macro {}", n + 1)
                } else {
                    m.name.clone()
                };
                json!({"name": name, "times": m.times, "events": m.events})
            })
            .collect();
    }
    if c.effect() == Some(Effect::PerKey) {
        content["colors"] = colors;
    }
    (content, left)
}

fn three(value: &Value) -> Option<[u8; 3]> {
    serde_json::from_value(value.clone()).ok()
}

/// The lighting of the file over `config`, whose other bytes stay.
fn lighting(l: &Value, mut config: Config) -> Option<Config> {
    let byte = |key: &str| l[key].as_u64().and_then(|v| u8::try_from(v).ok());
    // One the original does not list was not told: it stays as it is.
    if !l["effect"].is_null() {
        config.set_effect(Effect::from_number(byte("effect")?)?);
    }
    config.set_brightness(byte("brightness")?);
    config.set_speed(byte("speed")?);
    config.set_direction(if l["second_direction"].as_bool()? {
        Direction::Second
    } else {
        Direction::First
    });
    config.set_multicolour(l["multicolour"].as_bool()?);
    config.set_colour(three(&l["colour"])?);
    config.set_team(*TeamColour::ALL.get(usize::from(byte("team")?))?);
    Some(config)
}

/// Everything is checked here, before anything reaches the keyboard. Keys
/// that this keyboard does not have are passed over.
pub fn read(name: String, content: &Value) -> Result<Import, String> {
    understand(name, content)
        .ok_or_else(|| tr("il file è rovinato", "the file is damaged").to_owned())
}

fn understand(name: String, content: &Value) -> Option<Import> {
    let blank = Config::from_bytes(&[0; hub_protocol::ak33::CONFIG_LEN])?;
    lighting(&content["lighting"], blank)?;
    let macros: Vec<StoredMacro> = match content.get("macros") {
        None => Vec::new(),
        Some(told) => told
            .as_array()?
            .iter()
            .map(|m| {
                let times = u8::try_from(m["times"].as_u64()?).ok()?;
                let mut content: Macro = serde_json::from_value(m.clone()).ok()?;
                content.name = content.name.chars().take(40).collect();
                Some(StoredMacro::new(&content, times))
            })
            .collect::<Option<_>>()?,
    };
    let told = content["keys"].as_object()?;
    let mut keys = Vec::new();
    for k in &KEYS {
        if let Some(entry) = told.get(k.id) {
            match Action::from_entry(three(entry)?) {
                Action::Macro(n) if usize::from(n) >= macros.len() => return None,
                Action::Other(_) => return None,
                action => keys.push((k.id, action)),
            }
        }
    }
    let colors = match content.get("colors") {
        None => None,
        Some(told) => {
            let told = told.as_object()?;
            let mut colors = Vec::new();
            for k in &KEYS {
                if let Some(c) = told.get(k.id) {
                    colors.push((k.id, three(c)?));
                }
            }
            Some(colors)
        }
    };
    Some(Import {
        name,
        lighting: content["lighting"].clone(),
        keys,
        macros,
        colors,
    })
}

impl Import {
    /// It brings the per-key colours, which all the profiles share.
    pub fn has_colors(&self) -> bool {
        self.colors.is_some()
    }

    /// `places` says where each macro of the file is on the keyboard.
    fn keymap(&self, now: &KeyMap, default: &KeyMap, places: &[u8]) -> KeyMap {
        let mut map = now.clone();
        for k in &KEYS {
            let told = self.keys.iter().find(|(id, _)| *id == k.id);
            let action = match told {
                Some((_, Action::Macro(n))) => Action::Macro(places[usize::from(*n)]),
                Some((_, a)) => *a,
                None => Action::Key(k.usage),
            };
            map.set(k, default, action);
        }
        map
    }

    fn colors(&self, now: &Colors) -> Colors {
        let mut table = now.clone();
        for (id, rgb) in self.colors.iter().flatten() {
            if let Some(k) = hub_protocol::ak33::key(id) {
                table.set(k, *rgb);
            }
        }
        table
    }
}

impl Ak33 {
    /// Writes `import` over the active profile.
    pub(super) fn import(&mut self, import: &Import) -> Result<(), Event> {
        let Some(s) = &self.state else {
            return Ok(());
        };
        let colors = import.colors(&s.colors);
        let config = lighting(&import.lighting, *s.config());
        self.add_macros(&import.macros, |s, places| {
            import.keymap(s.keymap(), &s.default_keys, places)
        })?;
        self.set_colors(colors);
        if let Some(config) = config {
            self.set_config(config);
        }
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use hub_protocol::ak33::{CONFIG_LEN, Macros, Media, SLOTS, key};
    use hub_protocol::ops::MacroEvent;

    pub fn state() -> State {
        let mut slots = vec![[0u8; 3]; SLOTS];
        for (i, k) in KEYS.iter().enumerate().filter(|(_, k)| k.usage != 0) {
            slots[i] = Action::Key(k.usage).entry();
        }
        let map = KeyMap::from_bytes(&slots.concat()).unwrap();
        let mut config = Config::from_bytes(&[7; CONFIG_LEN]).unwrap();
        config.reset_lighting();
        config.set_team(TeamColour::Green);
        State {
            profile: 1,
            configs: vec![config; 3],
            keys: vec![map.clone(); 3],
            default_keys: map,
            colors: Colors::from_bytes(&[9; SLOTS * 3]).unwrap(),
            macros: Macros::default(),
            macro_room: 4096,
        }
    }

    pub fn put(s: &mut State, id: &str, action: Action) {
        let default = s.default_keys.clone();
        s.keys[1].set(key(id).unwrap(), &default, action);
    }

    #[test]
    fn a_profile_comes_back() {
        let mut from = state();
        put(&mut from, "A", Action::Media(Media::Mute));
        put(&mut from, "B", Action::Disabled);
        put(&mut from, "C", Action::Macro(2));
        from.configs[1].set_effect(Effect::PerKey);
        from.configs[1].set_speed(1);
        from.colors.set(key("Q").unwrap(), [1, 2, 3]);
        let (content, left) = export(&from);
        assert_eq!(left, 1);
        let import = read("x".into(), &content).unwrap();

        let mut to = state();
        put(&mut to, "D", Action::Disabled);
        put(&mut from, "C", Action::Key(key("C").unwrap().usage));
        let map = import.keymap(to.keymap(), &to.default_keys, &[]);
        assert_eq!(map, from.keys[1], "D too is as in the file");
        assert_eq!(import.colors(&to.colors), from.colors);
        let config = lighting(&import.lighting, *to.config()).unwrap();
        assert_eq!(config, from.configs[1]);
    }

    #[test]
    fn the_macros_played_go_with_the_keys() {
        let m = |usage| StoredMacro {
            name: format!("m{usage}"),
            times: 3,
            events: vec![MacroEvent::KeyDown {
                usage,
                delay_ms: 20,
            }],
        };
        let mut from = state();
        from.macros = Macros(vec![m(4), m(5), m(6)]);
        put(&mut from, "C", Action::Macro(2));
        put(&mut from, "D", Action::Macro(2));
        put(&mut from, "E", Action::Macro(1));
        let (content, left) = export(&from);
        assert_eq!(left, 0);
        let import = read("x".into(), &content).unwrap();
        assert_eq!(import.macros, [m(5), m(6)]);

        let mut kb = Ak33::new(&eframe::egui::Context::default());
        let mut to = state();
        to.macros = Macros(vec![m(9), m(5)]);
        kb.edited = super::super::macros::Edited::of(&to.macros);
        kb.state = Some(to);
        assert!(kb.import(&import).is_ok());
        let s = kb.state.unwrap();
        assert_eq!(s.macros.0, [m(9), m(5), m(6)]);
        let does = |id| s.keymap().action(key(id).unwrap(), &s.default_keys);
        assert_eq!(does("C"), Some(Action::Macro(2)));
        assert_eq!(does("D"), Some(Action::Macro(2)));
        assert_eq!(does("E"), Some(Action::Macro(1)));
    }

    #[test]
    fn shared_colours_go_only_with_the_effect_that_shows_them() {
        let (content, _) = export(&state());
        let import = read("x".into(), &content).unwrap();
        assert!(!import.has_colors());
        let now = state().colors;
        assert_eq!(import.colors(&now), now);
    }

    #[test]
    fn a_damaged_file_writes_nothing() {
        let (good, _) = export(&state());
        for (at, bad) in [
            ("/lighting/effect", json!(99)),
            ("/lighting/colour", json!([1])),
            ("/lighting", json!({})),
            ("/keys", json!({"A": [5, 1, 0]})),
            ("/keys", json!({"A": [99, 1, 0]})),
            ("/keys", json!([])),
        ] {
            let mut content = good.clone();
            *content.pointer_mut(at).unwrap() = bad.clone();
            assert!(read("x".into(), &content).is_err(), "{at} {bad}");
        }
    }
}
