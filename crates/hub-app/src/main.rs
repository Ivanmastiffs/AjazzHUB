//! Cygnus desktop application entry point.
//!
//! Window, settings, logging, single instance, notification-area icon,
//! read-only device detection, and the "Configuratore" and "Luci" pages.
//! Their Apply / Send buttons are the only writes to a peripheral, allowed by a
//! setting that is off by default and checked again by `hub_device::write`.

// Release builds are GUI-only (no console window); debug builds keep the console for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod activation;
mod ak33;
mod app;
mod audio;
mod autostart;
mod battery;
mod brand;
mod clock_sync;
mod configurator;
mod device_settings;
mod devices;
mod display;
mod effect_preview;
mod goxlr;
mod headset;
mod http;
mod keymaps;
mod launcher;
mod lighting;
mod live;
mod macro_page;
mod mouse;
mod pixel_editor;
mod profiles_page;
mod screen;
mod share;
mod streamdeck;
mod theme;
mod tilt;
mod tray;
mod ui_kit;
mod updates;
mod veil;
mod virtual_keyboard;

use anyhow::{Context as _, Result};
use hub_config::ConfigStore;
use hub_core::{APP_ID, APP_NAME, AppPaths, OLD_APP_ID, VERSION};
use single_instance::SingleInstance;

fn main() -> Result<()> {
    // Held against a version from when the app was called AJAZZ HUB: the two
    // must not drive the devices together. Its folders are moved before
    // anything is read; not by a development build, which would take them
    // away from the installed app.
    let old_instance = SingleInstance::new(&format!("{OLD_APP_ID}-single-instance"))
        .context("cannot create the single-instance lock")?;
    if old_instance.is_single() && !cfg!(debug_assertions) {
        hub_core::paths::adopt_old_folders(std::time::Duration::from_secs(5));
    }
    let paths = AppPaths::standard().context("cannot resolve the user profile folders")?;
    let store = ConfigStore::new(paths.config_file());
    let loaded = store.load_or_default();

    let _log_guard = hub_core::logging::init(&paths.log_dir, loaded.config.log_level.as_filter())
        .context("cannot initialise logging")?;
    tracing::info!(version = VERSION, "{APP_NAME} starting");
    if let Some(problem) = &loaded.problem {
        tracing::warn!(%problem, quarantined = ?loaded.quarantined, "using default settings");
    }

    // Before the lock: read by this copy, or by the one already open.
    streamdeck::leave(&paths.data_dir, std::env::args().skip(1));
    // Session-local named mutex: one running copy per Windows user session.
    let instance = SingleInstance::new(&format!("{APP_ID}-single-instance"))
        .context("cannot create the single-instance lock")?;
    if !instance.is_single() {
        tracing::info!("another instance is already running; showing it");
        activation::signal_running(APP_ID);
        return Ok(());
    }
    if !old_instance.is_single() {
        tracing::info!("a version with the old name is running; showing it");
        activation::signal_running(OLD_APP_ID);
        return Ok(());
    }

    let result = app::run(paths, store, loaded);
    match &result {
        Ok(()) => tracing::info!("{APP_NAME} closed"),
        Err(e) => tracing::error!(error = %e, "{APP_NAME} terminated with an error"),
    }
    drop(instance);
    drop(old_instance);
    result
}
