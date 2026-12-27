//! What the setup does on disk: per-user install, no administrator rights.
//!
//! - program:   %LOCALAPPDATA%\Programs\Cygnus, or a folder the user picks
//!   (cygnus.exe, uninstall.exe)
//! - shortcuts: Start menu, desktop (optional)
//! - uninstall: Settings > App > App installate (HKCU entry)
//!
//! Settings, profiles and pictures (%APPDATA%\Cygnus, %LOCALAPPDATA%\Cygnus)
//! survive a reinstall; the uninstaller removes them with everything else.
//!
//! Up to 1.0.9 the app was called AJAZZ HUB, its program ajazz-hub.exe and
//! its folders AjazzHub: an update or a new install brings all of it to the
//! new name (see [`update_renamed`] and [`carry_over`]).
//!
//! The setup is this program with the app appended: the app compressed
//! (raw deflate), then its size, the compressed size (u64 LE each) and
//! [`MAGIC`]. The uninstaller is the same program without the appended part.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hub_config::{ConfigStore, Language};
use hub_i18n::tr;

pub const MAGIC: &[u8; 8] = b"AJZHUBPK";
const TRAILER: usize = 8 + 8 + 8;
pub const APP_EXE: &str = "cygnus.exe";
const OLD_EXE: &str = "ajazz-hub.exe";
const UNINSTALLER: &str = "uninstall.exe";
const NAME: &str = "Cygnus";
const OLD_NAME: &str = "AJAZZ HUB";
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Cygnus";
const OLD_UNINSTALL_KEY: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\AjazzHub";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const NOTIFICATION_KEY: &str = r"HKCU\Software\Classes\AppUserModelId\Cygnus";
const OLD_NOTIFICATION_KEY: &str = r"HKCU\Software\Classes\AppUserModelId\AjazzHub";
/// Written by Windows the first time the app shows a notification.
const NOTIFICATION_SETTINGS_KEY: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Cygnus";
const OLD_NOTIFICATION_SETTINGS_KEY: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\AjazzHub";
/// No console window flashing when a helper runs.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Progress of the running job, shared with the window.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// 0..1.
    pub fraction: f32,
    pub step: &'static str,
    pub done: bool,
    pub error: Option<String>,
}

pub type Shared = Arc<Mutex<Progress>>;

fn report(shared: &Shared, fraction: f32, step: &'static str) {
    if let Ok(mut p) = shared.lock() {
        p.fraction = fraction;
        p.step = step;
    }
}

fn finish(shared: &Shared, result: Result<(), String>) {
    if let Ok(mut p) = shared.lock() {
        match result {
            Ok(()) => {
                p.fraction = 1.0;
                p.done = true;
            }
            Err(e) => p.error = Some(e),
        }
    }
}

fn env_dir(name: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// The usual program folder.
fn standard_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join("Programs").join(NAME)
}

/// Where the program goes unless the user picks another folder: where it
/// already is, else the usual folder.
pub fn default_dir() -> PathBuf {
    location_in(UNINSTALL_KEY)
        .or_else(|| location_in(OLD_UNINSTALL_KEY).map(|dir| renamed(&dir)))
        .unwrap_or_else(standard_dir)
}

/// A program folder with the app's old name becomes the one next to it with
/// the new name; any other stays.
fn renamed(dir: &Path) -> PathBuf {
    if dir
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(OLD_NAME))
    {
        dir.with_file_name(NAME)
    } else {
        dir.to_path_buf()
    }
}

/// The program's own folder inside the one the user picked.
pub fn app_folder_in(picked: &Path) -> PathBuf {
    if picked
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(NAME))
    {
        picked.to_path_buf()
    } else {
        picked.join(NAME)
    }
}

/// A folder Windows knows (desktop, Start menu programs), where it really
/// is: it may have been moved, for example into OneDrive.
fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the returned string is owned by us and freed right after use.
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const _));
        path
    }
}

