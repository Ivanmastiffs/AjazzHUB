//! TC-Helicon's own driver, installed for who has none: the board does not
//! work without it. Nothing of it comes with the app. Its signed setup is
//! downloaded from where GoXLR Utility's README sends its users, checked
//! against the SHA-256 of the copy that was examined, and started; Windows
//! asks for the permission, as for every driver.

use super::import;
use crate::http;
use eframe::egui;
use hub_i18n::tr;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const ADDRESS: &str =
    "https://utility.frostycoolslug.com/update-site/drivers/TC-Helicon_GoXLR_Driver_5.57.zip";
const ZIP_SIZE: usize = 4_278_628;
const ZIP_SHA256: &str = "81107314a71da7ad621d94053f6cfe744e0751c74cadadd12c9ebd5c43954909";
const SETUP: &str = "TC-Helicon_GoXLR_Driver.exe";
const SETUP_LIMIT: usize = 16 * 1024 * 1024;
/// The setup's own command for an installation without questions, read in it
/// [hypothesis: never tried]. When it does nothing the setup is opened as by
/// a double click.
const SILENT: &str = "--command silentinstall";
/// The longest a setup is waited for, in milliseconds.
const PATIENCE: u32 = 15 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    /// The permission was refused, or the setup closed.
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Idle,
    /// Fraction downloaded.
    Downloading(f32),
    Installing,
}

enum Message {
    Step(Step),
    End(Outcome),
}

pub struct DriverSetup {
    step: Step,
    tx: Sender<Message>,
    rx: Receiver<Message>,
}

impl Default for DriverSetup {
    fn default() -> Self {
        let (tx, rx) = channel();
        let step = Step::Idle;
        Self { step, tx, rx }
    }
}

impl DriverSetup {
    /// Downloads and installs the driver, in a thread of its own. `dir` is
    /// used for the setup, and removed.
    pub fn start(&mut self, ctx: &egui::Context, dir: PathBuf) {
        if self.step != Step::Idle {
            return;
        }
        self.step = Step::Downloading(0.0);
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let step = |step| {
                let _ = tx.send(Message::Step(step));
                ctx.request_repaint();
            };
            let outcome = install(&dir, step).unwrap_or_else(Outcome::Failed);
            tracing::info!(?outcome, "GoXLR driver setup");
            let _ = std::fs::remove_dir_all(&dir);
            let _ = tx.send(Message::End(outcome));
            ctx.request_repaint();
        });
    }

    /// The end of the installation, once.
    pub fn poll(&mut self) -> Option<Outcome> {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Step(step) => self.step = step,
                Message::End(outcome) => {
                    self.step = Step::Idle;
                    return Some(outcome);
                }
            }
        }
        None
    }

    /// What it is doing, if anything.
    pub fn doing(&self) -> Option<String> {
        match self.step {
            Step::Idle => None,
            Step::Downloading(f) => Some(tr!("Download {:.0}%", "Downloading {:.0}%", f * 100.0)),
            Step::Installing => Some(tr("Installazione…", "Installing…").into()),
        }
    }
}

fn install(dir: &Path, step: impl Fn(Step)) -> Result<Outcome, String> {
    let setup = download(|fraction| step(Step::Downloading(fraction)))?;
    step(Step::Installing);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(SETUP);
    std::fs::write(&path, &setup).map_err(|e| e.to_string())?;
    // It is going to run as administrator: while this is open nobody can
    // change it, and what is there now is what was checked.
    const FILE_SHARE_READ: u32 = 1;
    let mut locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let mut there = Vec::new();
    locked.read_to_end(&mut there).map_err(|e| e.to_string())?;
    if there != setup {
        return Err(damaged());
    }
    for arguments in [SILENT, ""] {
        if !run(&path, arguments)? {
            return Ok(Outcome::Cancelled);
        }
        // The setup may end a little before its files are in place.
        for _ in 0..20 {
            if hub_goxlr::has_driver() {
                return Ok(Outcome::Installed);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    Ok(Outcome::Cancelled)
}

fn damaged() -> String {
    tr("file danneggiato", "damaged file").into()
}

/// The manufacturer's setup, as it was when examined.
fn download(progress: impl Fn(f32)) -> Result<Vec<u8>, String> {
    let mut shown = 0.0;
    let r = http::get(ADDRESS, ZIP_SIZE, |bytes| {
        let fraction = (bytes as f32 / ZIP_SIZE as f32).min(1.0);
        if fraction - shown > 0.01 {
            shown = fraction;
            progress(fraction);
        }
    })?;
    if r.status != 200 {
        return Err(format!("HTTP {}", r.status));
    }
    if crate::updates::sha256(&r.body)? != ZIP_SHA256 {
        return Err(damaged());
    }
    import::unzip(&r.body, SETUP, SETUP_LIMIT)
}

/// Runs the setup as administrator to its end. False when the user does not
/// give the permission.
fn run(setup: &Path, arguments: &str) -> Result<bool, String> {
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, file, arguments) = (
        wide("runas".as_ref()),
        wide(setup.as_os_str()),
        wide(arguments.as_ref()),
    );
    // SAFETY: strings that end with a zero and outlive the call; the handle
    // of the process is ours, and closed once.
    unsafe {
        // Asked for by ShellExecute; the thread ends with the installation.
        CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = arguments.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 {
            let error = GetLastError();
            return if error == ERROR_CANCELLED {
                Ok(false)
            } else {
                Err(std::io::Error::from_raw_os_error(error as i32).to_string())
            };
        }
        if info.hProcess.is_null() {
            return Err("no process".into());
        }
        let waited = WaitForSingleObject(info.hProcess, PATIENCE);
        CloseHandle(info.hProcess);
        if waited != WAIT_OBJECT_0 {
            return Err(tr("nessuna risposta", "no answer").into());
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_tells_what_it_does_and_ends_once() {
        let mut setup = DriverSetup::default();
        assert_eq!((setup.poll(), setup.doing()), (None, None));
        setup
            .tx
            .send(Message::Step(Step::Downloading(0.5)))
            .unwrap();
        assert_eq!(setup.poll(), None);
        assert!(setup.doing().unwrap().contains("50%"));
        setup.tx.send(Message::Step(Step::Installing)).unwrap();
        setup.tx.send(Message::End(Outcome::Cancelled)).unwrap();
        assert_eq!(setup.poll(), Some(Outcome::Cancelled));
        assert_eq!((setup.poll(), setup.doing()), (None, None));
    }

    /// Asks the real server, installs nothing.
    #[test]
    #[ignore]
    fn online_driver_is_the_one_examined() {
        let setup = download(|_| {}).unwrap();
        assert!(setup.starts_with(b"MZ"));
        let text: Vec<u8> = b"silentinstall".to_vec();
        assert!(setup.windows(text.len()).any(|w| w == text));
    }
}
