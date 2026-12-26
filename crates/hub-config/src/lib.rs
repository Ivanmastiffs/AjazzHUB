//! Persistent application settings for AJAZZ HUB.
//!
//! Settings are stored as versioned JSON. Missing fields fall back to their
//! defaults and unknown fields are ignored, so older and newer builds can
//! share one file. Writes are atomic: data goes to a temporary file in the
//! same directory, which then replaces the previous file.

pub mod keys;
pub mod mouse;
pub mod profiles;

pub use keys::{AppliedKeys, KeyStore, KeysError};
pub use mouse::{MouseMacros, MouseStore, WrittenMacro};
pub use profiles::{DisplayFit, DisplayPicture, Lighting, Profile, ProfileError, ProfileStore};

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Schema version written by this build.
pub const CONFIG_VERSION: u32 = 1;

/// Colour theme of the user interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Default: follow the Windows light/dark setting.
    #[default]
    System,
    Light,
    Dark,
    /// Dark with true black surfaces, for OLED screens.
    Oled,
}

/// Language of the user interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Italian,
    #[default]
    English,
}

/// What closing the main window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseAction {
    /// Default: the window hides to the notification area and AJAZZ HUB keeps
    /// running (clock sync, real-time lighting, battery alerts).
    #[default]
    Tray,
    Quit,
}

/// Verbosity of the log file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    /// All levels, from least to most verbose.
    pub const ALL: [LogLevel; 5] = [
        LogLevel::Error,
        LogLevel::Warn,
        LogLevel::Info,
        LogLevel::Debug,
        LogLevel::Trace,
    ];

    /// Directive understood by `tracing_subscriber::EnvFilter`.
    pub fn as_filter(self) -> &'static str {
        match self {
            LogLevel::Error => "error",
            LogLevel::Warn => "warn",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
            LogLevel::Trace => "trace",
        }
    }
}

/// User-editable application settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Schema version of the file this value was read from or will be written as.
    pub version: u32,
    pub theme: Theme,
    pub language: Language,
    /// What closing the main window does.
    pub on_close: CloseAction,
    /// Minimising the window hides it to the notification area.
    pub minimize_to_tray: bool,
    /// Started with Windows, AJAZZ HUB opens in the notification area only.
    pub start_minimized: bool,
    /// Start with Windows is on by default: set once, at the first start,
    /// then left to the user (the value itself lives in the registry).
    pub autostart_default_applied: bool,
    /// Log verbosity; applied at the next start.
    pub log_level: LogLevel,
    /// Windows notification when a device battery is low (20 %, then 10 %).
    pub battery_notifications: bool,
    /// Look for new versions of AJAZZ HUB and of the devices' firmware at every start.
    pub check_updates: bool,
    /// Firmware already announced, by device name: each is announced once.
    pub announced_versions: std::collections::BTreeMap<String, String>,
    /// Page transitions, slides and fades. Off = every change is immediate.
    pub animations: bool,
    /// Last lighting AJAZZ HUB applied successfully (the keyboard cannot be read back).
    pub applied_lighting: Option<Lighting>,
    /// Last sleep timer AJAZZ HUB applied successfully.
    pub applied_sleep: Option<hub_protocol::ops::SleepTimer>,
    /// Last key response level (1..=5) AJAZZ HUB applied successfully.
    pub applied_response: Option<u8>,
    /// Profile last applied in full; None once something is changed by hand.
    pub active_profile: Option<String>,
    /// Colour picked for each model (model name to colour id); the
    /// devices do not report it.
    pub device_colors: std::collections::BTreeMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            theme: Theme::default(),
            language: Language::default(),
            on_close: CloseAction::default(),
            minimize_to_tray: false,
            start_minimized: true,
            autostart_default_applied: false,
            log_level: LogLevel::default(),
            battery_notifications: true,
            check_updates: true,
            announced_versions: Default::default(),
            animations: true,
            applied_lighting: None,
            applied_sleep: None,
            applied_response: None,
            active_profile: None,
            device_colors: Default::default(),
        }
    }
}

/// Errors raised while loading or saving the configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid configuration file {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "configuration file {path} has schema version {found}, newer than the supported version {CONFIG_VERSION}"
    )]
    UnsupportedVersion { path: PathBuf, found: u32 },
}

/// Outcome of [`ConfigStore::load_or_default`].
#[derive(Debug)]
pub struct Loaded {
    pub config: AppConfig,
    /// Set when the file existed but could not be used; defaults were returned instead.
    pub problem: Option<ConfigError>,
    /// Where an unreadable file was moved so that it is not overwritten.
    pub quarantined: Option<PathBuf>,
}