fn start_menu_link(name: &str) -> PathBuf {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Programs)
        .unwrap_or_else(|| env_dir("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs"))
        .join(format!("{name}.lnk"))
}

fn desktop_link(name: &str) -> PathBuf {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Desktop)
        .unwrap_or_else(|| env_dir("USERPROFILE").join("Desktop"))
        .join(format!("{name}.lnk"))
}

/// Every shortcut the setup may have made, under either name.
fn all_links() -> [PathBuf; 4] {
    [
        start_menu_link(NAME),
        desktop_link(NAME),
        start_menu_link(OLD_NAME),
        desktop_link(OLD_NAME),
    ]
}

/// After an update: a shortcut with the old name becomes one with the new
/// name. One the user removed does not come back.
fn rename_links(exe: &Path, dir: &Path) {
    for (old, new) in [
        (start_menu_link(OLD_NAME), start_menu_link(NAME)),
        (desktop_link(OLD_NAME), desktop_link(NAME)),
    ] {
        if old.exists() && create_shortcut(&new, exe, dir).is_ok() {
            let _ = fs::remove_file(old);
        }
    }
}

fn quiet(program: &str) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    c
}

fn reg(args: &[&str]) -> bool {
    quiet("reg").args(args).status().is_ok_and(|s| s.success())
}

fn reg_set(name: &str, kind: &str, value: &str) -> Result<(), String> {
    if reg(&[
        "add",
        UNINSTALL_KEY,
        "/v",
        name,
        "/t",
        kind,
        "/d",
        value,
        "/f",
    ]) {
        Ok(())
    } else {
        Err(hub_i18n::tr!(
            "Impossibile registrare {name}.",
            "Cannot register {name}."
        ))
    }
}

/// Program folder of an earlier install, whatever the app's name was.
fn previous_location() -> Option<PathBuf> {
    location_in(UNINSTALL_KEY).or_else(|| location_in(OLD_UNINSTALL_KEY))
}

