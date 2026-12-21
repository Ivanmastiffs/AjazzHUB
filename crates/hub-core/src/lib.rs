//! Application core for AJAZZ HUB: identity, filesystem locations and logging.
//!
//! This crate has no knowledge of devices or of the user interface.

pub mod logging;
pub mod paths;

pub use paths::AppPaths;

/// Display name of the application.
pub const APP_NAME: &str = "AJAZZ HUB";
/// Identifier used for folders, the single-instance lock and similar system names.
pub const APP_ID: &str = "AjazzHub";
/// Version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// License of the AJAZZ HUB source code.
pub const LICENSE: &str = "MIT OR Apache-2.0";