/// Reads and writes [`AppConfig`] at a fixed path.
#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads the configuration. A missing file yields the defaults.
    pub fn load(&self) -> Result<AppConfig, ConfigError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(AppConfig::default()),
            Err(source) => {
                return Err(ConfigError::Io {
                    path: self.path.clone(),
                    source,
                });
            }
        };
        let config: AppConfig =
            serde_json::from_str(&text).map_err(|source| ConfigError::Parse {
                path: self.path.clone(),
                source,
            })?;
        if config.version > CONFIG_VERSION {
            return Err(ConfigError::UnsupportedVersion {
                path: self.path.clone(),
                found: config.version,
            });
        }
        Ok(AppConfig {
            version: CONFIG_VERSION,
            ..config
        })
    }

    /// Loads the configuration and never fails.
    ///
    /// If the file is unreadable or malformed it is renamed to `<name>.invalid`
    /// (so a later save cannot destroy it) and the defaults are returned. A file
    /// written by a newer build is left untouched.
    pub fn load_or_default(&self) -> Loaded {
        match self.load() {
            Ok(config) => Loaded {
                config,
                problem: None,
                quarantined: None,
            },
            Err(problem) => {
                let quarantined = match &problem {
                    ConfigError::Parse { .. } => {
                        let target = self.path.with_extension("json.invalid");
                        fs::rename(&self.path, &target).ok().map(|()| target)
                    }
                    _ => None,
                };
                Loaded {
                    config: AppConfig::default(),
                    problem: Some(problem),
                    quarantined,
                }
            }
        }
    }

    /// Writes the configuration atomically, creating the directory if needed.
    pub fn save(&self, config: &AppConfig) -> Result<(), ConfigError> {
        let io_err = |source| ConfigError::Io {
            path: self.path.clone(),
            source,
        };
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(io_err)?;
        }
        let to_write = AppConfig {
            version: CONFIG_VERSION,
            ..config.clone()
        };
        let json =
            serde_json::to_string_pretty(&to_write).map_err(|source| ConfigError::Parse {
                path: self.path.clone(),
                source,
            })?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(io_err)?;
        fs::rename(&tmp, &self.path).map_err(io_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, ConfigStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("sub").join("config.json"));
        (dir, store)
    }

    #[test]
    fn missing_file_gives_defaults() {
        let (_dir, store) = store();
        assert_eq!(store.load().unwrap(), AppConfig::default());
    }

    #[test]
    fn save_then_load_round_trips() {
        let (_dir, store) = store();
        let config = AppConfig {
            theme: Theme::Dark,
            on_close: CloseAction::Quit,
            language: Language::English,
            log_level: LogLevel::Debug,
            ..AppConfig::default()
        };
        store.save(&config).unwrap();
        assert_eq!(store.load().unwrap(), config);
        assert!(!store.path().with_extension("json.tmp").exists());
    }

    #[test]
    fn save_replaces_existing_file() {
        let (_dir, store) = store();
        store.save(&AppConfig::default()).unwrap();
        let dark = AppConfig {
            theme: Theme::Dark,
            ..AppConfig::default()
        };
        store.save(&dark).unwrap();
        assert_eq!(store.load().unwrap().theme, Theme::Dark);
    }

    #[test]
    fn missing_fields_use_defaults_and_unknown_fields_are_ignored() {
        let (_dir, store) = store();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(store.path(), r#"{ "theme": "light", "future_option": 42 }"#).unwrap();
        let config = store.load().unwrap();
        assert_eq!(config.theme, Theme::Light);
        assert_eq!(config.log_level, LogLevel::Info);
        assert_eq!(config.version, CONFIG_VERSION);
    }

    #[test]
    fn newer_schema_is_rejected_and_left_in_place() {
        let (_dir, store) = store();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(store.path(), r#"{ "version": 99 }"#).unwrap();
        assert!(matches!(
            store.load(),
            Err(ConfigError::UnsupportedVersion { found: 99, .. })
        ));
        let loaded = store.load_or_default();
        assert!(loaded.problem.is_some());
        assert!(loaded.quarantined.is_none());
        assert!(store.path().exists());
    }

    #[test]
    fn malformed_file_is_quarantined() {
        let (_dir, store) = store();
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(store.path(), "{ not json").unwrap();
        let loaded = store.load_or_default();
        assert_eq!(loaded.config, AppConfig::default());
        assert!(matches!(loaded.problem, Some(ConfigError::Parse { .. })));
        let moved = loaded.quarantined.expect("file should be moved aside");
        assert_eq!(fs::read_to_string(moved).unwrap(), "{ not json");
        assert!(!store.path().exists());
    }

    #[test]
    fn log_levels_map_to_filter_directives() {
        let names: Vec<_> = LogLevel::ALL.iter().map(|l| l.as_filter()).collect();
        assert_eq!(names, ["error", "warn", "info", "debug", "trace"]);
    }
}