/// Program folder written in one uninstall entry.
fn location_in(key: &str) -> Option<PathBuf> {
    let out = Command::new("reg")
        .args(["query", key, "/v", "InstallLocation"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains("InstallLocation"))?;
    let value = line.split("REG_SZ").nth(1)?.trim();
    (!value.is_empty()).then(|| PathBuf::from(value))
}

/// Closes a running Cygnus, which would lock its executable.
fn close_app() {
    for exe in [APP_EXE, OLD_EXE] {
        let _ = quiet("taskkill").args(["/IM", exe, "/F"]).status();
    }
    std::thread::sleep(Duration::from_millis(400));
}

/// Removes a folder, retrying while a just-closed program releases it.
fn remove_dir(path: &Path) -> Result<(), String> {
    for attempt in 0..10 {
        match fs::remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) if attempt == 9 => {
                return Err(hub_i18n::tr!(
                    "Impossibile rimuovere {}: {e}",
                    "Cannot remove {}: {e}",
                    path.display()
                ));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
    Ok(())
}

/// This program's bytes, split into the program itself and the appended
/// app (compressed) with its size.
pub struct Image {
    pub program: Vec<u8>,
    pub payload: Option<(Vec<u8>, usize)>,
}

impl Image {
    pub fn read() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut bytes = fs::read(&exe).map_err(|e| e.to_string())?;
        let n = bytes.len();
        if n > TRAILER && &bytes[n - 8..] == MAGIC {
            let raw = u64::from_le_bytes(bytes[n - 24..n - 16].try_into().unwrap_or_default());
            let comp = u64::from_le_bytes(bytes[n - 16..n - 8].try_into().unwrap_or_default());
            let start = n.checked_sub(TRAILER + comp as usize).ok_or(damaged())?;
            let payload = bytes[start..n - TRAILER].to_vec();
            bytes.truncate(start);
            Ok(Self {
                program: bytes,
                payload: Some((payload, raw as usize)),
            })
        } else {
            Ok(Self {
                program: bytes,
                payload: None,
            })
        }
    }

    /// The app, unpacked.
    fn app(&self) -> Result<Vec<u8>, String> {
        let (packed, raw_len) = self.payload.as_ref().ok_or(damaged())?;
        miniz_oxide::inflate::decompress_to_vec_with_limit(packed, raw_len + 1)
            .ok()
            .filter(|app| app.len() == *raw_len)
            .ok_or_else(|| damaged().to_owned())
    }

    /// Size of the installed program, in bytes.
    pub fn installed_size(&self) -> usize {
        self.payload.as_ref().map_or(0, |(_, raw)| *raw) + self.program.len()
    }
}

/// Choices made in the window.
#[derive(Debug, Clone)]
pub struct Options {
    pub desktop_shortcut: bool,
    /// The program folder.
    pub dest: PathBuf,
    /// The app's language, chosen first in the setup.
    pub language: Language,
}

/// Installs the app; runs on its own thread.
pub fn install(image: Arc<Image>, options: Options, shared: Shared) {
    let result = install_steps(&image, options, &shared);
    finish(&shared, result);
}

fn install_steps(image: &Image, options: Options, shared: &Shared) -> Result<(), String> {
    // Nothing is touched by a setup without the app.
    image.payload.as_ref().ok_or(damaged())?;
    let dest = options.dest.clone();
    let exe = dest.join(APP_EXE);

    report(shared, 0.02, tr("Preparazione…", "Preparing…"));
    close_app();

    // Earlier versions out completely; the user's data stays.
    report(
        shared,
        0.08,
        tr(
            "Rimozione della versione precedente…",
            "Removing the previous version…",
        ),
    );
    let old = location_in(OLD_UNINSTALL_KEY);
    let mut folders = vec![dest.clone()];
    folders.extend(location_in(UNINSTALL_KEY));
    folders.extend(old.clone());
    for folder in folders {
        if folder.join(APP_EXE).exists() || folder.join(OLD_EXE).exists() {
            remove_dir(&folder)?;
        }
    }
    for link in all_links() {
        let _ = fs::remove_file(link);
    }
    let _ = reg(&["delete", UNINSTALL_KEY, "/f"]);

    report(
        shared,
        0.15,
        tr("Estrazione dei file…", "Extracting files…"),
    );
    let app = image.app()?;
    fs::create_dir_all(&dest).map_err(|e| {
        hub_i18n::tr!(
            "Impossibile creare la cartella: {e}",
            "Cannot create the folder: {e}"
        )
    })?;
    {
        use std::io::Write;
        let mut file = fs::File::create(&exe).map_err(|e| cannot_write(APP_EXE, &e))?;
        let chunks = app.chunks(256 * 1024);
        let total = chunks.len().max(1) as f32;
        for (i, chunk) in chunks.enumerate() {
            file.write_all(chunk)
                .map_err(|e| cannot_write(APP_EXE, &e))?;
            report(
                shared,
                0.2 + 0.6 * (i + 1) as f32 / total,
                tr("Estrazione dei file…", "Extracting files…"),
            );
        }
    }
    fs::write(dest.join(UNINSTALLER), &image.program).map_err(|e| cannot_write(UNINSTALLER, &e))?;
    hub_core::paths::adopt_old_folders(Duration::from_secs(2));
    carry_over(old.as_deref(), &exe);
    // The language chosen in the setup; the rest of the settings stay.
    set_app_language(options.language);

    report(
        shared,
        0.85,
        tr("Creazione dei collegamenti…", "Creating shortcuts…"),
    );
    create_shortcut(&start_menu_link(NAME), &exe, &dest).map_err(|e| {
        hub_i18n::tr!(
            "Impossibile creare il collegamento nel menu Start: {e}",
            "Cannot create the Start menu shortcut: {e}"
        )
    })?;
    // The desktop one is a convenience: without it the install still goes on.
    if options.desktop_shortcut
        && let Err(e) = create_shortcut(&desktop_link(NAME), &exe, &dest)
    {
        eprintln!("desktop shortcut: {e}");
    }

    report(
        shared,
        0.93,
        tr(
            "Registrazione nelle app di Windows…",
            "Registering in Windows apps…",
        ),
    );
    register(&dest, app.len() + image.program.len())?;
    report(shared, 1.0, tr("Completato", "Completed"));
    Ok(())
}

/// The entry in Windows' list of apps.
fn register(dest: &Path, size: usize) -> Result<(), String> {
    let exe = dest.join(APP_EXE);
    let size_kb = (size / 1024).to_string();
    let uninstall = format!("\"{}\" --uninstall", dest.join(UNINSTALLER).display());
    reg_set("DisplayName", "REG_SZ", NAME)?;
    reg_set("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION"))?;
    reg_set("Publisher", "REG_SZ", NAME)?;
    reg_set("DisplayIcon", "REG_SZ", &format!("{},0", exe.display()))?;
    reg_set("InstallLocation", "REG_SZ", &dest.display().to_string())?;
    reg_set("UninstallString", "REG_SZ", &uninstall)?;
    reg_set("EstimatedSize", "REG_DWORD", &size_kb)?;
    reg_set("NoModify", "REG_DWORD", "1")?;
    reg_set("NoRepair", "REG_DWORD", "1")
}

