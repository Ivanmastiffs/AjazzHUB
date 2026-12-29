//! What the keys do on this PC, through Windows: other keys pressed, text
//! written, programs and pages opened and closed.

use super::model::{MODIFIERS, Media, Shortcut};
use image::RgbaImage;
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HGLOBAL, HWND, LPARAM, PROPERTYKEY, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits,
};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_UNIQUE_PROCESS, RmEndSession, RmRegisterResources, RmShutdown,
    RmStartSession,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
    TerminateProcess,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS,
    KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC_EX,
    MapVirtualKeyW, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
    IShellItemImageFactory, KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderItem,
    SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF_ICONONLY, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetWindow,
    GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
    SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, WM_CLOSE,
    WS_EX_NOACTIVATE,
};
use windows::core::{BOOL, GUID, HSTRING, Interface, PWSTR, Result};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

/// The program a shortcut of the start menu opens.
const TARGET: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25),
    pid: 2,
};

/// Every thread that runs actions calls it first.
pub fn start_thread() {
    // SAFETY: plain call, on a thread of the app's own. If the thread is
    // set up already, it stays so.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// For the threads that show windows of Windows, such as the file chooser.
pub fn start_window_thread() {
    // SAFETY: as above.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn input(key: KEYBDINPUT) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: key },
    }
}

fn scan(vk: u16) -> (u16, bool) {
    // SAFETY: plain numbers.
    let code = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC_EX) };
    ((code & 0xFF) as u16, code >> 8 != 0 || is_extended(vk))
}

/// Keys Windows tells apart from those of the number pad.
fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D | 0x6F | 0x90 | 0xA3 | 0xA5..=0xB7)
}

fn send(inputs: &[INPUT]) {
    // SAFETY: a live list of keyboard events, with the size of each.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        tracing::warn!("some keys were not accepted by Windows");
    }
}

/// Presses or releases one key.
pub fn key(vk: u16, down: bool) {
    let (code, extended) = scan(vk);
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    send(&[input(KEYBDINPUT {
        wVk: VIRTUAL_KEY(vk),
        wScan: code,
        dwFlags: flags,
        ..Default::default()
    })]);
}

/// Presses the keys of a shortcut, or releases them in the other order.
pub fn shortcut(s: Shortcut, down: bool) {
    let held = MODIFIERS.iter().filter(|(bit, ..)| s.modifiers & bit != 0);
    let mut keys: Vec<u16> = held.map(|(_, vk, _)| *vk).collect();
    if s.key != 0 {
        keys.push(s.key);
    }
    if !down {
        keys.reverse();
    }
    for vk in keys {
        key(vk, down);
    }
}

pub fn tap(s: Shortcut) {
    shortcut(s, true);
    std::thread::sleep(Duration::from_millis(30));
    shortcut(s, false);
}

pub fn media(key_: Media) {
    let vk = match key_ {
        Media::PlayPause => 0xB3,
        Media::Previous => 0xB1,
        Media::Next => 0xB0,
        Media::Stop => 0xB2,
        Media::Mute => 0xAD,
        Media::VolumeUp => 0xAF,
        Media::VolumeDown => 0xAE,
    };
    key(vk, true);
    key(vk, false);
}

/// Whether a key, or a button of a mouse, is down now.
pub fn is_down(vk: u16) -> bool {
    // SAFETY: plain number.
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

/// The keys held now: modifiers, and another one if there is.
pub fn held() -> Shortcut {
    let mut out = Shortcut::default();
    for (bit, vk, _) in MODIFIERS {
        if is_down(vk) {
            out.modifiers |= bit;
        }
    }
    // Not the mouse buttons, nor the modifiers under their other numbers.
    let others = (0x08..=0xFE).filter(|vk| {
        !matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) && !matches!(vk, 0xFF | 0xE7)
    });
    out.key = others.into_iter().find(|vk| is_down(*vk)).unwrap_or(0);
    out
}

