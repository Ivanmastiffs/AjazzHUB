//! Application core for Cygnus: identity, filesystem locations and logging.
//!
//! This crate has no knowledge of devices or of the user interface.

pub mod logging;
pub mod paths;

pub use paths::AppPaths;

/// Display name of the application.
pub const APP_NAME: &str = "Cygnus";
/// Identifier used for folders, the single-instance lock and similar system names.
pub const APP_ID: &str = "Cygnus";
/// The same from when the app was called AJAZZ HUB (up to 1.0.9): what is
/// found under it is moved to [`APP_ID`].
pub const OLD_APP_ID: &str = "AjazzHub";
/// Version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// License of the Cygnus source code.
pub const LICENSE: &str = "MIT OR Apache-2.0";
