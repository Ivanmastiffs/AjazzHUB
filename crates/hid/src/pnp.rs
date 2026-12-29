//! Read-only access to PnP device-node properties (cfgmgr32).
//!
//! These values are kept by Windows; reading them never reaches the device.

use crate::win::{read_property, utf16_bytes_to_string, wide};
use crate::{BleDeviceInfo, DriverInfo, PairedBleDevice, parse_ble_service_id};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_ENUMERATOR, CM_Get_DevNode_PropertyW, CM_Get_Device_ID_List_SizeW,
    CM_Get_Device_ID_ListW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_LOCATE_DEVNODE_PHANTOM,
    CM_Locate_DevNodeW, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_DriverInfPath, DEVPKEY_Device_DriverProvider, DEVPKEY_Device_FriendlyName,
    DEVPKEY_Device_InstanceId, DEVPKEY_Device_ProblemCode, DEVPKEY_Device_Service, DEVPKEY_NAME,
    DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_FILETIME, DEVPROP_TYPE_STRING,
    DEVPROP_TYPE_UINT32, DEVPROPTYPE,
};
use windows_sys::Win32::Foundation::DEVPROPKEY;
use windows_sys::core::GUID;

/// Battery level in percent, set by Windows from the GATT Battery Service
/// (verified in the phase 1 audit: same value Windows Settings shows).
const DEVPKEY_BATTERY_LEVEL: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
/// Time of the last battery update [hypothesis: observed changing with the level].
const DEVPKEY_BATTERY_UPDATED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 7,
};
/// Device connected flag, as used by the Windows Bluetooth settings page
/// [hypothesis to be verified by switching the device off].
const DEVPKEY_IS_CONNECTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
    pid: 15,
};

/// A device node, identified by its `DEVINST`.
#[derive(Clone, Copy)]
pub(crate) struct DevNode(u32);

impl DevNode {
    /// Finds a device node, including one whose device is currently absent.
    pub(crate) fn locate(instance_id: &str) -> Option<Self> {
        let id_w = wide(instance_id);
        let mut devinst = 0u32;
        // SAFETY: valid out-pointer and NUL-terminated instance ID.
        let cr =
            unsafe { CM_Locate_DevNodeW(&mut devinst, id_w.as_ptr(), CM_LOCATE_DEVNODE_PHANTOM) };
        (cr == CR_SUCCESS).then_some(Self(devinst))
    }

    /// Finds the device node of a connected device.
    fn present(instance_id: &str) -> Option<Self> {
        let id_w = wide(instance_id);
        let mut devinst = 0u32;
        // SAFETY: valid out-pointer and NUL-terminated instance ID.
        let cr =
            unsafe { CM_Locate_DevNodeW(&mut devinst, id_w.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
        (cr == CR_SUCCESS).then_some(Self(devinst))
    }

    pub(crate) fn parent(self) -> Option<Self> {
        let mut parent = 0u32;
        // SAFETY: valid out-pointer; `self.0` is a DEVINST from cfgmgr32.
        let cr = unsafe { CM_Get_Parent(&mut parent, self.0, 0) };
        (cr == CR_SUCCESS).then_some(Self(parent))
    }

    pub(crate) fn raw(self, key: &DEVPROPKEY, ty: DEVPROPTYPE) -> Option<Vec<u8>> {
        read_property(
            |t, buf, size| {
                // SAFETY: `self.0` is a DEVINST; `buf`/`size` describe a valid buffer
                // (or null with size 0 for the size query).
                unsafe { CM_Get_DevNode_PropertyW(self.0, key, t, buf, size, 0) }
            },
            ty,
        )
    }

    pub(crate) fn string(self, key: &DEVPROPKEY) -> Option<String> {
        self.raw(key, DEVPROP_TYPE_STRING)
            .map(|b| utf16_bytes_to_string(&b))
            .filter(|s| !s.is_empty())
    }

    fn u32(self, key: &DEVPROPKEY) -> Option<u32> {
        let b = self.raw(key, DEVPROP_TYPE_UINT32)?;
        Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?))
    }

    fn byte(self, key: &DEVPROPKEY) -> Option<u8> {
        self.raw(key, DEVPROP_TYPE_BYTE)?.first().copied()
    }

    fn boolean(self, key: &DEVPROPKEY) -> Option<bool> {
        // DEVPROP_BOOLEAN: 0 = false, 0xFF = true.
        self.raw(key, DEVPROP_TYPE_BOOLEAN)?
            .first()
            .map(|&b| b != 0)
    }

    fn filetime(self, key: &DEVPROPKEY) -> Option<SystemTime> {
        let b = self.raw(key, DEVPROP_TYPE_FILETIME)?;
        let ticks = u64::from_le_bytes(b.get(..8)?.try_into().ok()?);
        filetime_to_system_time(ticks)
    }

    pub(crate) fn instance_id(self) -> Option<String> {
        self.string(&DEVPKEY_Device_InstanceId)
    }

    pub(crate) fn driver(self) -> DriverInfo {
        DriverInfo {
            instance_id: self.instance_id().unwrap_or_default(),
            service: self.string(&DEVPKEY_Device_Service),
            inf: self.string(&DEVPKEY_Device_DriverInfPath),
            provider: self.string(&DEVPKEY_Device_DriverProvider),
            problem_code: self.u32(&DEVPKEY_Device_ProblemCode),
        }
    }
}

