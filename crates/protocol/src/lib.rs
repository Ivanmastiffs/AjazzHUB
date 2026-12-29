//! AK820 Pro protocol engine, without I/O.
//!
//! - [`frame`]: 64-byte feature payloads and acknowledgements (family B, `0xFF13`).
//! - [`catalog`]: every command Cygnus knows, with how well it is verified.
//! - [`transport`]: the [`Transport`] trait plus [`MockTransport`] (tests) and
//!   [`RecordingTransport`] (dry run: records bytes, sends nothing).
//! - [`session`]: START → command → data → COMMIT → FINISH, FINISH guaranteed.
//! - [`ops`]: high-level operations (lighting, per-key RGB, clock, sleep,
//!   keymap, macros, TFT) and their encoders.
//! - [`layout`]: ANSI key table (firmware LED index, HID usage, position).
//! - [`dongle`]: 2.4 GHz frame draft (never sendable: protocol unverified).
//! - [`mouse`]: the AJ179 PRO mouse (RongYuan PAN1080), captured on hardware.
//! - [`hidpp`]: Logitech HID++ 2.0, reading only.
//! - [`ak33`]: the AK33 RGB keyboard, from the code of the original app.
//!
//! Sources: docs/PROTOCOL_REPORT.md. Byte layouts come from third-party
//! analysis (ak820-center, ak820pro-modder; MIT) and are labelled in
//! [`catalog`]; nothing here has been confirmed on the user's keyboard yet.

pub mod ak33;
pub mod catalog;
pub mod dongle;
pub mod frame;
pub mod hidpp;
pub mod layout;
pub mod mouse;
pub mod ops;
pub mod session;
pub mod transport;

pub use catalog::{CommandSpec, Verification};
pub use frame::Packet;
pub use ops::Operation;
pub use session::{ProtocolError, Timing};
pub use transport::{MockTransport, RecordingTransport, Transport, TransportError, TxRecord};