/// "Ctrl + Shift + F13", in the words of this keyboard.
pub fn shortcut_name(s: Shortcut) -> String {
    let held = MODIFIERS.iter().filter(|(bit, ..)| s.modifiers & bit != 0);
    let mut parts: Vec<String> = held.map(|(.., name)| (*name).to_owned()).collect();
    if s.key != 0 {
        parts.push(key_name(s.key));
    }
    parts.join(" + ")
}

pub fn key_name(vk: u16) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => return char::from(vk as u8).to_string(),
        0x70..=0x87 => return format!("F{}", vk - 0x6F),
        0xAD => return "Mute".into(),
        0xAE => return "Vol −".into(),
        0xAF => return "Vol +".into(),
        0xB0 => return "Next".into(),
        0xB1 => return "Prev".into(),
        0xB2 => return "Stop".into(),
        0xB3 => return "Play".into(),
        _ => {}
    }
    let (code, extended) = scan(vk);
    let mut text = [0u16; 40];
    let which = (i32::from(code) << 16) | (i32::from(extended) << 24);
    // SAFETY: a live buffer, whose length is passed with it.
    let n = unsafe { GetKeyNameTextW(which, &mut text) };
    if n > 0 {
        String::from_utf16_lossy(&text[..n as usize])
    } else {
        format!("#{vk}")
    }
}

/// Writes it as if typed, letter by letter.
pub fn type_text(text: &str) {
    for line in text.split_inclusive('\n') {
        for unit in line.trim_end_matches(['\r', '\n']).encode_utf16() {
            let press = |flags| {
                input(KEYBDINPUT {
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | flags,
                    ..Default::default()
                })
            };
            send(&[press(KEYBD_EVENT_FLAGS(0)), press(KEYEVENTF_KEYUP)]);
            std::thread::sleep(Duration::from_millis(2));
        }
        if line.ends_with('\n') {
            key(0x0D, true);
            key(0x0D, false);
        }
    }
}

struct Clipboard;

impl Clipboard {
    fn open() -> Option<Self> {
        // Another program may be using it right now.
        for _ in 0..10 {
            // SAFETY: closed when dropped.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Self);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    fn read(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open; its memory is read while locked,
        // for its own size.
        unsafe {
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            let from = GlobalLock(memory).cast::<u8>();
            if from.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(from, GlobalSize(memory)).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        }
    }

    fn write_text(&self, text: &[u16]) -> Result<()> {
        // SAFETY: the clipboard is open; the memory is written while locked,
        // for the size it was asked with, then belongs to the clipboard.
        unsafe {
            EmptyClipboard()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, (text.len() + 1) * 2)?;
            let to = GlobalLock(memory).cast::<u16>();
            if to.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
            *to.add(text.len()) = 0;
            let _ = GlobalUnlock(memory);
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0)))?;
        }
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: opened by this value.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Through the clipboard, whose text is put back after. If it holds
/// something else the text is typed instead, not to lose it.
pub fn paste_text(text: &str) {
    let before = Clipboard::open().and_then(|c| {
        // SAFETY: plain calls.
        let (empty, words) = unsafe {
            (
                CountClipboardFormats() == 0,
                IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok(),
            )
        };
        let old = words.then(|| c.read(CF_UNICODETEXT)).flatten();
        if !empty && old.is_none() {
            return None;
        }
        let new: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().collect();
        c.write_text(&new).ok()?;
        let units = old.unwrap_or_default();
        let units = units
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b));
        Some(units.take_while(|u| *u != 0).collect::<Vec<u16>>())
    });
    let Some(before) = before else {
        type_text(text);
        return;
    };
    tap(Shortcut {
        modifiers: 1,
        key: 0x56,
    });
    // The program reads it when it gets to the keys.
    std::thread::sleep(Duration::from_millis(400));
    if let Some(c) = Clipboard::open() {
        let _ = c.write_text(&before);
    }
}

