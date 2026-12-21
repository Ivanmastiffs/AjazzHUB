//! Keeps the main window out of sight while it starts hidden.
//!
//! eframe shows the window after painting the first frame, whatever the
//! viewport asked for, and the app can only hide it again afterwards. Until
//! the user opens it, the window is cloaked: Windows' compositor draws
//! nothing of it, not even its taskbar button. The cloak is a compositor
//! attribute, so winit, which rewrites the window styles whenever it shows
//! or hides the window, leaves it alone.
//!
//! Both calls run on the thread that created the window (eframe's main
//! thread), which is how the window is found.

use hub_core::APP_NAME;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowTextW};

/// Cloaks the main window (`true`) or uncloaks it (`false`).
pub fn set(on: bool) {
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into the Vec passed through `lparam`,
    // which outlives the call.
    unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(collect),
            &mut windows as *mut Vec<HWND> as LPARAM,
        );
    }
    for hwnd in windows.into_iter().filter(|&h| is_main_window(h)) {
        let cloak: i32 = on.into();
        // SAFETY: `hwnd` is a live window of this thread; the value is a BOOL.
        let hr = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK as u32,
                (&cloak as *const i32).cast(),
                size_of::<i32>() as u32,
            )
        };
        if hr < 0 {
            tracing::warn!(hr, on, "main window cloak not changed");
        }
    }
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: `lparam` is the Vec given by `set`.
    let windows = unsafe { &mut *(lparam as *mut Vec<HWND>) };
    windows.push(hwnd);
    1
}

/// The window titled with the app's name.
fn is_main_window(hwnd: HWND) -> bool {
    let mut title = [0u16; 64];
    // SAFETY: the buffer length is passed with it.
    let len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
    len > 0 && String::from_utf16_lossy(&title[..len as usize]) == APP_NAME
}
