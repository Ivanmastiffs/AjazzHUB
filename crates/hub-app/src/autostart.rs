//! Start with Windows: one value under the current user's Run key, written
//! and removed only when the user flips the switch in the app settings.

use hub_i18n::tr;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "AJAZZ HUB";
/// No console window flashing when `reg.exe` runs.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn reg(args: &[&str]) -> bool {
    Command::new("reg")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}

/// Argument of the Run value: started by Windows, not by the user.
pub const ARG: &str = "--autostart";

/// Whether this process was started by Windows at sign-in.
pub fn launched_at_sign_in() -> bool {
    std::env::args().any(|a| a == ARG)
}

/// The Run value's command: this executable with [`ARG`].
fn command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\" {ARG}", exe.display()))
}

/// Rewrites the Run value when it is on but stale (written by an older
/// version without [`ARG`], or for an executable that moved). Nothing is
/// written when it is off or already right.
pub fn refresh() {
    // A development build never takes the place of the installed app.
    if cfg!(debug_assertions) {
        return;
    }
    let Ok(expected) = command() else { return };
    let current = Command::new("reg")
        .args(["query", RUN_KEY, "/v", VALUE])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(out) = current else { return };
    if !out.status.success() {
        return;
    }
    if !String::from_utf8_lossy(&out.stdout).contains(&expected) {
        let _ = set(true);
    }
}

/// Turns start with Windows on the first time AJAZZ HUB runs (the default),
/// once: afterwards the user's choice stands. Returns whether it is on.
pub fn apply_default(config: &mut hub_config::AppConfig) -> bool {
    if !config.autostart_default_applied && !cfg!(debug_assertions) {
        config.autostart_default_applied = true;
        if let Err(e) = set(true) {
            tracing::warn!(error = %e, "start with Windows not turned on");
        }
    }
    enabled()
}

/// True when Windows starts AJAZZ HUB at sign-in.
pub fn enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", VALUE])
}

/// Adds or removes the Run value. Returns an error message on failure.
pub fn set(on: bool) -> Result<(), String> {
    let done = if on {
        let command = command()?;
        reg(&[
            "add", RUN_KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &command, "/f",
        ])
    } else {
        !enabled() || reg(&["delete", RUN_KEY, "/v", VALUE, "/f"])
    };
    if done {
        tracing::info!(on, "start with Windows changed");
        Ok(())
    } else {
        Err(tr(
            "impossibile modificare l'avvio automatico",
            "cannot change start with Windows",
        )
        .into())
    }
}
