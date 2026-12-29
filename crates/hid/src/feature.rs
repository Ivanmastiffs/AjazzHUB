//! Read/write handle for feature reports (Win32). The only code that can
//! change a device: see [`crate::FeatureChannel`].

use crate::win::wide;
use windows_sys::Win32::Devices::HumanInterfaceDevice::{HidD_GetFeature, HidD_SetFeature};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

pub(crate) struct Handle(HANDLE);

// SAFETY: a HID file handle may be used from any thread; the owner serialises access (&mut self).
unsafe impl Send for Handle {}

fn last_error(call: &str) -> String {
    // SAFETY: no preconditions.
    let code = unsafe { GetLastError() };
    format!("{call} error {code}")
}

impl Handle {
    pub(crate) fn open(path: &str) -> Result<Self, String> {
        let path_w = wide(path);
        // SAFETY: `path_w` is NUL-terminated; other arguments are plain values.
        let h = unsafe {
            CreateFileW(
                path_w.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if h == INVALID_HANDLE_VALUE {
            Err(last_error("CreateFileW"))
        } else {
            Ok(Self(h))
        }
    }

    pub(crate) fn set_feature(&mut self, report: &mut [u8]) -> Result<(), String> {
        // SAFETY: valid handle; `report` is a live buffer of the given length.
        let ok =
            unsafe { HidD_SetFeature(self.0, report.as_mut_ptr().cast(), report.len() as u32) };
        if ok == 0 {
            Err(last_error("HidD_SetFeature"))
        } else {
            Ok(())
        }
    }

    pub(crate) fn get_feature(&mut self, report: &mut [u8]) -> Result<(), String> {
        // SAFETY: valid handle; `report` is a live, writable buffer of the given length.
        let ok =
            unsafe { HidD_GetFeature(self.0, report.as_mut_ptr().cast(), report.len() as u32) };
        if ok == 0 {
            Err(last_error("HidD_GetFeature"))
        } else {
            Ok(())
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by CreateFileW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

pub(crate) fn local_time() -> crate::LocalTime {
    // SAFETY: GetLocalTime only writes the returned struct.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    crate::LocalTime {
        year: t.wYear,
        month: t.wMonth as u8,
        day: t.wDay as u8,
        hour: t.wHour as u8,
        minute: t.wMinute as u8,
        second: t.wSecond as u8,
    }
}