/// The picture on the clipboard, if there is one.
pub fn copied_picture() -> Option<RgbaImage> {
    let dib = Clipboard::open()?.read(CF_DIB)?;
    let word = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = word(0)?;
    let depth = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let colours = match word(32)? {
        0 if depth <= 8 => 1 << depth,
        n => n,
    };
    let masks = if word(16)? == 3 && header == 40 {
        12
    } else {
        0
    };
    // The file is the same with this in front.
    let mut file = b"BM".to_vec();
    file.extend_from_slice(&(14 + dib.len() as u32).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&(14 + header + masks + colours * 4).to_le_bytes());
    file.extend_from_slice(&dib);
    let picture = image::load_from_memory_with_format(&file, image::ImageFormat::Bmp).ok()?;
    let mut picture = picture.to_rgba8();
    // Many programs leave the transparency at zero.
    if picture.pixels().all(|p| p[3] == 0) {
        picture.pixels_mut().for_each(|p| p[3] = 255);
    }
    Some(picture)
}

fn execute(file: &str, arguments: &str) -> std::result::Result<(), String> {
    let folder = Path::new(file).parent().filter(|p| p.is_dir());
    let folder = HSTRING::from(folder.unwrap_or(Path::new("")).as_os_str());
    // SAFETY: texts that outlive the call.
    let done = unsafe {
        ShellExecuteW(
            None,
            &HSTRING::from("open"),
            &HSTRING::from(file),
            &HSTRING::from(arguments),
            &folder,
            SW_SHOWNORMAL,
        )
    };
    // By its documentation: more than 32 is well.
    if done.0 as usize > 32 {
        Ok(())
    } else {
        Err(windows::core::Error::from_thread().message())
    }
}

/// With `https://` in front if it has nothing.
pub fn full_address(url: &str) -> String {
    let url = url.trim();
    if url.is_empty() || url.contains("://") || url.starts_with("mailto:") {
        url.to_owned()
    } else {
        format!("https://{url}")
    }
}

pub fn website(url: &str, browser: bool) -> std::result::Result<(), String> {
    let url = full_address(url);
    if url.is_empty() {
        return Ok(());
    }
    if browser {
        execute(&url, "")
    } else {
        let answer = crate::http::get(&url, 1 << 20, |_| {})?;
        match answer.status {
            200..=299 => Ok(()),
            status => Err(format!("HTTP {status}")),
        }
    }
}

pub fn open(path: &str, arguments: &str) -> std::result::Result<(), String> {
    let path = path.trim().trim_matches('"');
    if path.is_empty() {
        return Ok(());
    }
    execute(path, arguments)
}

/// A program in the start menu.
#[derive(Debug, Clone)]
pub struct App {
    pub name: String,
    pub id: String,
    pub exe: String,
}

/// Copies a text Windows gave, which is then freed.
fn taken(text: Result<PWSTR>) -> Option<String> {
    let text = text.ok()?;
    // SAFETY: a text just given by Windows, ours to free once copied.
    unsafe {
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

/// Every program in the start menu, by name.
pub fn apps() -> Result<Vec<App>> {
    let mut out = Vec::new();
    // SAFETY: calls on live COM objects, on the thread that made them.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut one = [None];
            let mut n = 0;
            if items.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            let Some(item) = one[0].take() else { break };
            let name = |kind: SIGDN| taken(item.GetDisplayName(kind));
            let (Some(name), Some(id)) =
                (name(SIGDN_NORMALDISPLAY), name(SIGDN_PARENTRELATIVEPARSING))
            else {
                continue;
            };
            let exe = item.cast::<IShellItem2>().ok();
            let exe = exe.and_then(|i| taken(i.GetString(&TARGET)));
            out.push(App {
                name,
                id,
                exe: exe.unwrap_or_default(),
            });
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    Ok(out)
}

/// The picture Windows shows for a file, or for a program in the start menu.
pub fn icon(path: &str) -> Option<RgbaImage> {
    const SIDE: i32 = 256;
    // SAFETY: calls on live objects; the picture is read into a buffer of
    // its size, then freed.
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let size = SIZE { cx: SIDE, cy: SIDE };
        let picture = item.GetImage(size, SIIGBF_ICONONLY).ok()?;
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIDE,
                biHeight: -SIDE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bytes = vec![0u8; (SIDE * SIDE * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            picture,
            0,
            SIDE as u32,
            Some(bytes.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        let _ = DeleteObject(picture.into());
        if lines == 0 {
            return None;
        }
        // Blue first, and the colour already dimmed by the transparency.
        for p in bytes.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                let full = (u32::from(*c) * 255).checked_div(a);
                *c = full.unwrap_or(0).min(255) as u8;
            }
        }
        RgbaImage::from_raw(SIDE as u32, SIDE as u32, bytes)
    }
}

/// What to give [`icon`] for a program of [`apps`].
pub fn app_path(id: &str) -> String {
    format!("shell:AppsFolder\\{id}")
}

fn program_of(window: HWND) -> Option<(u32, String)> {
    let mut pid = 0;
    // SAFETY: a number to write to; the handle is closed after a call that
    // writes no more than the buffer has.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut text = [0u16; 1024];
        let mut n = text.len() as u32;
        let to = PWSTR(text.as_mut_ptr());
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, to, &mut n);
        let _ = CloseHandle(process);
        read.ok()?;
        Some((pid, String::from_utf16_lossy(&text[..n as usize])))
    }
}

