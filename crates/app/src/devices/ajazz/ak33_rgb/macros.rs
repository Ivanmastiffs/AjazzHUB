//! The AK33 RGB's macros: what the shared Macro page edits. They live on the
//! keyboard, one list for all the profiles, and keys name them by position:
//! deleting one renumbers the keys in the same write.
//!
//! The first macros of the library are those on the keyboard, in the same
//! order; new ones follow until they are written.

use super::link::{Command, State};
use super::{Ak33, Event};
use crate::macro_page::{self, Library};
use device::Snapshot;
use i18n::tr;
use protocol::ak33::{Action, KEYS, KeyMap, MACRO_PAUSE_MAX, MACROS_MAX, Macros, StoredMacro};
use protocol::ops::{Macro, MacroSet};

/// The library as edited, with how many times each macro is played.
#[derive(Default)]
pub struct Edited {
    set: MacroSet,
    times: Vec<u8>,
    /// Macros were sent and the answer has not come; one was refused.
    sent: bool,
    refused: bool,
}

/// `stored` with a name for the macros that have none.
fn named(stored: &Macros) -> Macros {
    let mut all = stored.clone();
    for (i, m) in all.0.iter_mut().enumerate() {
        if m.name.is_empty() {
            m.name = format!("Macro {}", i + 1);
        }
    }
    all
}

impl Edited {
    pub fn of(stored: &Macros) -> Self {
        let stored = named(stored).0;
        Self {
            times: stored.iter().map(|m| m.times).collect(),
            set: MacroSet {
                macros: stored
                    .into_iter()
                    .map(|m| Macro {
                        name: m.name,
                        events: m.events,
                    })
                    .collect(),
            },
            ..Self::default()
        }
    }

    fn wanted(&self) -> Macros {
        let times = self.times.iter().copied().chain(std::iter::repeat(1));
        Macros(
            self.set
                .macros
                .iter()
                .zip(times)
                .map(|(m, t)| StoredMacro::new(m, t))
                .collect(),
        )
    }
}

/// Every profile's keys without macro `gone`: the keys playing it go back to
/// what they do out of the box, those of the later ones follow them.
fn without(keys: &[KeyMap], default: &KeyMap, gone: usize) -> Vec<KeyMap> {
    let mut all = keys.to_vec();
    for map in &mut all {
        for k in &KEYS {
            match map.action(k, default) {
                Some(Action::Macro(n)) if usize::from(n) == gone => {
                    map.set(k, default, Action::Key(k.usage));
                }
                Some(Action::Macro(n)) if usize::from(n) > gone => {
                    map.set(k, default, Action::Macro(n - 1));
                }
                _ => {}
            }
        }
    }
    all
}

fn no_room() -> String {
    tr(
        "Le macro non entrano nella memoria della periferica: accorciale o eliminane una.",
        "The macros do not fit in the device's memory: shorten or delete one.",
    )
    .into()
}

impl Ak33 {
    /// The macros a key can play: those on the keyboard, by position.
    pub(super) fn playable(&self) -> Vec<(u8, String)> {
        let Some(s) = &self.state else {
            return Vec::new();
        };
        (0u8..)
            .zip(s.macros.0.iter().zip(&self.edited.set.macros))
            .filter(|(_, (stored, _))| !stored.events.is_empty())
            .map(|(i, (_, m))| (i, m.name.clone()))
            .collect()
    }

    /// The name of macro `n`; `None` when the keyboard does not have it.
    pub(super) fn macro_name(&self, n: u8) -> Option<&str> {
        let n = usize::from(n);
        let stored = self.state.as_ref()?.macros.0.len();
        let m = self.edited.set.macros.get(n)?;
        (n < stored).then_some(m.name.as_str())
    }

    /// Writes the macros together with every profile's keys.
    fn send_macros(&mut self, macros: Macros, keys: Vec<KeyMap>) {
        if let Some(s) = &mut self.state {
            s.macros = macros.clone();
            s.keys = keys.clone();
            self.edited.sent = true;
            self.send(Command::Macros(macros, keys));
        }
    }

    /// A change finished. When macros were refused, the library goes back to
    /// what the keyboard has, or the positions would not match any more.
    pub(super) fn macros_done(&mut self, ok: bool) {
        self.edited.refused |= self.edited.sent && !ok;
        if self.in_flight > 0 {
            return;
        }
        self.edited.sent = false;
        if std::mem::take(&mut self.edited.refused)
            && let Some(s) = &self.state
        {
            self.edited = Edited::of(&s.macros);
        }
    }

