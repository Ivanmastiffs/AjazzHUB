//! Grouping of HID collections into physical devices.

use hub_hid::{Bus, HidInterface};
use std::collections::BTreeMap;

/// One physical peripheral (or USB receiver) with all its HID collections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalDevice {
    /// Stable key within a session: container ID + VID/PID.
    pub key: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub release: u16,
    pub bus: Bus,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    /// Collections sorted by interface number, then collection index.
    pub interfaces: Vec<HidInterface>,
}

impl PhysicalDevice {
    /// First collection with the given usage page.
    pub fn collection(&self, usage_page: u16) -> Option<&HidInterface> {
        self.interfaces.iter().find(|i| i.usage_page == usage_page)
    }

    pub fn has_collection(&self, usage_page: u16, usage: u16) -> bool {
        self.interfaces
            .iter()
            .any(|i| i.usage_page == usage_page && i.usage == usage)
    }

    /// Product string, if the device reports one.
    pub fn product_is(&self, name: &str) -> bool {
        self.product
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(name))
    }
}

/// Groups collections that belong to the same physical device.
///
/// Windows gives every interface of one device the same container ID. The
/// VID/PID is part of the key too, because devices without a removable
/// container (built-in ones) all share the "local machine" container.
pub fn group(interfaces: Vec<HidInterface>) -> Vec<PhysicalDevice> {
    let mut groups: BTreeMap<String, Vec<HidInterface>> = BTreeMap::new();
    for iface in interfaces {
        let key = match &iface.container_id {
            Some(container) => format!(
                "{container}|{:04X}:{:04X}",
                iface.vendor_id, iface.product_id
            ),
            None => iface.path.to_ascii_uppercase(),
        };
        groups.entry(key).or_default().push(iface);
    }
    groups
        .into_iter()
        .map(|(key, mut interfaces)| {
            interfaces.sort_by_key(|i| (i.interface_number, i.collection, i.usage_page, i.usage));
            let first = &interfaces[0];
            PhysicalDevice {
                vendor_id: first.vendor_id,
                product_id: first.product_id,
                release: first.release,
                bus: first.bus,
                manufacturer: interfaces.iter().find_map(|i| i.manufacturer.clone()),
                product: interfaces.iter().find_map(|i| i.product.clone()),
                key,
                interfaces,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::fixtures::*;

    #[test]
    fn groups_by_container_and_sorts_collections() {
        let mut all = ak820_usb();
        all.extend(aj179_ble());
        all.reverse();
        let devices = group(all);
        assert_eq!(devices.len(), 2);
        let kb = devices
            .iter()
            .find(|d| d.product_id == 0x8009)
            .expect("keyboard");
        assert_eq!(kb.interfaces.len(), 8);
        assert_eq!(kb.interfaces[0].interface_number, Some(0));
        assert_eq!(kb.interfaces[7].usage_page, 0xFF13);
        assert_eq!(kb.product.as_deref(), Some("AK820"));
    }

    #[test]
    fn interfaces_without_container_stay_separate() {
        let mut a = ak820_usb()[0].clone();
        a.container_id = None;
        let mut b = a.clone();
        b.path.push('2');
        assert_eq!(group(vec![a, b]).len(), 2);
    }
}
