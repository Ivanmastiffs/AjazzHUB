//! The other programs that drive a GoXLR: two at once would read each
//! other's answers, so the board is left alone while one of them runs.

use crate::{Error, Result};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    /// GoXLR Utility.
    Utility,
    /// TC-Helicon's own.
    Official,
}

fn program(file: &str) -> Option<Program> {
    if file.eq_ignore_ascii_case("goxlr-daemon.exe") {
        Some(Program::Utility)
    } else if file.eq_ignore_ascii_case("GoXLR App.exe") {
        Some(Program::Official)
    } else {
        None
    }
}

/// The program that is driving the board now, if there is one.
pub fn other_program() -> Result<Option<Program>> {
    let failed = || Error::Driver(std::io::Error::last_os_error().to_string());
    // SAFETY: takes two numbers; the handle is closed below.
    let list = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if list == INVALID_HANDLE_VALUE {
        return Err(failed());
    }
    // SAFETY: plain numbers and text, for which zero is a value.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut found = None;
    // SAFETY: `list` is open, and `entry` says its own size.
    let mut more = unsafe { Process32FirstW(list, &mut entry) } != 0;
    let result = if more { Ok(()) } else { Err(failed()) };
    while more && found.is_none() {
        let name = &entry.szExeFile;
        let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        found = program(&String::from_utf16_lossy(&name[..end]));
        // SAFETY: as above.
        more = unsafe { Process32NextW(list, &mut entry) } != 0;
    }
    // SAFETY: opened above, closed only here.
    unsafe { CloseHandle(list) };
    result.map(|()| found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_programs_that_drive_the_board_count() {
        assert_eq!(program("goxlr-daemon.exe"), Some(Program::Utility));
        assert_eq!(program("goxlr app.exe"), Some(Program::Official));
        // The driver's own control panel, always running.
        assert_eq!(program("GoXLRAudioCplApp.exe"), None);
    }

    #[test]
    fn the_running_programs_can_be_listed() {
        other_program().unwrap();
    }
}
