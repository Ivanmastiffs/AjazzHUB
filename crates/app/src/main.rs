//! Cygnus desktop application entry point.
//!
//! Window, settings, logging, single instance, notification-area icon,
//! read-only device detection, and the "Configuratore" and "Luci" pages.
//! Their Apply / Send buttons are the only writes to a peripheral, allowed by a
//! setting that is off by default and checked again by `device::write`.

// Release builds are GUI-only (no console window); debug builds keep the console for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod activation;
mod app;
mod audio;
mod autostart;
mod battery;
mod brand;
mod configurator;
mod device_settings;
mod devices;
mod effect_preview;
mod http;
mod keymaps;
mod launcher;
mod lighting;
mod live;
mod logo;
mod macro_page;
mod profiles_page;
mod requests;
mod screen;
mod share;
mod theme;
mod tilt;
mod tray;
mod ui_kit;
mod updates;
mod veil;
mod virtual_keyboard;

use anyhow::{Context as _, Result};
use common::{APP_ID, APP_NAME, AppPaths, VERSION};
use config::ConfigStore;
use single_instance::SingleInstance;

/// Where everything is kept. Development builds accept `CYGNUS_HOME`, a
/// folder to use instead: UI checks leave the user's settings alone.
fn paths() -> Option<AppPaths> {
    match std::env::var_os("CYGNUS_HOME") {
        Some(home) if cfg!(debug_assertions) => Some(AppPaths::under(home)),
        _ => AppPaths::standard(),
    }
}

fn main() -> Result<()> {
    let paths = paths().context("cannot resolve the user profile folders")?;
    let store = ConfigStore::new(paths.config_file());
    let loaded = store.load_or_default();

    let _log_guard = common::logging::init(&paths.log_dir, loaded.config.log_level.as_filter())
        .context("cannot initialise logging")?;
    tracing::info!(version = VERSION, "{APP_NAME} starting");
    if let Some(problem) = &loaded.problem {
        tracing::warn!(%problem, quarantined = ?loaded.quarantined, "using default settings");
    }

    // Before the lock: read by this copy, or by the one already open.
    devices::elgato::stream_deck::leave(&paths.data_dir, std::env::args().skip(1));
    // Session-local named mutex: one running copy per Windows user session.
    let instance = SingleInstance::new(&format!("{APP_ID}-single-instance"))
        .context("cannot create the single-instance lock")?;
    if !instance.is_single() {
        tracing::info!("another instance is already running; showing it");
        activation::signal_running();
        return Ok(());
    }
    let result = app::run(paths, store, loaded);
    match &result {
        Ok(()) => tracing::info!("{APP_NAME} closed"),
        Err(e) => tracing::error!(error = %e, "{APP_NAME} terminated with an error"),
    }
    drop(instance);
    result
}
