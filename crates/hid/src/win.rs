//! Win32 implementation (cfgmgr32 + hid.dll). Read-only: see the crate docs.

use crate::{
    Enumeration, HidError, HidInterface, HotplugAction, HotplugEvent, OPEN_ACCESS, Skipped,
    parse_instance_id,
};
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_DevNode_PropertyW,
    CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW,
    CM_Get_Device_Interface_PropertyW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
    CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_EVENT_DATA_0_0,
    CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CM_Register_Notification,
    CM_Unregister_Notification, CR_BUFFER_SMALL, CR_SUCCESS, HCMNOTIFICATION,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetAttributes,
    HidD_GetHidGuid, HidD_GetManufacturerString, HidD_GetPreparsedData, HidD_GetProductString,
    HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPKEY_Device_InstanceId, DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING,
    DEVPROPTYPE,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, DEVPROPKEY, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::core::GUID;

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub(crate) fn format_guid(g: &GUID) -> String {
    let d = g.data4;
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

fn hid_guid() -> GUID {
    let mut guid = GUID {
        data1: 0,
        data2: 0,
        data3: 0,
        data4: [0; 8],
    };
    // SAFETY: `guid` is a valid, writable GUID.
    unsafe { HidD_GetHidGuid(&mut guid) };
    guid
}

/// Paths of all present HID device interfaces.
fn interface_paths(class: &GUID) -> Result<Vec<String>, HidError> {
    loop {
        let mut len = 0u32;
        // SAFETY: valid out-pointer and GUID; null device ID means "all devices".
        let cr = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &mut len,
                class,
                std::ptr::null(),
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if cr != CR_SUCCESS {
            return Err(HidError::ConfigManager {
                call: "CM_Get_Device_Interface_List_SizeW",
                code: cr,
            });
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` holds `len` UTF-16 units, as passed.
        let cr = unsafe {
            CM_Get_Device_Interface_ListW(
                class,
                std::ptr::null(),
                buf.as_mut_ptr(),
                len,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if cr == CR_BUFFER_SMALL {
            continue; // a device arrived between the two calls
        }
        if cr != CR_SUCCESS {
            return Err(HidError::ConfigManager {
                call: "CM_Get_Device_Interface_ListW",
                code: cr,
            });
        }
        // Multi-string: entries separated by NUL, terminated by an empty entry.
        return Ok(buf
            .split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect());
    }
}

/// Reads a device property into a byte buffer; `None` if absent or of another type.
pub(crate) fn read_property(
    getter: impl Fn(*mut DEVPROPTYPE, *mut u8, *mut u32) -> u32,
    expected: DEVPROPTYPE,
) -> Option<Vec<u8>> {
    let mut ty: DEVPROPTYPE = 0;
    let mut size = 0u32;
    let cr = getter(&mut ty, std::ptr::null_mut(), &mut size);
    if cr != CR_BUFFER_SMALL || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let cr = getter(&mut ty, buf.as_mut_ptr(), &mut size);
    (cr == CR_SUCCESS && ty == expected).then_some(buf)
}

pub(crate) fn utf16_bytes_to_string(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    from_wide(&units)
}

fn interface_instance_id(path_w: &[u16]) -> Option<String> {
    let key: DEVPROPKEY = DEVPKEY_Device_InstanceId;
    read_property(
        |ty, buf, size| {
            // SAFETY: `path_w` is NUL-terminated; `buf`/`size` describe a valid buffer
            // (or null with size 0 for the size query).
            unsafe { CM_Get_Device_Interface_PropertyW(path_w.as_ptr(), &key, ty, buf, size, 0) }
        },
        DEVPROP_TYPE_STRING,
    )
    .map(|b| utf16_bytes_to_string(&b))
}

fn container_id(instance_id: &str) -> Option<String> {
    let id_w = wide(instance_id);
    let mut devinst = 0u32;
    // SAFETY: valid out-pointer and NUL-terminated instance ID.
    let cr = unsafe { CM_Locate_DevNodeW(&mut devinst, id_w.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
    if cr != CR_SUCCESS {
        return None;
    }
    let key: DEVPROPKEY = DEVPKEY_Device_ContainerId;
    let bytes = read_property(
        |ty, buf, size| {
            // SAFETY: `devinst` comes from CM_Locate_DevNodeW; buffer as above.
            unsafe { CM_Get_DevNode_PropertyW(devinst, &key, ty, buf, size, 0) }
        },
        DEVPROP_TYPE_GUID,
    )?;
    if bytes.len() < size_of::<GUID>() {
        return None;
    }
    let guid = GUID {
        data1: u32::from_le_bytes(bytes[0..4].try_into().ok()?),
        data2: u16::from_le_bytes(bytes[4..6].try_into().ok()?),
        data3: u16::from_le_bytes(bytes[6..8].try_into().ok()?),
        data4: bytes[8..16].try_into().ok()?,
    };
    Some(format_guid(&guid))
}

/// Handle opened with access 0 (metadata only), closed on drop.
struct MetadataHandle(HANDLE);

impl MetadataHandle {
    fn open(path_w: &[u16]) -> Result<Self, String> {
        // SAFETY: `path_w` is NUL-terminated; other arguments are plain values.
        let h = unsafe {
            CreateFileW(
                path_w.as_ptr(),
                OPEN_ACCESS,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if h == INVALID_HANDLE_VALUE {
            // SAFETY: no preconditions.
            let err = unsafe { GetLastError() };
            Err(format!("CreateFileW error {err}"))
        } else {
            Ok(Self(h))
        }
    }

    fn string(
        &self,
        getter: unsafe extern "system" fn(HANDLE, *mut c_void, u32) -> u8,
    ) -> Option<String> {
        // HID strings are limited to 126 characters + NUL by the USB specification.
        let mut buf = [0u16; 128];
        // SAFETY: valid handle; buffer length given in bytes.
        let ok = unsafe {
            getter(
                self.0,
                buf.as_mut_ptr().cast(),
                (buf.len() * size_of::<u16>()) as u32,
            )
        };
        let s = from_wide(&buf);
        (ok != 0 && !s.trim().is_empty()).then(|| s.trim().to_owned())
    }
}

impl Drop for MetadataHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by CreateFileW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn inspect(path: &str) -> Result<HidInterface, String> {
    let path_w = wide(path);
    let instance_id = interface_instance_id(&path_w).unwrap_or_default();
    let handle = MetadataHandle::open(&path_w)?;

    let mut attrs = HIDD_ATTRIBUTES {
        Size: size_of::<HIDD_ATTRIBUTES>() as u32,
        VendorID: 0,
        ProductID: 0,
        VersionNumber: 0,
    };
    // SAFETY: valid handle and attribute struct with `Size` set.
    if unsafe { HidD_GetAttributes(handle.0, &mut attrs) } == 0 {
        return Err("HidD_GetAttributes failed".into());
    }

    let mut preparsed: PHIDP_PREPARSED_DATA = 0;
    // SAFETY: valid handle and out-pointer.
    if unsafe { HidD_GetPreparsedData(handle.0, &mut preparsed) } == 0 {
        return Err("HidD_GetPreparsedData failed".into());
    }
    let mut caps = HIDP_CAPS::default();
    // SAFETY: `preparsed` was just obtained and is freed right after.
    let status = unsafe { HidP_GetCaps(preparsed, &mut caps) };
    // SAFETY: `preparsed` came from HidD_GetPreparsedData and is freed once.
    unsafe { HidD_FreePreparsedData(preparsed) };
    if status != HIDP_STATUS_SUCCESS {
        return Err(format!("HidP_GetCaps status {status:#x}"));
    }

    let info = parse_instance_id(&instance_id);
    let function_driver = if instance_id.is_empty() {
        None
    } else {
        crate::pnp::function_driver(&instance_id)
    };
    Ok(HidInterface {
        path: path.to_owned(),
        container_id: if instance_id.is_empty() {
            None
        } else {
            container_id(&instance_id)
        },
        instance_id,
        vendor_id: attrs.VendorID,
        product_id: attrs.ProductID,
        release: attrs.VersionNumber,
        usage_page: caps.UsagePage,
        usage: caps.Usage,
        input_len: caps.InputReportByteLength,
        output_len: caps.OutputReportByteLength,
        feature_len: caps.FeatureReportByteLength,
        manufacturer: handle.string(HidD_GetManufacturerString),
        product: handle.string(HidD_GetProductString),
        bus: info.bus,
        interface_number: info.interface_number,
        collection: info.collection,
        function_driver,
    })
}

pub(crate) fn enumerate() -> Result<Enumeration, HidError> {
    let mut out = Enumeration::default();
    for path in interface_paths(&hid_guid())? {
        match inspect(&path) {
            Ok(iface) => out.interfaces.push(iface),
            Err(reason) => {
                tracing::debug!(%path, %reason, "HID interface skipped");
                out.skipped.push(Skipped { path, reason });
            }
        }
    }
    Ok(out)
}

type Callback = Box<dyn Fn(HotplugEvent) + Send + Sync>;

/// Registered CM notification; the boxed callback lives until unregistration.
pub(crate) struct Notification {
    handle: HCMNOTIFICATION,
    context: *mut Callback,
}

// SAFETY: the handle is only used to unregister, and the callback is Send + Sync.
unsafe impl Send for Notification {}

impl Notification {
    pub(crate) fn register(callback: Callback) -> Result<Self, HidError> {
        let context = Box::into_raw(Box::new(callback));
        // SAFETY: CM_NOTIFY_FILTER is plain data; zero is a valid initial state.
        let mut filter: CM_NOTIFY_FILTER = unsafe { std::mem::zeroed() };
        filter.cbSize = size_of::<CM_NOTIFY_FILTER>() as u32;
        filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
        filter.u.DeviceInterface.ClassGuid = hid_guid();
        let mut handle: HCMNOTIFICATION = std::ptr::null_mut();
        // SAFETY: filter and out-pointer are valid; `context` stays alive until Drop,
        // which unregisters (waiting for running callbacks) before freeing it.
        let cr = unsafe {
            CM_Register_Notification(
                &filter,
                context as *const c_void,
                Some(on_notify),
                &mut handle,
            )
        };
        if cr != CR_SUCCESS {
            // SAFETY: registration failed, so nothing else references `context`.
            drop(unsafe { Box::from_raw(context) });
            return Err(HidError::ConfigManager {
                call: "CM_Register_Notification",
                code: cr,
            });
        }
        Ok(Self { handle, context })
    }
}

impl Drop for Notification {
    fn drop(&mut self) {
        // SAFETY: `handle` is a live registration. CM_Unregister_Notification waits
        // for in-flight callbacks, after which `context` is no longer used.
        unsafe {
            CM_Unregister_Notification(self.handle);
            drop(Box::from_raw(self.context));
        }
    }
}

unsafe extern "system" fn on_notify(
    _handle: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    data: *const CM_NOTIFY_EVENT_DATA,
    data_size: u32,
) -> u32 {
    let action = match action {
        CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL => HotplugAction::Arrival,
        CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL => HotplugAction::Removal,
        _ => return 0,
    };
    let link_offset =
        offset_of!(CM_NOTIFY_EVENT_DATA, u) + offset_of!(CM_NOTIFY_EVENT_DATA_0_0, SymbolicLink);
    let path = if data.is_null() || (data_size as usize) <= link_offset {
        String::new()
    } else {
        let units = (data_size as usize - link_offset) / size_of::<u16>();
        // SAFETY: Windows guarantees `data_size` bytes at `data`; the symbolic link
        // occupies the tail of the structure.
        let link = unsafe {
            std::slice::from_raw_parts(data.cast::<u8>().add(link_offset).cast::<u16>(), units)
        };
        from_wide(link)
    };
    // SAFETY: `context` is the `Box<Callback>` registered above, alive until unregistration.
    let callback = unsafe { &*(context as *const Callback) };
    callback(HotplugEvent { action, path });
    0
}
