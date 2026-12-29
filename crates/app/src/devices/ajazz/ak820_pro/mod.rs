//! The AK820 Pro keyboard: what no other device has. Its other pages are
//! the shared ones (`crate::configurator`, `crate::lighting`, `crate::keymaps`).
//!
//! - `photo`        — its photo and where each key is on it;
//! - `display`      — the TFT display; `pixel_editor` draws a picture for it;
//! - `clock_sync`   — the PC's time, sent to the keyboard.

pub mod clock_sync;
pub mod display;
pub mod photo;
mod pixel_editor;