    /// Writes `keys` over the active profile, adding `macros` to those on
    /// the keyboard. `keys` is given the position each of them ends up at.
    pub(super) fn add_macros(
        &mut self,
        macros: &[StoredMacro],
        keys: impl FnOnce(&State, &[u8]) -> KeyMap,
    ) -> Result<(), Event> {
        let Some(s) = &self.state else {
            return Ok(());
        };
        let had = s.macros.0.len();
        let mut all = s.macros.clone();
        // One that is already there is not written twice.
        let known = named(&all).0;
        let mut at = Vec::new();
        for m in macros {
            let place = known.iter().position(|k| k == m).unwrap_or_else(|| {
                all.0.push(m.clone());
                all.0.len() - 1
            });
            at.push(u8::try_from(place).unwrap_or(u8::MAX));
        }
        if all.bytes(s.macro_room).is_err() {
            return Err(Event::Error(no_room()));
        }
        let map = keys(s, &at);
        if all.0.len() == had {
            self.set_keymap(map);
            return Ok(());
        }
        let mut maps = s.keys.clone();
        maps[usize::from(s.profile)] = map;
        // Before the ones not written yet.
        let added = Edited::of(&Macros(all.0[had..].to_vec()));
        self.edited.times.resize(self.edited.set.macros.len(), 1);
        self.edited.set.macros.splice(had..had, added.set.macros);
        self.edited.times.splice(had..had, added.times);
        self.send_macros(all, maps);
        Ok(())
    }
}

impl Library for Ak33 {
    fn model(&self) -> device::Model {
        device::Model::Ak33Rgb
    }

    fn macros(&self) -> &MacroSet {
        &self.edited.set
    }

    fn macros_mut(&mut self) -> &mut MacroSet {
        &mut self.edited.set
    }

    fn users(&self, index: usize) -> Vec<String> {
        let Some(s) = &self.state else {
            return Vec::new();
        };
        let mut users = Vec::new();
        for (p, map) in s.keys.iter().enumerate() {
            for k in &KEYS {
                if map
                    .action(k, &s.default_keys)
                    .is_some_and(|a| matches!(a, Action::Macro(n) if usize::from(n) == index))
                {
                    users.push(format!(
                        "{} · {}",
                        tr!("Profilo {}", "Profile {}", p + 1),
                        crate::keymaps::usage_name(k.usage)
                    ));
                }
            }
        }
        // A macro not on the keyboard yet is not what such a key plays.
        if index >= s.macros.0.len() {
            users.clear();
        }
        users
    }

    fn delete(&mut self, index: usize) {
        if index >= self.edited.set.macros.len() {
            return;
        }
        self.edited.set.macros.remove(index);
        if index < self.edited.times.len() {
            self.edited.times.remove(index);
        }
        if let Some(s) = &self.state
            && index < s.macros.0.len()
        {
            // Named first: a nameless one is called after its position.
            let mut macros = named(&s.macros);
            macros.0.remove(index);
            let keys = without(&s.keys, &s.default_keys, index);
            self.send_macros(macros, keys);
        }
    }

    fn capacity(&self) -> usize {
        MACROS_MAX
    }

    fn pending(&self) -> bool {
        self.state.as_ref().is_some_and(|s| {
            let wanted = self.edited.wanted().bytes(s.macro_room);
            wanted.is_err()
                || wanted != s.macros.bytes(s.macro_room)
                    && wanted != named(&s.macros).bytes(s.macro_room)
        })
    }

    fn busy(&self) -> bool {
        Ak33::busy(self)
    }

    fn blocked(&self, snapshot: Option<&Snapshot>) -> Option<String> {
        if let Some(s) = &self.state
            && self.edited.wanted().bytes(s.macro_room).is_err()
        {
            return Some(no_room());
        }
        Ak33::blocked(self, snapshot)
    }

    fn apply(&mut self, _snapshot: Option<&Snapshot>) -> Option<macro_page::Event> {
        let keys = self.state.as_ref()?.keys.clone();
        let wanted = self.edited.wanted();
        // Shown as the keyboard keeps them: pauses in tens of milliseconds.
        for (m, w) in self.edited.set.macros.iter_mut().zip(&wanted.0) {
            m.events.clone_from(&w.events);
        }
        self.send_macros(wanted, keys);
        None
    }

    fn times(&mut self, index: usize) -> Option<&mut u8> {
        let n = self.edited.set.macros.len();
        self.edited.times.resize(n, 1);
        self.edited.times.get_mut(index)
    }

