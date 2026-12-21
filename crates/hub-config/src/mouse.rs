//! The mouse's macro library.
//!
//! The AJ179 PRO stores macros by slot and cannot read them back, so the
//! library (names and steps) lives here, with the slot each macro uses on
//! the mouse and what was last written to each slot.

use crate::keys::KeysError;
use hub_protocol::ops::{MacroEvent, MacroSet};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What a mouse slot holds, as last written by AJAZZ HUB.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenMacro {
    pub slot: u8,
    pub repeat: u16,
    pub events: Vec<MacroEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MouseMacros {
    #[serde(default)]
    pub macros: MacroSet,
    /// Mouse slot of each macro, in the order of `macros`.
    #[serde(default)]
    pub slots: Vec<u8>,
    #[serde(default)]
    pub written: Vec<WrittenMacro>,
    /// Names the user gave the onboard profiles, by index; empty or
    /// missing means "Profilo N".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profile_names: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct MouseStore {
    path: PathBuf,
}

impl MouseStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The saved library; an empty one if the file does not exist yet.
    pub fn load(&self) -> Result<MouseMacros, KeysError> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(MouseMacros::default());
            }
            Err(source) => {
                return Err(KeysError::Io {
                    path: self.path.clone(),
                    source,
                });
            }
        };
        serde_json::from_str(&text).map_err(|source| KeysError::Format {
            path: self.path.clone(),
            source,
        })
    }

    pub fn save(&self, library: &MouseMacros) -> Result<(), KeysError> {
        let io = |source| KeysError::Io {
            path: self.path.clone(),
            source,
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let text = serde_json::to_string_pretty(library).map_err(|source| KeysError::Format {
            path: self.path.clone(),
            source,
        })?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(io)?;
        std::fs::rename(&tmp, &self.path).map_err(io)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_protocol::ops::Macro;

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = MouseStore::new(dir.path().join("mouse.json"));
        assert_eq!(store.load().unwrap(), MouseMacros::default());
        let mut lib = MouseMacros::default();
        lib.macros.macros.push(Macro {
            name: "A".into(),
            events: vec![MacroEvent::KeyDown {
                usage: 4,
                delay_ms: 30,
            }],
        });
        lib.slots.push(3);
        lib.written.push(WrittenMacro {
            slot: 3,
            repeat: 2,
            events: lib.macros.macros[0].events.clone(),
        });
        store.save(&lib).unwrap();
        assert_eq!(store.load().unwrap(), lib);
    }
}
