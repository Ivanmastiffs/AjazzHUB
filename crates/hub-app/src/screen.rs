//! The screen as Ambilight sees it: the primary screen cut into the
//! `row_col` grid of the keys (18 columns, 6 rows), each cell its average
//! colour. Capture of 2026-12-19: a white strip over part of a cell lights
//! its key in proportion to the area covered, at full scale (`FF`).

use hub_protocol::ops::effects::{SCREEN_CELLS, SCREEN_COLS, SCREEN_ROWS};
use std::ffi::c_void;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, GetDC, HALFTONE, ReleaseDC, SRCCOPY, SelectObject,
    SetBrushOrgEx, SetStretchBltMode, StretchBlt,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

/// The average colour of each grid cell, row by row from the top left;
/// `None` if the screen cannot be read (locked workstation, no desktop).
pub fn grid() -> Option<[[u8; 3]; SCREEN_CELLS]> {
    let cols = SCREEN_COLS as i32;
    let rows = SCREEN_ROWS as i32;
    // SAFETY: plain GDI calls on handles created here and released before
    // returning; the DIB bits are read only while the bitmap is alive.
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return None;
        }
        let mem = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: cols,
            // Negative: top-down rows.
            biHeight: -rows,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            mem,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        let mut out = None;
        if !mem.is_null() && !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(mem, bitmap);
            // Halftone averages the source pixels of each cell.
            SetStretchBltMode(mem, HALFTONE);
            SetBrushOrgEx(mem, 0, 0, std::ptr::null_mut());
            if StretchBlt(mem, 0, 0, cols, rows, screen, 0, 0, w, h, SRCCOPY) != 0 {
                GdiFlush();
                let px = std::slice::from_raw_parts(bits as *const u8, SCREEN_CELLS * 4);
                // BGRA.
                out = Some(std::array::from_fn(|i| {
                    [px[i * 4 + 2], px[i * 4 + 1], px[i * 4]]
                }));
            }
            SelectObject(mem, old);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !mem.is_null() {
            DeleteDC(mem);
        }
        ReleaseDC(std::ptr::null_mut(), screen);
        out
    }
}