/// What Windows keeps about the app under its old name, brought to `exe`:
/// start with Windows and the links of Elgato's store, each only if it was
/// on. `old` is the folder the app was in.
fn carry_over(old: Option<&Path>, exe: &Path) {
    if reg(&["query", RUN_KEY, "/v", OLD_NAME]) {
        // As written by autostart.rs.
        let command = format!("\"{}\" --autostart", exe.display());
        if reg(&[
            "add", RUN_KEY, "/v", NAME, "/t", "REG_SZ", "/d", &command, "/f",
        ]) {
            let _ = reg(&["delete", RUN_KEY, "/v", OLD_NAME, "/f"]);
        }
    }
    if let Some(old) = old {
        crate::takeover::pass_on(&old.join(OLD_EXE), exe);
    }
    // Written again by the app under the new name.
    for key in [
        OLD_NOTIFICATION_KEY,
        OLD_NOTIFICATION_SETTINGS_KEY,
        OLD_UNINSTALL_KEY,
    ] {
        let _ = reg(&["delete", key, "/f"]);
    }
}

/// Replaces the app in `dir` with the one in this setup, once the app's
/// process has ended, and starts it again. Asked by the app itself: folder,
/// shortcuts, settings and start with Windows stay as they are. When it
/// fails the previous version is put back and started.
///
/// Without an app in `dir` it was asked by a copy that was never installed:
/// the app is installed there, and the setup's window opens if that fails.
pub fn update(dir: &Path, app: u32) {
    // Started from the app's folder, which this would keep from being removed.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    wait_for_exit(app);
    if !dir.join(APP_EXE).exists() && dir.join(OLD_EXE).exists() {
        update_renamed(dir);
        return;
    }
    if !dir.join(APP_EXE).exists() {
        let options = Options {
            desktop_shortcut: false,
            dest: dir.to_path_buf(),
            language: crate::app_language(),
        };
        let done = Image::read().and_then(|i| install_steps(&i, options, &Shared::default()));
        if done.is_ok() {
            launch_app(dir);
        } else if let Ok(setup) = std::env::current_exe() {
            let _ = Command::new(setup).spawn();
        }
        return;
    }
    let argument = match update_files(dir) {
        Ok(size) => {
            if previous_location().is_some_and(|p| p == dir) {
                let _ = reg_set("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION"));
                let _ = reg_set("EstimatedSize", "REG_DWORD", &(size / 1024).to_string());
            }
            "--updated"
        }
        Err(_) => "--update-failed",
    };
    let _ = Command::new(dir.join(APP_EXE))
        .arg(argument)
        .current_dir(dir)
        .creation_flags(DETACHED_PROCESS)
        .spawn();
}