    fn pauses(&self) -> std::ops::RangeInclusive<u16> {
        0..=MACRO_PAUSE_MAX
    }

    fn loose_pauses(&self) -> bool {
        false
    }

    fn note(&self) -> Option<String> {
        let s = self.state.as_ref()?;
        let wanted = self.edited.wanted();
        (wanted.bytes(s.macro_room).is_ok() && !wanted.names_fit(s.macro_room)).then(|| {
            tr(
                "Memoria quasi piena: i nomi non vengono salvati sulla periferica.",
                "Memory almost full: the names are not saved on the device.",
            )
            .into()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::share::tests::{put, state};
    use super::*;
    use eframe::egui;
    use protocol::ak33::key;
    use protocol::ops::MacroEvent;

    pub fn a_macro(name: &str, usage: u8) -> StoredMacro {
        StoredMacro {
            name: name.into(),
            times: 1,
            events: vec![
                MacroEvent::KeyDown {
                    usage,
                    delay_ms: 30,
                },
                MacroEvent::KeyUp {
                    usage,
                    delay_ms: 30,
                },
            ],
        }
    }

    /// A keyboard with macros a, b and c, C playing the third.
    fn keyboard() -> Ak33 {
        let mut s = state();
        s.macros = Macros(vec![a_macro("a", 4), a_macro("", 5), a_macro("c", 6)]);
        put(&mut s, "C", Action::Macro(2));
        let mut kb = Ak33::new(&egui::Context::default());
        kb.edited = Edited::of(&s.macros);
        kb.state = Some(s);
        kb
    }

    fn plays(kb: &Ak33, id: &str) -> Option<Action> {
        let s = kb.state.as_ref().unwrap();
        s.keymap().action(key(id).unwrap(), &s.default_keys)
    }

    #[test]
    fn deleting_a_macro_moves_the_keys() {
        let mut kb = keyboard();
        Library::delete(&mut kb, 0);
        assert_eq!(plays(&kb, "C"), Some(Action::Macro(1)));
        assert_eq!(kb.macro_name(1), Some("c"));
        assert!(!kb.pending());
        Library::delete(&mut kb, 1);
        assert_eq!(plays(&kb, "C"), Some(Action::Key(6)));
        assert_eq!(kb.state.as_ref().unwrap().macros.0.len(), 1);
    }

    #[test]
    fn deleting_leaves_other_edits_waiting() {
        let mut kb = keyboard();
        assert!(!kb.pending(), "a missing name is no edit");
        kb.macros_mut().macros.push(Macro {
            name: "nuova".into(),
            events: vec![],
        });
        assert!(kb.pending());
        assert_eq!(kb.macro_name(3), None, "not on the keyboard yet");
        assert_eq!(kb.playable().len(), 3);
        Library::delete(&mut kb, 0);
        assert!(kb.pending());
        assert_eq!(kb.state.as_ref().unwrap().macros.0.len(), 2);
        kb.apply(None);
        assert!(!kb.pending());
        assert_eq!(kb.playable().len(), 2, "an empty macro is not offered");
    }

    #[test]
    fn a_refused_write_goes_back_to_the_keyboard_s_macros() {
        let mut kb = keyboard();
        let before = kb.state.clone();
        Library::delete(&mut kb, 0);
        kb.state = before;
        kb.macros_done(false);
        assert_eq!(kb.macros().macros.len(), 3);
        assert!(!kb.pending());
    }

    #[test]
    fn what_does_not_fit_is_not_sent() {
        let mut kb = keyboard();
        kb.state.as_mut().unwrap().macro_room = 64;
        kb.macros_mut().macros[0].events = vec![
            MacroEvent::KeyDown {
                usage: 4,
                delay_ms: 0
            };
            99
        ];
        assert!(kb.pending());
        assert_eq!(Library::blocked(&kb, None), Some(no_room()));
        let r = kb.add_macros(&[a_macro("d", 7)], |s, _| s.keymap().clone());
        assert!(r.is_err());
    }

    #[test]
    fn added_macros_come_before_the_unwritten_ones() {
        let mut kb = keyboard();
        kb.macros_mut().macros.push(Macro::default());
        let mut places = Vec::new();
        let r = kb.add_macros(&[a_macro("c", 6), a_macro("d", 7)], |s, at| {
            places = at.to_vec();
            s.keymap().clone()
        });
        assert!(r.is_ok());
        assert_eq!(places, [2, 3], "the one already there is not repeated");
        assert_eq!(kb.macro_name(3), Some("d"));
        assert_eq!(kb.macros().macros.len(), 5);
    }
}