/// The program in front.
pub fn front_program() -> Option<String> {
    // SAFETY: plain call.
    program_of(unsafe { GetForegroundWindow() }).map(|(_, path)| path)
}

/// The windows in view of the program at `exe`, with their process.
fn windows_of(exe: &str) -> Vec<(HWND, u32)> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: the list below, alive through the call.
        unsafe {
            let list = &mut *(list.0 as *mut Vec<HWND>);
            if IsWindowVisible(window).as_bool()
                && GetWindow(window, GW_OWNER).is_ok_and(|w| w.is_invalid())
                || IsWindowVisible(window).as_bool() && GetWindow(window, GW_OWNER).is_err()
            {
                list.push(window);
            }
        }
        true.into()
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: `each` only writes to the list, during the call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
    let same = |w: HWND| {
        let (pid, path) = program_of(w)?;
        path.eq_ignore_ascii_case(exe).then_some((w, pid))
    };
    all.into_iter().filter_map(same).collect()
}

/// Opens it, or brings it in front if it is open already and `front`.
pub fn open_app(id: &str, exe: &str, front: bool) -> std::result::Result<(), String> {
    if id.is_empty() {
        return Ok(());
    }
    if front
        && !exe.is_empty()
        && let Some((window, _)) = windows_of(exe).first()
    {
        // SAFETY: plain calls; a window gone meanwhile is refused.
        let shown = unsafe {
            if IsIconic(*window).as_bool() {
                let _ = ShowWindow(*window, SW_RESTORE);
            }
            // Windows lets a program in front only after a key.
            key(0x12, true);
            key(0x12, false);
            SetForegroundWindow(*window).as_bool()
        };
        if shown {
            return Ok(());
        }
    }
    execute(&app_path(id), "")
}