/// The update from AJAZZ HUB: the app under its new name, and all that
/// pointed to the old one. Nothing of the old app goes before the new one is
/// in place; if that fails the old one is started again.
fn update_renamed(old: &Path) {
    let start = |exe: PathBuf, argument: &str| {
        let _ = Command::new(&exe)
            .arg(argument)
            .current_dir(exe.parent().unwrap_or(old))
            .creation_flags(DETACHED_PROCESS)
            .spawn();
    };
    let placed = Image::read().and_then(|image| {
        let app = image.app()?;
        let dir = place_renamed(old, &app, &image.program)?;
        Ok((dir, app.len() + image.program.len()))
    });
    let Ok((dir, size)) = placed else {
        start(old.join(OLD_EXE), "--update-failed");
        return;
    };
    let exe = dir.join(APP_EXE);
    let _ = register(&dir, size);
    rename_links(&exe, &dir);
    carry_over(Some(old), &exe);
    remove_renamed(old, &dir);
    // This setup runs from the old data folder: the app moves that one, once
    // this has ended.
    hub_core::paths::adopt_old_folders(Duration::ZERO);
    start(exe, "--updated");
}

/// Writes the app and its uninstaller in the folder with the new name, or in
/// `old` itself if that cannot be. Returns the folder.
fn place_renamed(old: &Path, app: &[u8], uninstaller: &[u8]) -> Result<PathBuf, String> {
    let write = |dir: &Path| {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        for (name, bytes) in [(UNINSTALLER, uninstaller), (APP_EXE, app)] {
            let path = dir.join(name);
            if path.exists() {
                swap_file(&path, bytes)?;
            } else if let Err(e) = fs::write(&path, bytes) {
                let _ = fs::remove_file(&path);
                return Err(cannot_write(name, &e));
            }
        }
        Ok(())
    };
    let new = renamed(old);
    if new != old {
        if write(&new).is_ok() {
            return Ok(new);
        }
        let _ = fs::remove_file(new.join(UNINSTALLER));
        let _ = fs::remove_dir(&new);
    }
    write(old).map(|()| old.to_path_buf())
}

/// Removes the old app's files, and its folder if nothing else is in it.
fn remove_renamed(old: &Path, new: &Path) {
    let mut files = vec![old.join(OLD_EXE)];
    if old != new {
        files.push(old.join(UNINSTALLER));
    }
    for file in files {
        for _ in 0..10 {
            if fs::remove_file(&file).is_ok() || !file.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    if old != new {
        let _ = fs::remove_dir(old);
    }
}

/// The app closes on its own right after starting the setup; it is ended
/// if it has not after a while.
fn wait_for_exit(pid: u32) {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: plain Win32 calls; the handle is closed before returning.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return; // already gone
        }
        if WaitForSingleObject(process, 15_000) == WAIT_TIMEOUT {
            let _ = quiet("taskkill")
                .args(["/PID", &pid.to_string(), "/F"])
                .status();
            WaitForSingleObject(process, 5_000);
        }
        CloseHandle(process);
    }
}

/// The new app and uninstaller in place of the old ones. Returns their size.
fn update_files(dir: &Path) -> Result<usize, String> {
    let image = Image::read()?;
    let app = image.app()?;
    swap_file(&dir.join(APP_EXE), &app)?;
    // The old uninstaller works too: not a reason to give the update up.
    let _ = swap_file(&dir.join(UNINSTALLER), &image.program);
    Ok(image.installed_size())
}

