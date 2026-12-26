//! Direct link to the TC-Helicon GoXLR Mini, without GoXLR Utility.
//!
//! The board is reached through TC-Helicon's own Windows driver, which has
//! to be installed. The protocol is the one of GoXLR Utility 1.2.4 (crate
//! `goxlr-usb`, MIT, Copyright (c) 2022 - 2024 Craig McLure, Nathan Adams;
//! its licence is in `LICENSE-GOXLR-UTILITY`).
//!
//! - `protocol` — packets, no I/O;
//! - `mixer`    — what the board should do, and the rules of its buttons;
//! - `mic`      — settings of the microphone;
//! - `lights`   — colours and animations;
//! - `show`     — the animations, played from here;
//! - `driver`   — the driver's library;
//! - `programs` — the other programs that drive the board;
//! - `session`  — one open board: requests, buttons and faders.
//!
//! The firmware update commands are left out on purpose: they are not in
//! [`protocol::Command`], so nothing here can send them.

pub mod lights;
pub mod mic;
pub mod mixer;
pub mod protocol;
pub mod show;

#[cfg(windows)]
mod driver;
#[cfg(windows)]
mod programs;
#[cfg(windows)]
mod session;

#[cfg(windows)]
pub use driver::{Found, Version, find, has_driver};
#[cfg(windows)]
pub use programs::{Program, other_program};
#[cfg(windows)]
pub use session::Session;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the GoXLR driver is not installed")]
    NoDriver,
    #[error("the GoXLR driver has no function {0}")]
    MissingFunction(&'static str),
    #[error("no GoXLR Mini connected")]
    NoDevice,
    #[error("GoXLR driver: {0}")]
    Driver(String),
    #[error("the GoXLR did not answer in time")]
    Timeout,
    #[error("unexpected answer from the GoXLR: {0}")]
    BadAnswer(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;
