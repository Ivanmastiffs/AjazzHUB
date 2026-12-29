//! An onboard profile as a file: what the buttons do, the macros they play
//! and the DPI levels. The options (polling rate, debounce, standby…) are the
//! mouse's own, the same for every profile, and stay out.

use super::Mouse;
use super::link::State;
use super::pages::snap_dpi;
use config::MouseMacros;
use i18n::tr;
use protocol::mouse::{self as proto, Action, Button, DpiLevel, DpiTable, MacroMode};
use protocol::ops::Macro;
use serde_json::{Value, json};

pub const DEVICE: &str = "AJ179 PRO";

/// A macro of the file, with its repeat count.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Played {
    content: Macro,
    repeat: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    Plain(Action),
    /// The macro at this place of the file.
    Macro(MacroMode, usize),
}

/// A profile read from a file, not written yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub name: String,
    buttons: Vec<(Button, Does)>,
    macros: Vec<Played>,
    current: usize,
    levels: Vec<DpiLevel>,
}

/// The active profile, and how many buttons could not be told: they play a
/// macro that is not in the library, or do something unknown.
pub fn export(state: &State, library: &MouseMacros) -> (Value, usize) {
    let mut left = 0;
    let mut slots: Vec<u8> = Vec::new();
    let mut macros = Vec::new();
    let mut buttons = json!({});
    for b in Button::ALL {
        let action = proto::action_of(state.keys(), b);
        let told = match action {
            Action::Macro { slot, .. } => {
                let place = slots.iter().position(|s| *s == slot).or_else(|| {
                    let i = library.slots.iter().position(|s| *s == slot)?;
                    let m = library.macros.macros.get(i)?;
                    let repeat = library.written.iter().find(|w| w.slot == slot);
                    macros.push(json!({
                        "name": m.name,
                        "events": m.events,
                        "repeat": repeat.map_or(1, |w| w.repeat),
                    }));
                    slots.push(slot);
                    Some(slots.len() - 1)
                });
                // In the file the slot is the place of the macro.
                place.map(|p| {
                    let mut bytes = action.encode();
                    bytes[2] = p as u8;
                    bytes
                })
            }
            Action::Other(_) => None,
            _ => Some(action.encode()),
        };
        match told {
            Some(bytes) => buttons[format!("{b:?}")] = json!(bytes),
            None => left += 1,
        }
    }
    let levels: Vec<Value> = state
        .dpi
        .levels
        .iter()
        .map(|l| json!({"x": l.x, "y": l.y, "color": l.color}))
        .collect();
    let content = json!({
        "buttons": buttons,
        "macros": macros,
        "dpi": {"current": state.dpi.current, "levels": levels},
    });
    (content, left)
}

fn numbers<const N: usize>(value: &Value) -> Option<[u8; N]> {
    serde_json::from_value::<Vec<u8>>(value.clone())
        .ok()?
        .try_into()
        .ok()
}

/// Everything is checked here, before anything reaches the mouse.
pub fn read(name: String, content: &Value) -> Result<Import, String> {
    let damaged = || tr("il file è rovinato", "the file is damaged").to_owned();
    let mut macros = Vec::new();
    for m in content["macros"].as_array().ok_or_else(damaged)? {
        let content: Macro = serde_json::from_value(m.clone()).map_err(|_| damaged())?;
        let repeat = m["repeat"].as_u64().and_then(|r| u16::try_from(r).ok());
        let repeat = repeat.ok_or_else(damaged)?.max(1);
        super::macro_packets(0, repeat, &content.events)?;
        macros.push(Played { content, repeat });
    }
    let told = content["buttons"].as_object().ok_or_else(damaged)?;
    let mut buttons = Vec::new();
    for b in Button::ALL {
        let does = match told.get(&format!("{b:?}")) {
            // Not told: as it comes.
            None => Does::Plain(b.default_action()),
            Some(bytes) => match Action::decode(numbers(bytes).ok_or_else(damaged)?) {
                Action::Macro { mode, slot } if usize::from(slot) < macros.len() => {
                    Does::Macro(mode, slot.into())
                }
                Action::Macro { .. } | Action::Other(_) => return Err(damaged()),
                action => Does::Plain(action),
            },
        };
        // The clicks are not to be changed, whatever the file says.
        let does = if b.is_click() {
            Does::Plain(b.default_action())
        } else {
            does
        };
        buttons.push((b, does));
    }
    let mut levels = Vec::new();
    for l in content["dpi"]["levels"].as_array().ok_or_else(damaged)? {
        let dpi = |key: &str| l[key].as_u64().and_then(|v| u16::try_from(v).ok());
        levels.push(DpiLevel {
            x: dpi("x").ok_or_else(damaged)?,
            y: dpi("y").ok_or_else(damaged)?,
            color: numbers(&l["color"]).ok_or_else(damaged)?,
        });
    }
    let current = content["dpi"]["current"].as_u64().unwrap_or_default();
    Ok(Import {
        name,
        buttons,
        macros,
        current: usize::try_from(current).unwrap_or_default(),
        levels,
    })
}