/// Replaces `path`: the new file is written whole next to it first, and the
/// old one comes back if the new one cannot take its place.
fn swap_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let name = path.display().to_string();
    let new = path.with_extension("new");
    let old = path.with_extension("old");
    let written = fs::File::create(&new).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if let Err(e) = written {
        let _ = fs::remove_file(&new);
        return Err(cannot_write(&name, &e));
    }
    let _ = fs::remove_file(&old);
    let mut moved = fs::rename(path, &old);
    for _ in 0..10 {
        if moved.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
        moved = fs::rename(path, &old);
    }
    if let Err(e) = moved {
        let _ = fs::remove_file(&new);
        return Err(cannot_write(&name, &e));
    }
    if let Err(e) = fs::rename(&new, path) {
        let _ = fs::rename(&old, path);
        let _ = fs::remove_file(&new);
        return Err(cannot_write(&name, &e));
    }
    let _ = fs::remove_file(&old);
    Ok(())
}

fn damaged() -> &'static str {
    tr(
        "Pacchetto di installazione danneggiato.",
        "Damaged installation package.",
    )
}

fn cannot_write(name: &str, e: &std::io::Error) -> String {
    hub_i18n::tr!(
        "Impossibile scrivere {name}: {e}",
        "Cannot write {name}: {e}"
    )
}

/// Writes the app's language into its settings, keeping everything else.
/// Unreadable settings are left alone: the app deals with them.
fn set_app_language(language: Language) {
    let Some(paths) = hub_core::AppPaths::standard() else {
        return;
    };
    let store = ConfigStore::new(paths.config_file());
    if let Ok(mut config) = store.load() {
        config.language = language;
        let _ = store.save(&config);
    }
}

/// One shortcut, through the Windows shell (no script, no quoting).
fn create_shortcut(link: &Path, exe: &Path, dir: &Path) -> Result<(), String> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};
    if let Some(parent) = link.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // SAFETY: plain COM calls on this thread, which is initialised first.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        shell
            .SetPath(&HSTRING::from(exe.as_os_str()))
            .map_err(|e| e.to_string())?;
        shell
            .SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))
            .map_err(|e| e.to_string())?;
        shell
            .SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)
            .map_err(|e| e.to_string())?;
        shell
            .SetDescription(&HSTRING::from(NAME))
            .map_err(|e| e.to_string())?;
        let file: IPersistFile = shell.cast().map_err(|e| e.to_string())?;
        file.Save(&HSTRING::from(link.as_os_str()), true)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Starts the installed app, detached from the setup.
pub fn launch_app(dir: &Path) {
    let _ = Command::new(dir.join(APP_EXE))
        .current_dir(dir)
        .creation_flags(DETACHED_PROCESS)
        .spawn();
}

/// Removes the app and everything it wrote; runs on its own thread.
pub fn uninstall(shared: Shared) {
    let result = uninstall_steps(&shared);
    finish(&shared, result);
}

fn uninstall_steps(shared: &Shared) -> Result<(), String> {
    report(shared, 0.05, tr("Chiusura di Cygnus…", "Closing Cygnus…"));
    close_app();

    report(
        shared,
        0.2,
        tr("Rimozione dei collegamenti…", "Removing shortcuts…"),
    );
    for link in all_links() {
        let _ = fs::remove_file(link);
    }
    // Start with Windows and the notification sender, both written by the app.
    for name in [NAME, OLD_NAME] {
        let _ = reg(&["delete", RUN_KEY, "/v", name, "/f"]);
    }
    let _ = reg(&["delete", NOTIFICATION_KEY, "/f"]);
    let _ = reg(&["delete", NOTIFICATION_SETTINGS_KEY, "/f"]);

    report(shared, 0.4, tr("Rimozione dei file…", "Removing files…"));
    let dest = previous_location().unwrap_or_else(standard_dir);
    // The links of Elgato's store go back to its program.
    let _ = crate::takeover::set(&dest.join(APP_EXE), false);
    if dest.join(APP_EXE).exists() || dest == standard_dir() {
        remove_dir(&dest)?;
    }
    // Settings, profiles, macros, pictures, logs and window state.
    report(
        shared,
        0.7,
        tr(
            "Rimozione di impostazioni e dati…",
            "Removing settings and data…",
        ),
    );
    for id in [hub_core::APP_ID, hub_core::OLD_APP_ID] {
        remove_dir(&env_dir("APPDATA").join(id))?;
        remove_dir(&env_dir("LOCALAPPDATA").join(id))?;
    }

    report(
        shared,
        0.9,
        tr(
            "Rimozione dalle app di Windows…",
            "Removing from Windows apps…",
        ),
    );
    let _ = reg(&["delete", UNINSTALL_KEY, "/f"]);
    report(shared, 1.0, tr("Completato", "Completed"));
    Ok(())
}