/// 100-ns intervals since 1601-01-01 → `SystemTime`.
fn filetime_to_system_time(ticks: u64) -> Option<SystemTime> {
    const UNIX_EPOCH_IN_FILETIME: u64 = 116_444_736_000_000_000;
    let since_unix = ticks.checked_sub(UNIX_EPOCH_IN_FILETIME)?;
    Some(UNIX_EPOCH + Duration::from_nanos(since_unix.checked_mul(100)?))
}

/// Driver of the device node that owns a HID collection (its parent function node).
pub(crate) fn function_driver(collection_instance_id: &str) -> Option<DriverInfo> {
    let parent = DevNode::locate(collection_instance_id)?.parent()?;
    Some(parent.driver())
}

/// Driver of a connected USB device, whether it has one or not.
pub(crate) fn usb_driver(vendor: u16, product: u16) -> Option<DriverInfo> {
    let prefix = format!(r"USB\VID_{vendor:04X}&PID_{product:04X}\");
    device_ids("USB")
        .iter()
        .filter(|id| id.to_ascii_uppercase().starts_with(&prefix))
        .find_map(|id| DevNode::present(id))
        .map(DevNode::driver)
}

/// Walks up from a HID collection to its `BTHLE\DEV_<address>` ancestor.
pub(crate) fn ble_device_info(collection_instance_id: &str) -> Option<BleDeviceInfo> {
    let mut node = DevNode::locate(collection_instance_id)?;
    for _ in 0..4 {
        node = node.parent()?;
        let id = node.instance_id()?;
        if id.to_ascii_uppercase().starts_with(r"BTHLE\DEV_") {
            return Some(ble_node_info(node, id));
        }
    }
    None
}

fn ble_node_info(node: DevNode, id: String) -> BleDeviceInfo {
    BleDeviceInfo {
        name: node
            .string(&DEVPKEY_Device_FriendlyName)
            .or_else(|| node.string(&DEVPKEY_NAME)),
        address: id
            .split('\\')
            .nth(1)
            .and_then(|s| s.get(4..))
            .map(format_address),
        battery_percent: node.byte(&DEVPKEY_BATTERY_LEVEL).filter(|&p| p <= 100),
        battery_updated: node.filetime(&DEVPKEY_BATTERY_UPDATED),
        connected: node.boolean(&DEVPKEY_IS_CONNECTED),
        instance_id: id,
    }
}

/// Instance IDs of all device nodes under an enumerator, present or not.
fn device_ids(enumerator: &str) -> Vec<String> {
    let filter = wide(enumerator);
    loop {
        let mut len = 0u32;
        // SAFETY: valid out-pointer and NUL-terminated filter.
        let cr = unsafe {
            CM_Get_Device_ID_List_SizeW(&mut len, filter.as_ptr(), CM_GETIDLIST_FILTER_ENUMERATOR)
        };
        if cr != CR_SUCCESS {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` holds `len` UTF-16 units, as passed.
        let cr = unsafe {
            CM_Get_Device_ID_ListW(
                filter.as_ptr(),
                buf.as_mut_ptr(),
                len,
                CM_GETIDLIST_FILTER_ENUMERATOR,
            )
        };
        if cr == CR_BUFFER_SMALL {
            continue;
        }
        if cr != CR_SUCCESS {
            return Vec::new();
        }
        return buf
            .split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect();
    }
}

/// The level is on one of the device's nodes: a headset's is on that of its
/// hands-free service.
pub(crate) fn bluetooth_battery(name: &str) -> Option<u8> {
    ["BTHENUM", "BTHLE", "BTHHFENUM"]
        .into_iter()
        .flat_map(device_ids)
        .filter_map(|id| DevNode::locate(&id))
        .filter(|node| {
            node.string(&DEVPKEY_Device_FriendlyName)
                .or_else(|| node.string(&DEVPKEY_NAME))
                .is_some_and(|n| n.contains(name))
        })
        .find_map(|node| node.byte(&DEVPKEY_BATTERY_LEVEL).filter(|&p| p <= 100))
}

/// Bluetooth LE HID devices paired with this PC, connected or not.
pub(crate) fn paired_ble_hid() -> Vec<PairedBleDevice> {
    let mut out: Vec<PairedBleDevice> = Vec::new();
    for id in device_ids("BTHLEDEVICE") {
        let Some(ids) = parse_ble_service_id(&id) else {
            continue;
        };
        let Some(parent) = DevNode::locate(&id).and_then(DevNode::parent) else {
            continue;
        };
        let Some(parent_id) = parent.instance_id() else {
            continue;
        };
        if out.iter().any(|p| p.info.instance_id == parent_id) {
            continue;
        }
        out.push(PairedBleDevice {
            vendor_id: ids.0,
            product_id: ids.1,
            release: ids.2,
            info: ble_node_info(parent, parent_id),
        });
    }
    out
}

/// `DC35632FD93B` → `DC:35:63:2F:D9:3B`.
fn format_address(raw: &str) -> String {
    raw.as_bytes()
        .chunks(2)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_conversion() {
        let one_second_after_unix_epoch = 116_444_736_000_000_000 + 10_000_000;
        let t = filetime_to_system_time(one_second_after_unix_epoch).unwrap();
        assert_eq!(
            t.duration_since(UNIX_EPOCH).unwrap(),
            Duration::from_secs(1)
        );
        assert_eq!(filetime_to_system_time(0), None);
    }

    #[test]
    fn address_formatting() {
        assert_eq!(format_address("DC35632FD93B"), "DC:35:63:2F:D9:3B");
    }
}
