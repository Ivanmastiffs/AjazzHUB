//! Opening Cygnus while it already runs (from the Start menu, the desktop
//! shortcut or the exe) brings the running window up instead of doing
//! nothing: the new copy sets a named event, the running one waits on it.

use eframe::egui;
use std::sync::mpsc::{Receiver, channel};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

/// Session-local, like the single-instance lock.
fn event_name(id: &str) -> Vec<u16> {
    format!("Local\\{}-show", id)
        .encode_utf16()
        .chain(Some(0))
        .collect()
}

/// In the new copy: asks the running one to show its window. The running
/// one may take the foreground, which Windows otherwise refuses it. `id` is
/// the running app's: the current one or the old one.
pub fn signal_running(id: &str) {
    let name = event_name(id);
    // SAFETY: plain Win32 calls on a NUL-terminated name; the handle is
    // closed before returning.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if event.is_null() {
            tracing::warn!("running copy not reachable: its window stays as it is");
            return;
        }
        SetEvent(event);
        CloseHandle(event);
    }
}

/// In the running copy: one message each time another copy is opened,
/// waking the UI.
pub fn listen(ctx: egui::Context) -> Option<Receiver<()>> {
    let name = event_name(hub_core::APP_ID);
    // SAFETY: auto-reset event, no security attributes, NUL-terminated name.
    let event: HANDLE = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if event.is_null() {
        tracing::warn!("cannot create the show event: a second launch will not show the window");
        return None;
    }
    let event = event as usize;
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("activation".into())
        .spawn(move || {
            loop {
                // SAFETY: the event lives as long as the process.
                if unsafe { WaitForSingleObject(event as HANDLE, INFINITE) } != 0 {
                    break;
                }
                if tx.send(()).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        })
        .ok()?;
    Some(rx)
}
