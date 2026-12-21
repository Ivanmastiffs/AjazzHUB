//! Keymaps and macros last applied to the keyboard.
//!
//! The keyboard cannot report its keymap or macros, and every write replaces a
//! whole layer (or the whole macro table). This file is the only record of what
//! the keyboard holds, so a new write can start from it instead of wiping the
//! user's earlier changes. AJAZZ HUB and `hub-probe` update it after every
//! successful write. Writes made by other programs (the original AJAZZ app) are
//! not seen.

use hub_protocol::ops::{Keymap, Layer, MacroSet};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AppliedKeys {
    #[serde(default)]
    pub base: Keymap,
    #[serde(default)]
    pub fn_layer: Keymap,
    #[serde(default)]
    pub macros: MacroSet,
}

impl AppliedKeys {
    pub fn layer(&self, layer: Layer) -> &Keymap {
        match layer {
            Layer::Base => &self.base,
            Layer::Fn => &self.fn_layer,
        }
    }

    pub fn layer_mut(&mut self, layer: Layer) -> &mut Keymap {
        match layer {
            Layer::Base => &mut self.base,
            Layer::Fn => &mut self.fn_layer,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum KeysError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    Format {
        path: PathBuf,
        source: serde_json::Error,
    },
}

#[derive(Debug, Clone)]
pub struct KeyStore {
    path: PathBuf,
}

impl KeyStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The saved state; an empty state if the file does not exist yet.
    pub fn load(&self) -> Result<AppliedKeys, KeysError> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(AppliedKeys::default()),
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

    pub fn save(&self, keys: &AppliedKeys) -> Result<(), KeysError> {
        let io = |source| KeysError::Io {
            path: self.path.clone(),
            source,
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let text = serde_json::to_string_pretty(keys).map_err(|source| KeysError::Format {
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
    use hub_protocol::ops::KeyAction;

    #[test]
    fn missing_file_is_empty_state() {
        let dir = tempfile::tempdir().unwrap();
        let store = KeyStore::new(dir.path().join("keys.json"));
        assert_eq!(store.load().unwrap(), AppliedKeys::default());
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = KeyStore::new(dir.path().join("sub").join("keys.json"));
        let mut keys = AppliedKeys::default();
        keys.base.keys.insert(
            "Home".into(),
            KeyAction::Key {
                modifiers: 0,
                usage: 0x46,
            },
        );
        store.save(&keys).unwrap();
        assert_eq!(store.load().unwrap(), keys);
    }
}