/// The uninstaller lives in the folder it removes: it runs a copy of itself
/// from the temporary folder. Returns true when that copy was started and
/// this process should end.
pub fn relaunch_from_temp() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let temp = std::env::temp_dir();
    if exe.parent().is_some_and(|p| p.starts_with(&temp)) {
        return false;
    }
    let copy = temp.join("cygnus-uninstall.exe");
    if fs::copy(&exe, &copy).is_err() {
        return false;
    }
    Command::new(&copy)
        .arg("--uninstall")
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .is_ok()
}

/// Deletes the temporary copy of the uninstaller once it has exited.
pub fn delete_self_later() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if !exe.starts_with(std::env::temp_dir()) {
        return;
    }
    let _ = quiet("cmd")
        .args([
            "/C",
            &format!("ping 127.0.0.1 -n 3 >nul & del /f /q \"{}\"", exe.display()),
        ])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_with_the_old_name_gives_way_to_the_new_one() {
        let root = std::env::temp_dir().join(format!("cygnus-renamed-{}", std::process::id()));
        let old = root.join(OLD_NAME);
        let fill = |dir: &Path| {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join(OLD_EXE), b"old").unwrap();
            fs::write(dir.join(UNINSTALLER), b"old").unwrap();
        };
        fill(&old);
        let new = place_renamed(&old, b"app", b"un").unwrap();
        assert_eq!(new, root.join(NAME));
        assert_eq!(fs::read(old.join(OLD_EXE)).unwrap(), b"old", "still whole");
        remove_renamed(&old, &new);
        assert!(!old.exists());
        assert_eq!(fs::read(new.join(APP_EXE)).unwrap(), b"app");
        assert_eq!(fs::read(new.join(UNINSTALLER)).unwrap(), b"un");
        fs::remove_dir_all(&new).unwrap();

        // Something of the user's in the folder stays.
        fill(&old);
        fs::write(old.join("mine.txt"), b"mine").unwrap();
        let new = place_renamed(&old, b"app", b"un").unwrap();
        remove_renamed(&old, &new);
        assert_eq!(fs::read_dir(&old).unwrap().count(), 1);
        fs::remove_dir_all(&new).unwrap();

        // The new folder cannot be made: the app stays in its own.
        fill(&old);
        fs::write(root.join(NAME), b"a file").unwrap();
        assert_eq!(place_renamed(&old, b"app", b"un").unwrap(), old);
        remove_renamed(&old, &old);
        assert!(old.join(APP_EXE).exists() && !old.join(OLD_EXE).exists());
        assert_eq!(fs::read(old.join(UNINSTALLER)).unwrap(), b"un");

        // A folder the user named stays where it is.
        let own = root.join("Tools");
        fill(&own);
        assert_eq!(place_renamed(&own, b"app", b"un").unwrap(), own);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn swapped_files_leave_nothing_behind_and_survive_a_failure() {
        let dir = std::env::temp_dir().join(format!("cygnus-swap-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(APP_EXE);
        fs::write(&exe, b"old").unwrap();
        swap_file(&exe, b"new").unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // The new file cannot be written: the installed one stays.
        fs::create_dir(exe.with_extension("new")).unwrap();
        assert!(swap_file(&exe, b"newer").is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        fs::remove_dir_all(&dir).unwrap();
    }
}
