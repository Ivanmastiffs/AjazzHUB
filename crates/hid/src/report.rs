//! Output/input report handle with timeouts (overlapped I/O). See [`crate::ReportChannel`].

use crate::win::wide;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

pub(crate) enum IoError {
    Timeout,
    Os(String),
}

fn last_error(call: &str) -> String {
    // SAFETY: no preconditions.
    let code = unsafe { GetLastError() };
    format!("{call} error {code}")
}

pub(crate) struct Handle {
    file: HANDLE,
    event: HANDLE,
}

// SAFETY: both handles may be used from any thread; the owner serialises access (&mut self).
unsafe impl Send for Handle {}

impl Handle {
    pub(crate) fn open(path: &str) -> Result<Self, String> {
        let path_w = wide(path);
        // SAFETY: `path_w` is NUL-terminated; other arguments are plain values.
        let file = unsafe {
            CreateFileW(
                path_w.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if file == INVALID_HANDLE_VALUE {
            return Err(last_error("CreateFileW"));
        }
        // Manual-reset event, initially non-signalled, unnamed.
        // SAFETY: plain arguments; null attributes and name are allowed.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            let e = last_error("CreateEventW");
            // SAFETY: `file` was just opened and is closed once.
            unsafe { CloseHandle(file) };
            return Err(e);
        }
        Ok(Self { file, event })
    }

    /// Runs one overlapped transfer to completion or cancels it after `timeout`.
    /// Returns the number of bytes transferred.
    ///
    /// # Safety
    /// `start` must start an overlapped operation on `self.file` with the given
    /// OVERLAPPED and a buffer that outlives this call.
    unsafe fn transfer(
        &mut self,
        timeout: Duration,
        call: &str,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32,
    ) -> Result<usize, IoError> {
        // SAFETY: OVERLAPPED is plain data; zero is its documented initial state.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = self.event;
        let started = start(self.file, &mut ov);
        if started == 0 {
            // SAFETY: no preconditions.
            let code = unsafe { GetLastError() };
            if code != ERROR_IO_PENDING {
                return Err(IoError::Os(format!("{call} error {code}")));
            }
            let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
            // SAFETY: `self.event` is a valid event handle.
            let wait = unsafe { WaitForSingleObject(self.event, ms) };
            if wait == WAIT_TIMEOUT {
                // Cancel, then wait for the cancellation so `ov` and the buffer
                // are no longer used by the system when this frame returns.
                let mut n = 0u32;
                // SAFETY: `ov` is the pending operation on `self.file`.
                let done = unsafe {
                    CancelIoEx(self.file, &ov);
                    GetOverlappedResult(self.file, &ov, &mut n, 1)
                };
                // It may have ended just before the cancellation: a report
                // that came then is not to be lost.
                return if done != 0 && n > 0 {
                    Ok(n as usize)
                } else {
                    Err(IoError::Timeout)
                };
            }
            if wait != WAIT_OBJECT_0 {
                return Err(IoError::Os(last_error("WaitForSingleObject")));
            }
        }
        let mut n = 0u32;
        // SAFETY: the operation has completed; `ov` is still alive.
        if unsafe { GetOverlappedResult(self.file, &ov, &mut n, 1) } == 0 {
            return Err(IoError::Os(last_error(call)));
        }
        Ok(n as usize)
    }

    pub(crate) fn write(&mut self, report: &[u8], timeout: Duration) -> Result<usize, IoError> {
        let len = report.len() as u32;
        // SAFETY: `report` outlives the call, which waits for completion or cancellation.
        unsafe {
            self.transfer(timeout, "WriteFile", |file, ov| {
                WriteFile(file, report.as_ptr(), len, std::ptr::null_mut(), ov)
            })
        }
    }

    pub(crate) fn read(&mut self, report: &mut [u8], timeout: Duration) -> Result<usize, IoError> {
        let len = report.len() as u32;
        let ptr = report.as_mut_ptr();
        // SAFETY: `report` outlives the call, which waits for completion or cancellation.
        unsafe {
            self.transfer(timeout, "ReadFile", |file, ov| {
                ReadFile(file, ptr, len, std::ptr::null_mut(), ov)
            })
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: both handles were created in `open` and are closed once; no
        // operation is pending because every transfer completes before returning.
        unsafe {
            CloseHandle(self.event);
            CloseHandle(self.file);
        }
    }
}
