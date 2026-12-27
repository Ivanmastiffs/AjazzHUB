//! Filesystem locations used by Cygnus.

use crate::{APP_ID, OLD_APP_ID};
use directories::ProjectDirs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
    /// resolved. A folder still under the app's old name is used where it is,
    /// until [`adopt_old_folders`] moves it.
    pub fn standard() -> Option<Self> {
        let new = Self::named(APP_ID)?;
        let old = Self::named(OLD_APP_ID)?;
        Some(Self {
            config_dir: in_use(old.config_dir, new.config_dir),
            log_dir: in_use(old.log_dir, new.log_dir),
            data_dir: in_use(old.data_dir, new.data_dir),
        })
    }

    fn named(id: &str) -> Option<Self> {
        let dirs = ProjectDirs::from("", "", id)?;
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

/// The app's own folder that holds `path`: `...\\Cygnus` for `...\\Cygnus\\data`.
fn app_folder(path: &Path) -> Option<&Path> {
    path.ancestors().find(|p| {
        p.file_name()
            .is_some_and(|n| n == APP_ID || n == OLD_APP_ID)
    })
}

/// `old` while only its app folder is there, else `new`.
fn in_use(old: PathBuf, new: PathBuf) -> PathBuf {
    let there = |p: &Path| app_folder(p).is_some_and(Path::exists);
    if there(&old) && !there(&new) {
        old
    } else {
        new
    }
}

/// Moves the settings and data kept under the app's old name to the new one,
/// trying for `patience`: a program just closed may still hold a file. What
/// cannot be moved stays in use where it is. No copy of the app may be running.
pub fn adopt_old_folders(patience: Duration) {
    let (Some(old), Some(new)) = (AppPaths::named(OLD_APP_ID), AppPaths::named(APP_ID)) else {
        return;
    };
    for (from, to) in [
        (&old.config_dir, &new.config_dir),
        (&old.data_dir, &new.data_dir),
    ] {
        if let (Some(from), Some(to)) = (app_folder(from), app_folder(to)) {
            adopt(from, to, patience);
        }
    }
    rename_logs(&new.log_dir);
}

fn adopt(old: &Path, new: &Path, patience: Duration) -> bool {
    if !old.is_dir() {
        return false;
    }
    // Only an empty folder is removed.
    let _ = std::fs::remove_dir(new);
    if new.exists() {
        return false;
    }
    let start = Instant::now();
    loop {
        if std::fs::rename(old, new).is_ok() {
            return true;
        }
        if start.elapsed() >= patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Logs take the new name too, so the oldest are removed as usual.
fn rename_logs(dir: &Path) {
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = file.file_name();
        if let Some(rest) = name.to_str().and_then(|n| n.strip_prefix("ajazz-hub.")) {
            let _ = std::fs::rename(file.path(), dir.join(format!("cygnus.{rest}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_with_the_old_name_are_used_then_moved_whole() {
        let root = std::env::temp_dir().join(format!("cygnus-paths-{}", std::process::id()));
        let (old, new) = (root.join(OLD_APP_ID), root.join(APP_ID));
        let used = || in_use(old.join("data"), new.join("data"));
        assert_eq!(used(), new.join("data"), "a new user");
        std::fs::create_dir_all(old.join("data/logs")).unwrap();
        std::fs::write(old.join("data/config.json"), "mine").unwrap();
        std::fs::write(old.join("data/logs/ajazz-hub.2026-12-27.log"), "").unwrap();
        assert_eq!(used(), old.join("data"));

        // A file in use: nothing is moved and nothing is lost.
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(old.join("data/config.json"))
                .unwrap();
            assert!(!adopt(&old, &new, Duration::ZERO));
            assert_eq!(used(), old.join("data"));
        }

        std::fs::create_dir(&new).unwrap();
        assert!(adopt(&old, &new, Duration::ZERO), "an empty one gives way");
        rename_logs(&new.join("data/logs"));
        assert_eq!(used(), new.join("data"));
        assert_eq!(
            std::fs::read(new.join("data/config.json")).unwrap(),
            b"mine"
        );
        assert!(new.join("data/logs/cygnus.2026-12-27.log").exists());

        // Never over the folder in use.
        std::fs::create_dir(&old).unwrap();
        assert!(!adopt(&old, &new, Duration::ZERO));
        assert_eq!(
            std::fs::read(new.join("data/config.json")).unwrap(),
            b"mine"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn standard_paths_are_named_after_the_app() {
        let paths = AppPaths::named(APP_ID).expect("user profile should resolve in tests");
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
