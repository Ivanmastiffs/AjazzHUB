//! The library installed with TC-Helicon's driver (`goxlr_audioapi_x64.dll`),
//! loaded while running. Signatures as in GoXLR Utility 1.2.4.

use crate::protocol::{PRODUCT_MINI, VENDOR};
use crate::{Error, Result};
use std::ffi::{CStr, c_char};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

const REGISTRY_KEY: &str =
    r"SOFTWARE\Classes\CLSID\{024D0372-641F-4B7B-8140-F4DFE458C982}\InprocServer32";
const DEFAULT_PATH: &str =
    r"C:\Program Files\TC-HELICON\GoXLR_Audio_Driver\W10_x64\goxlr_audioapi_x64.dll";

/// Status of `TUSBAUDIO_ReadDeviceNotification` when the queue is empty.
const NO_MORE_NOTIFICATIONS: u32 = 0xEE00_0022;
/// Where the driver writes how many bytes went through.
const COUNT_BUFFER: usize = 64;

#[repr(C)]
struct ApiVersion {
    major: u16,
    minor: u16,
}

#[repr(C)]
#[derive(Default)]
struct DriverInfo {
    api_major: u32,
    api_minor: u32,
    major: u32,
    minor: u32,
    patch: u32,
    flags: u32,
}

#[repr(C)]
struct Properties {
    vendor: i32,
    product: i32,
    revision: i32,
    serial: [u16; 128],
    manufacturer: [u16; 128],
    model: [u16; 128],
    unknown: i32,
    unknown_text: [u16; 128],
}

type Plain = unsafe extern "C" fn() -> u32;
type GetApiVersion = unsafe extern "C" fn() -> ApiVersion;
type GetDriverInfo = unsafe extern "C" fn(*mut DriverInfo) -> u32;
type OpenByIndex = unsafe extern "C" fn(u32, *mut u32) -> u32;
type GetProperties = unsafe extern "C" fn(u32, *mut Properties) -> u32;
type VendorOut =
    unsafe extern "C" fn(u32, u32, u32, u32, u32, u16, u16, *const u8, *mut u8, u32) -> u32;
type VendorIn =
    unsafe extern "C" fn(u32, u32, u32, u32, u32, u16, u16, *mut u8, *mut u8, u32) -> u32;
type RegisterNotification = unsafe extern "C" fn(u32, u32, HANDLE, u32) -> u32;
type ReadNotification = unsafe extern "C" fn(u32, *mut u32, *mut u8, u32, *mut u32) -> u32;
type StatusText = unsafe extern "C" fn(u32) -> *const c_char;
type Close = unsafe extern "C" fn(u32) -> u32;

pub struct Driver {
    api_version: GetApiVersion,
    driver_info: Option<GetDriverInfo>,
    enumerate: Plain,
    count: Plain,
    open: OpenByIndex,
    properties: GetProperties,
    vendor_out: VendorOut,
    vendor_in: VendorIn,
    register: RegisterNotification,
    read_notification: ReadNotification,
    status_text: StatusText,
    close: Close,
}

/// Version of the installed driver, "5.12.0".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version(pub String);

/// The boards found, without having sent them anything.
#[derive(Debug)]
pub struct Found {
    pub driver: Option<Version>,
    /// Number of GoXLR Mini connected.
    pub minis: usize,
}

/// Whether TC-Helicon's driver is installed.
pub fn has_driver() -> bool {
    library_path().exists()
}