/// Asks the program at `exe` to close, as with its ×; `force`: at once,
/// losing what is not saved.
pub fn close(exe: &str, force: bool) {
    let exe = exe.trim().trim_matches('"');
    if exe.is_empty() {
        return;
    }
    let windows = windows_of(exe);
    if force {
        let mut pids: Vec<u32> = windows.iter().map(|(_, pid)| *pid).collect();
        pids.sort_unstable();
        pids.dedup();
        for pid in pids {
            // SAFETY: the handle is closed after its only use.
            unsafe {
                if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                    let _ = TerminateProcess(process, 1);
                    let _ = CloseHandle(process);
                }
            }
        }
    } else {
        for (window, _) in windows {
            // SAFETY: plain message.
            let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// Asks programs to quit as Windows does before an update: they save and
/// close by themselves. Whether they are gone after a while.
pub fn quit(pids: &[u32]) -> bool {
    const NOT_THERE: &str = "process not found";
    let ask = || -> std::result::Result<(), String> {
        let mut processes = Vec::new();
        for pid in pids {
            let mut one = RM_UNIQUE_PROCESS {
                dwProcessId: *pid,
                ..Default::default()
            };
            // SAFETY: the handle is closed after its only use, which writes
            // to the live structs given.
            unsafe {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, *pid)
                    .map_err(|_| NOT_THERE)?;
                let mut rest = [Default::default(); 3];
                let [exit, kernel, user] = &mut rest;
                let started = &mut one.ProcessStartTime;
                let read = GetProcessTimes(process, started, exit, kernel, user);
                let _ = CloseHandle(process);
                read.map_err(|e| e.message())?;
            }
            processes.push(one);
        }
        let mut session = 0;
        let mut name = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        // SAFETY: live buffers of the sizes asked for; the session is ended
        // whatever happens.
        unsafe {
            let started = RmStartSession(&mut session, None, PWSTR(name.as_mut_ptr()));
            started.ok().map_err(|e| e.message())?;
            let told = RmRegisterResources(session, None, Some(&processes), None);
            let done = told.ok().and_then(|()| RmShutdown(session, 0, None).ok());
            let _ = RmEndSession(session);
            done.map_err(|e| e.message())
        }
    };
    if pids.is_empty() {
        return true;
    }
    if let Err(e) = ask() {
        tracing::warn!(error = %e, "a program was not asked to quit");
    }
    (0..20).any(|_| {
        std::thread::sleep(Duration::from_millis(250));
        // SAFETY: plain numbers; a handle that opens is closed.
        let there = |pid: &u32| unsafe {
            // Whoever still holds a handle keeps it there, but it is over.
            const RUNNING: u32 = 259;
            let mut code = 0;
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, *pid).is_ok_and(|p| {
                let told = GetExitCodeProcess(p, &mut code);
                let _ = CloseHandle(p);
                told.is_ok() && code == RUNNING
            })
        };
        !pids.iter().any(there)
    })
}

/// Ends programs that did not quit when asked: only when the user wants them
/// closed. Whether they could be ended.
pub fn end(pids: &[u32]) -> bool {
    pids.iter().all(|pid| {
        // SAFETY: the handle is closed after its only use.
        let ended = unsafe {
            OpenProcess(PROCESS_TERMINATE, false, *pid).and_then(|process| {
                let ended = TerminateProcess(process, 1);
                let _ = CloseHandle(process);
                ended
            })
        };
        if let Err(e) = &ended {
            tracing::warn!(error = %e, "a program was not ended");
        }
        ended.is_ok()
    })
}

/// Clicks on the window with that title leave the one in front where it
/// is; false if there is no such window yet.
pub fn never_in_front(title: &str) -> bool {
    // SAFETY: plain calls on a window of this app.
    unsafe {
        let Ok(window) = FindWindowW(None, &HSTRING::from(title)) else {
            return false;
        };
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "closes Elgato's program"]
    fn the_program_of_elgato_quits_when_asked() {
        let pids = device::streamdeck::elgato_program();
        println!("{} processes", pids.len());
        assert!(quit(&pids));
        assert!(device::streamdeck::elgato_program().is_empty());
    }

    #[test]
    fn shortcuts_have_names() {
        let s = Shortcut {
            modifiers: 1 | 2,
            key: 0x7C,
        };
        assert_eq!(shortcut_name(s), "Ctrl + Shift + F13");
        assert_eq!(shortcut_name(Shortcut::default()), "");
        assert!(!key_name(0x20).is_empty());
    }

    #[test]
    fn addresses_are_completed() {
        assert_eq!(full_address(" example.com "), "https://example.com");
        assert_eq!(full_address("http://a.b"), "http://a.b");
        assert_eq!(full_address("steam://run/1"), "steam://run/1");
        assert_eq!(full_address(""), "");
    }

    #[test]
    fn programs_are_listed_with_their_pictures() {
        std::thread::spawn(|| {
            start_thread();
            let all = apps().unwrap();
            assert!(!all.is_empty());
            assert!(all.iter().any(|a| !a.exe.is_empty()));
            let one = &all[0];
            let picture = icon(&app_path(&one.id)).expect("a picture");
            assert_eq!(picture.width(), 256);
        })
        .join()
        .unwrap();
    }
}
