//! Read-only process listing (Toolhelp snapshot).

use crate::ProcessInfo;
use crate::win::from_wide;
use std::mem::size_of;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Full path of a process image, if the process can be queried.
fn image_path(pid: u32) -> Option<String> {
    // SAFETY: plain values; PROCESS_QUERY_LIMITED_INFORMATION grants no control
    // over the process (it cannot be modified, suspended or terminated).
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return None;
    }
    let h = OwnedHandle(h);
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: valid handle and buffer of `len` UTF-16 units.
    let ok =
        unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

pub(crate) fn find(names: &[&str]) -> Vec<ProcessInfo> {
    // SAFETY: plain values.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let snap = OwnedHandle(snap);
    // SAFETY: PROCESSENTRY32W is plain data; zero is valid before setting dwSize.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut out = Vec::new();
    // SAFETY: valid snapshot handle and entry with dwSize set.
    let mut more = unsafe { Process32FirstW(snap.0, &mut entry) } != 0;
    while more {
        let name = from_wide(&entry.szExeFile);
        if names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            out.push(ProcessInfo {
                pid: entry.th32ProcessID,
                path: image_path(entry.th32ProcessID),
                name,
            });
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snap.0, &mut entry) } != 0;
    }
    out
}