/// Looks for a GoXLR Mini. The driver is asked for the USB ids only.
/// Not while a [`crate::Session`] is open: it would end it.
pub fn find() -> Result<Found> {
    let driver = Driver::get()?;
    Ok(Found {
        driver: driver.version(),
        minis: driver.minis().len(),
    })
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Only the machine-wide registration is read: a per-user one could be
/// written by any program.
fn library_path() -> PathBuf {
    let key = wide(REGISTRY_KEY);
    let mut text = [0u16; 512];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: `key` ends with a zero, `bytes` is the size of `text`.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            std::ptr::null(),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status == 0 {
        let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
        let path = PathBuf::from(String::from_utf16_lossy(&text[..end]));
        if path.is_absolute() && path.exists() {
            return path;
        }
    }
    PathBuf::from(DEFAULT_PATH)
}

impl Driver {
    /// Loaded once, and kept for the life of the program. When it is not
    /// there the next call looks again: it may be installed meanwhile.
    pub fn get() -> Result<&'static Driver> {
        static DRIVER: OnceLock<Driver> = OnceLock::new();
        if let Some(driver) = DRIVER.get() {
            return Ok(driver);
        }
        let driver = Self::load()?;
        Ok(DRIVER.get_or_init(|| driver))
    }

    fn load() -> Result<Self> {
        let path = library_path();
        if !path.exists() {
            return Err(Error::NoDriver);
        }
        let name = wide(&path.to_string_lossy());
        // SAFETY: `name` ends with a zero; the library is the driver's own,
        // and it is never unloaded.
        let library = unsafe {
            LoadLibraryExW(
                name.as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if library.is_null() {
            return Err(Error::Driver(std::io::Error::last_os_error().to_string()));
        }
        macro_rules! function {
            ($name:literal, $type:ty) => {{
                // SAFETY: the name ends with a zero, and the type is the
                // signature of that function in the driver's library.
                unsafe {
                    GetProcAddress(library, concat!($name, "\0").as_ptr()).map(|f| {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, $type>(f)
                    })
                }
            }};
        }
        macro_rules! needed {
            ($name:literal, $type:ty) => {
                function!($name, $type).ok_or(Error::MissingFunction($name))?
            };
        }
        let driver = Self {
            api_version: needed!("TUSBAUDIO_GetApiVersion", GetApiVersion),
            driver_info: function!("TUSBAUDIO_GetDriverInfo", GetDriverInfo),
            enumerate: needed!("TUSBAUDIO_EnumerateDevices", Plain),
            count: needed!("TUSBAUDIO_GetDeviceCount", Plain),
            open: needed!("TUSBAUDIO_OpenDeviceByIndex", OpenByIndex),
            properties: needed!("TUSBAUDIO_GetDeviceProperties", GetProperties),
            vendor_out: needed!("TUSBAUDIO_ClassVendorRequestOut", VendorOut),
            vendor_in: needed!("TUSBAUDIO_ClassVendorRequestIn", VendorIn),
            register: needed!("TUSBAUDIO_RegisterDeviceNotification", RegisterNotification),
            read_notification: needed!("TUSBAUDIO_ReadDeviceNotification", ReadNotification),
            status_text: needed!("TUSBAUDIO_StatusCodeStringA", StatusText),
            close: needed!("TUSBAUDIO_CloseDevice", Close),
        };
        // SAFETY: takes nothing, returns two numbers.
        let ApiVersion { major, minor } = unsafe { (driver.api_version)() };
        if !matches!((major, minor), (7 | 11 | 12, 5)) {
            // Another version may have other signatures: do not guess.
            return Err(Error::Driver(format!("version {major}.{minor} not known")));
        }
        tracing::info!(major, minor, "GoXLR driver loaded");
        Ok(driver)
    }

    fn check(&self, status: u32) -> Result<()> {
        if status == 0 {
            return Ok(());
        }
        // SAFETY: returns a constant text, or null.
        let text = unsafe { (self.status_text)(status) };
        Err(Error::Driver(if text.is_null() {
            format!("{status:#010X}")
        } else {
            // SAFETY: not null, and it ends with a zero.
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        }))
    }

    fn version(&self) -> Option<Version> {
        let mut info = DriverInfo::default();
        // SAFETY: `info` has the layout the function fills.
        let status = unsafe { (self.driver_info?)(&mut info) };
        (status == 0).then(|| Version(format!("{}.{}.{}", info.major, info.minor, info.patch)))
    }

    /// Position in the driver's list of each GoXLR Mini.
    fn minis(&'static self) -> Vec<u32> {
        // SAFETY: both take nothing and return a number.
        let count = unsafe {
            (self.enumerate)();
            (self.count)()
        };
        (0..count)
            .filter(|index| {
                self.open(*index)
                    .and_then(|handle| handle.ids())
                    .is_ok_and(|ids| ids == (VENDOR, PRODUCT_MINI))
            })
            .collect()
    }

    fn open(&'static self, index: u32) -> Result<Handle> {
        let mut raw = 0;
        // SAFETY: `raw` receives the handle.
        self.check(unsafe { (self.open)(index, &mut raw) })?;
        Ok(Handle { driver: self, raw })
    }

    /// Opens the first GoXLR Mini twice: for the requests and for the
    /// notifications. Both after one search only: looking for the boards
    /// again makes the handles already open invalid.
    pub fn open_mini(&'static self) -> Result<(Handle, Handle)> {
        let index = *self.minis().first().ok_or(Error::NoDevice)?;
        Ok((self.open(index)?, self.open(index)?))
    }
}

/// An open board, closed when dropped.
pub struct Handle {
    driver: &'static Driver,
    raw: u32,
}

impl Handle {
    fn ids(&self) -> Result<(i32, i32)> {
        let mut p = Properties {
            vendor: 0,
            product: 0,
            revision: 0,
            serial: [0; 128],
            manufacturer: [0; 128],
            model: [0; 128],
            unknown: 0,
            unknown_text: [0; 128],
        };
        // SAFETY: `p` has the layout the function fills.
        let status = unsafe { (self.driver.properties)(self.raw, &mut p) };
        self.driver.check(status)?;
        Ok((p.vendor, p.product))
    }

    pub fn write(&self, request: u8, data: &[u8]) -> Result<()> {
        let length = u16::try_from(data.len()).map_err(|_| Error::BadAnswer("too long"))?;
        let mut count = [0u8; COUNT_BUFFER];
        // SAFETY: `length` is the size of `data`, `count` has the size given.
        self.driver.check(unsafe {
            (self.driver.vendor_out)(
                self.raw,
                1,
                0,
                request.into(),
                0,
                0,
                length,
                data.as_ptr(),
                count.as_mut_ptr(),
                COUNT_BUFFER as u32,
            )
        })
    }

    pub fn read(&self, request: u8, length: u16) -> Result<Vec<u8>> {
        let mut data = vec![0u8; length.into()];
        let mut count = [0u8; COUNT_BUFFER];
        // SAFETY: `data` is `length` bytes long, `count` has the size given.
        self.driver.check(unsafe {
            (self.driver.vendor_in)(
                self.raw,
                1,
                0,
                request.into(),
                0,
                0,
                length,
                data.as_mut_ptr(),
                count.as_mut_ptr(),
                COUNT_BUFFER as u32,
            )
        })?;
        let read = u32::from_le_bytes([count[0], count[1], count[2], count[3]]);
        // `truncate` never makes it longer, whatever the driver says.
        data.truncate(read as usize);
        Ok(data)
    }

    /// `event` is set by Windows whenever the board has something to say.
    pub fn notify(&self, event: HANDLE) -> Result<()> {
        // SAFETY: the caller keeps `event` open longer than this handle.
        self.driver
            .check(unsafe { (self.driver.register)(self.raw, u32::MAX, event, 0) })
    }

    /// The next notification in the queue, `None` when it is empty.
    pub fn notification(&self) -> Result<Option<Vec<u8>>> {
        let mut kind = 0;
        let mut data = vec![0u8; 1024];
        let mut length = 0;
        // SAFETY: `data` has the size given, the others receive a number.
        let status = unsafe {
            (self.driver.read_notification)(
                self.raw,
                &mut kind,
                data.as_mut_ptr(),
                data.len() as u32,
                &mut length,
            )
        };
        if status == NO_MORE_NOTIFICATIONS {
            return Ok(None);
        }
        self.driver.check(status)?;
        data.truncate(length as usize);
        Ok(Some(data))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: opened by `Driver::open`, and closed only here.
        unsafe { (self.driver.close)(self.raw) };
    }
}