impl Import {
    /// The levels as this mouse can have them: as many as it has, in its
    /// range. `None` if none of them would be on.
    fn dpi(&self, now: &DpiTable, variant: &proto::Variant) -> Option<DpiTable> {
        let mut table = now.clone();
        for (i, level) in table.levels.iter_mut().enumerate() {
            *level = match self.levels.get(i) {
                Some(l) if l.enabled() => DpiLevel {
                    x: snap_dpi(l.x, variant),
                    y: if l.y == 0 { 0 } else { snap_dpi(l.y, variant) },
                    color: l.color,
                },
                Some(l) => DpiLevel { x: 0, y: 0, ..*l },
                None => DpiLevel {
                    x: 0,
                    y: 0,
                    ..*level
                },
            };
        }
        let on = |i: &usize| table.levels.get(*i).is_some_and(DpiLevel::enabled);
        let current = Some(self.current)
            .filter(on)
            .or_else(|| (0..table.levels.len()).find(on))?;
        table.current = current as u8;
        Some(table)
    }
}

impl Mouse {
    /// Writes `import` over the active profile. The macros it plays join the
    /// library, unless they are already there.
    pub(super) fn import(&mut self, import: &Import) -> Result<(), String> {
        let not_ready = || tr("periferica non pronta", "device not ready").to_owned();
        let state = self.state.clone().ok_or_else(not_ready)?;
        self.sync_slots();
        let mut places = Vec::new();
        let mut new = Vec::new();
        for m in &import.macros {
            let known = self
                .library
                .macros
                .macros
                .iter()
                .zip(&self.library.slots)
                .position(|(own, slot)| {
                    // The count is the slot's: another one would change
                    // what the other buttons do.
                    own.events == m.content.events
                        && (self.repeat_of(*slot) == m.repeat
                            || self.buttons_with_macro(*slot).is_empty())
                });
            places.push(known.unwrap_or_else(|| {
                new.push(m.content.clone());
                self.library.macros.macros.len() + new.len() - 1
            }));
        }
        if self.library.macros.macros.len() + new.len() > usize::from(proto::MACRO_SLOTS) {
            return Err(tr(
                "non c'è posto per le sue macro: eliminane qualcuna",
                "there is no room for its macros: delete some",
            )
            .into());
        }
        self.library.macros.macros.extend(new);
        self.sync_slots();

        let profile = state.options.profile();
        for (button, does) in &import.buttons {
            let (action, repeat) = match *does {
                Does::Plain(action) => (action, 1),
                Does::Macro(mode, i) => {
                    let slot = self.library.slots[places[i]];
                    (Action::Macro { mode, slot }, import.macros[i].repeat)
                }
            };
            // A macro goes again: its count may be another.
            if matches!(does, Does::Macro(..)) || proto::action_of(state.keys(), *button) != action
            {
                self.set_key_on(profile, *button, action, repeat)?;
            }
        }
        if let Some(table) = import.dpi(&state.dpi, state.variant) {
            self.set_dpi(table);
        }
        // «Profilo 3» would be misleading in another place.
        let numbered = |n: u8| {
            let n = n + 1;
            import.name == format!("Profilo {n}") || import.name == format!("Profile {n}")
        };
        if !(0..proto::PROFILES).any(numbered) {
            super::profiles::set_name(self, profile, &import.name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::mouse::{MouseFn, Options, PAW3395, PAW3950};
    use protocol::ops::MacroEvent;

    fn level(x: u16) -> DpiLevel {
        DpiLevel {
            x,
            y: 0,
            color: [1, 2, 3],
        }
    }

    fn state() -> State {
        let mut keys = [[0u8; 4]; 16];
        for b in Button::ALL {
            keys[usize::from(b.slot())] = b.default_action().encode();
        }
        State {
            variant: &PAW3395,
            firmware: 0x301,
            options: Options::from_reply([0; 64]),
            dpi: DpiTable {
                current: 1,
                levels: [400, 800, 32_000, 0].map(level).to_vec(),
            },
            profiles: [keys; proto::PROFILES as usize],
            max_rate: 1000,
        }
    }

    /// A file made with another version, or by hand.
    #[test]
    fn the_clicks_stay_clicks() {
        let mut s = state();
        bind(&mut s, Button::Left, Action::Disabled);
        bind(&mut s, Button::Back, Action::Disabled);
        let (content, _) = export(&s, &MouseMacros::default());
        let import = read("x".into(), &content).unwrap();
        let does = |b| import.buttons.iter().find(|(of, _)| *of == b).unwrap().1;
        let usual = Button::Left.default_action();
        assert_eq!(does(Button::Left), Does::Plain(usual));
        assert_eq!(does(Button::Back), Does::Plain(Action::Disabled));
    }

    fn bind(state: &mut State, b: Button, action: Action) {
        state.profiles[0][usize::from(b.slot())] = action.encode();
    }

    fn mouse(state: State) -> Mouse {
        let mut m = Mouse::new(&eframe::egui::Context::default(), None);
        m.state = Some(state);
        m
    }

    fn a_macro(usage: u8) -> Macro {
        Macro {
            name: format!("m{usage}"),
            events: vec![MacroEvent::KeyDown {
                usage,
                delay_ms: 10,
            }],
        }
    }

    #[test]
    fn a_profile_comes_back_with_its_macros() {
        let mut from = state();
        let plays = |slot| Action::Macro {
            mode: MacroMode::Hold,
            slot,
        };
        bind(&mut from, Button::Forward, plays(7));
        bind(&mut from, Button::Back, plays(9));
        bind(&mut from, Button::Middle, Action::Combo([0xE0, 6, 0]));
        let mut library = MouseMacros::default();
        library.macros.macros = vec![a_macro(4), a_macro(5)];
        library.slots = vec![3, 7];
        library.written = vec![config::WrittenMacro {
            slot: 7,
            repeat: 5,
            events: a_macro(5).events,
        }];
        let (content, left) = export(&from, &library);
        assert_eq!(left, 1, "the macro in slot 9 is unknown");

        let import = read("Gioco".into(), &content).unwrap();
        let mut to = mouse(state());
        to.library.macros.macros = vec![a_macro(8)];
        to.import(&import).unwrap();
        assert_eq!(to.library.macros.macros, [a_macro(8), a_macro(5)]);
        assert_eq!(to.library.slots.len(), 2);
        assert_eq!(to.library.profile_names, ["Gioco"]);
        assert_eq!(import.macros[0].repeat, 5);
        // Again: the macro is already there.
        to.import(&import).unwrap();
        assert_eq!(to.library.macros.macros.len(), 2);
        assert_eq!(
            import.buttons[6],
            (Button::Back, Does::Plain(Action::Mouse(MouseFn::Back)))
        );
    }

    #[test]
    fn levels_fit_the_mouse() {
        let (content, _) = export(&state(), &MouseMacros::default());
        let mut import = read("x".into(), &content).unwrap();
        import.levels[2].x = 42_000;
        import.current = 3;
        let now = DpiTable {
            current: 0,
            levels: vec![level(400); 6],
        };
        let table = import.dpi(&now, &PAW3395).unwrap();
        let x: Vec<u16> = table.levels.iter().map(|l| l.x).collect();
        assert_eq!(x, [400, 800, 32_000, 0, 0, 0]);
        assert_eq!(table.current, 0, "the one it had is off");
        assert_eq!(import.dpi(&now, &PAW3950).unwrap().levels[2].x, 42_000);
        import.levels.clear();
        assert!(import.dpi(&now, &PAW3395).is_none());
    }

    #[test]
    fn a_damaged_file_writes_nothing() {
        let (good, _) = export(&state(), &MouseMacros::default());
        assert!(read("x".into(), &good).is_ok());
        for (at, bad) in [
            ("/buttons/Left", json!([1, 2])),
            ("/buttons/Left", json!([9, 0, 0, 0])),
            ("/buttons/Left", json!([200, 1, 1, 1])),
            ("/buttons", json!(3)),
            ("/macros", json!([{"name": "a", "events": [], "repeat": 1}])),
            (
                "/dpi/levels",
                json!([{"x": 70_000, "y": 0, "color": [0, 0, 0]}]),
            ),
        ] {
            let mut content = good.clone();
            *content.pointer_mut(at).unwrap() = bad.clone();
            assert!(read("x".into(), &content).is_err(), "{at} {bad}");
        }
    }
}
