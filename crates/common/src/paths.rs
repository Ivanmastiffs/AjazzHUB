//! Filesystem locations used by Cygnus.

use crate::APP_ID;
use directories::ProjectDirs;
use std::path::{Path, PathBuf};

/// Directories owned by the application.
///
/// On Windows, settings live under `%APPDATA%\Cygnus` (they roam with the
/// user profile) and logs and window state under `%LOCALAPPDATA%\Cygnus`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
}

impl AppPaths {
    /// Standard per-user locations, or `None` if the user profile cannot be
    /// resolved.
    pub fn standard() -> Option<Self> {
        let dirs = ProjectDirs::from("", "", APP_ID)?;
        let local = dirs.data_local_dir().to_path_buf();
        Some(Self {
            config_dir: dirs.config_dir().to_path_buf(),
            log_dir: local.join("logs"),
            data_dir: local,
        })
    }

    /// All locations below one root folder (portable mode and tests).
    pub fn under(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
            log_dir: root.join("logs"),
        }
    }

    /// The settings file.
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }

    /// Keymaps and macros last applied to the keyboard.
    pub fn keys_file(&self) -> PathBuf {
        self.config_dir.join("keys.json")
    }

    /// The mouse's macro library and the slots it was written to.
    pub fn mouse_file(&self) -> PathBuf {
        self.config_dir.join("mouse.json")
    }

    /// What the buttons of the MX Vertical do.
    pub fn mx_vertical_file(&self) -> PathBuf {
        self.config_dir.join("mx-vertical.json")
    }

    /// Settings of the GoXLR Mini; there once it is used from the app.
    pub fn goxlr_file(&self) -> PathBuf {
        self.config_dir.join("goxlr.json")
    }

    /// The profiles of the GoXLR Mini: mixer and microphone.
    pub fn goxlr_profiles_file(&self) -> PathBuf {
        self.config_dir.join("goxlr-profiles.json")
    }

    /// Profiles and keys of the Stream Deck; there once it is connected.
    pub fn streamdeck_file(&self) -> PathBuf {
        self.config_dir.join("streamdeck.json")
    }

    /// The pictures of the keys of the Stream Deck.
    pub fn streamdeck_images_dir(&self) -> PathBuf {
        self.config_dir.join("streamdeck-images")
    }

    /// The plugins of the Stream Deck, one folder each: too large to roam.
    pub fn streamdeck_plugins_dir(&self) -> PathBuf {
        self.data_dir.join("streamdeck-plugins")
    }

    /// What the pages of those plugins save, kept by the browser.
    pub fn streamdeck_browser_dir(&self) -> PathBuf {
        self.data_dir.join("streamdeck-browser")
    }

    /// Light profiles (one JSON file each); they roam with the settings.
    pub fn profiles_dir(&self) -> PathBuf {
        self.config_dir.join("profiles")
    }

    /// Window size and position saved by the UI toolkit.
    pub fn window_state_file(&self) -> PathBuf {
        self.data_dir.join("window.ron")
    }

    /// Original GIF and image files used with the TFT display.
    pub fn display_media_dir(&self) -> PathBuf {
        self.data_dir.join("display")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_paths_are_named_after_the_app() {
        let paths = AppPaths::standard().expect("user profile should resolve in tests");
        for dir in [&paths.config_dir, &paths.data_dir, &paths.log_dir] {
            assert!(
                dir.components().any(|c| c.as_os_str() == APP_ID),
                "{} should contain {APP_ID}",
                dir.display()
            );
        }
        assert!(paths.log_dir.starts_with(&paths.data_dir));
    }

    #[test]
    fn rooted_paths_stay_under_root() {
        let paths = AppPaths::under("root");
        assert_eq!(paths.config_file(), Path::new("root/config/config.json"));
        assert_eq!(paths.window_state_file(), Path::new("root/data/window.ron"));
        assert_eq!(paths.log_dir, Path::new("root/logs"));
        assert_eq!(paths.display_media_dir(), Path::new("root/data/display"));
    }
}
