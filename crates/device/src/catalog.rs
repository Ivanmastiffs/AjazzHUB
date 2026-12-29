//! Devices of other makers that Cygnus can name but not configure yet.
//!
//! Names, USB and Bluetooth ids and protocol names come from the data files of
//! libratbag (github.com/libratbag/libratbag, commit f77322f, MIT License, see
//! LICENSE-LIBRATBAG). HYPOTHESIS: none was checked here on a real device.
//! Being listed allows nothing: no report is sent to these devices.

use hid::Bus;

#[derive(Debug, PartialEq, Eq)]
pub struct Known {
    pub vendor_id: u16,
    pub product_id: u16,
    pub bluetooth: bool,
    pub name: &'static str,
    /// The libratbag driver that speaks its protocol: where to start from.
    pub driver: &'static str,
}

const fn known(
    vendor_id: u16,
    product_id: u16,
    bluetooth: bool,
    name: &'static str,
    driver: &'static str,
) -> Known {
    Known {
        vendor_id,
        product_id,
        bluetooth,
        name,
        driver,
    }
}

/// The device with these ids on this connection.
pub fn find(vendor_id: u16, product_id: u16, bus: Bus) -> Option<&'static Known> {
    let bluetooth = match bus {
        Bus::Usb => false,
        Bus::BluetoothLe | Bus::BluetoothClassic => true,
        Bus::Other => return None,
    };
    KNOWN
        .iter()
        .find(|k| (k.vendor_id, k.product_id, k.bluetooth) == (vendor_id, product_id, bluetooth))
}

/// Sorted by ids.
#[rustfmt::skip]
pub static KNOWN: &[Known] = &[
    known(0x046D, 0x0A87, false, "Logitech G935", "hidpp20"),
    known(0x046D, 0x0A89, false, "Logitech G635", "hidpp20"),
    known(0x046D, 0x0AB5, false, "Logitech G733 Gaming Headset", "hidpp20"),
    known(0x046D, 0x0AFE, false, "Logitech G733 Gaming Headset", "hidpp20"),
    known(0x046D, 0x101B, false, "Logitech M705", "hidpp10"),
    known(0x046D, 0x1028, false, "Logitech M570", "hidpp10"),
    known(0x046D, 0x400A, false, "Logitech M325", "hidpp20"),
    known(0x046D, 0x4011, false, "Logitech Wireless Touchpad", "hidpp20"),
    known(0x046D, 0x402C, false, "Logitech G602", "hidpp20"),
    known(0x046D, 0x4041, false, "Logitech MX Master", "hidpp20"),
    known(0x046D, 0x404A, false, "Logitech MX Anywhere 2", "hidpp20"),
    known(0x046D, 0x4052, false, "Logitech M545", "hidpp20"),
    known(0x046D, 0x4053, false, "Logitech G900", "hidpp20"),
    known(0x046D, 0x405D, false, "Logitech G403 Wireless", "hidpp20"),
    known(0x046D, 0x405E, false, "Logitech M720", "hidpp20"),
    known(0x046D, 0x405F, false, "Logitech G Powerplay", "hidpp20"),
    known(0x046D, 0x4060, false, "Logitech MX Master", "hidpp20"),
    known(0x046D, 0x4063, false, "Logitech MX Anywhere 2", "hidpp20"),
    known(0x046D, 0x4067, false, "Logitech G903", "hidpp20"),
    known(0x046D, 0x4069, false, "Logitech MX Master 2S", "hidpp20"),
    known(0x046D, 0x406A, false, "Logitech MX Anywhere 2S", "hidpp20"),
    known(0x046D, 0x406B, false, "Logitech M585/M590", "hidpp20"),
    known(0x046D, 0x406C, false, "Logitech G603", "hidpp20"),
    known(0x046D, 0x406D, false, "Logitech Marathon M705", "hidpp20"),
    known(0x046D, 0x406F, false, "Logitech MX Ergo", "hidpp20"),
    known(0x046D, 0x4070, false, "Logitech G703", "hidpp20"),
    known(0x046D, 0x4071, false, "Logitech MX Master", "hidpp20"),
    known(0x046D, 0x4072, false, "Logitech MX Anywhere 2", "hidpp20"),
    known(0x046D, 0x4074, false, "Logitech Gaming Mouse G305", "hidpp20"),
    known(0x046D, 0x4079, false, "Logitech G Pro Wireless", "hidpp20"),
    known(0x046D, 0x407B, false, "Logitech MX Vertical", "hidpp20"),
    known(0x046D, 0x407F, false, "Logitech G502 Hero Wireless", "hidpp20"),
    known(0x046D, 0x4082, false, "Logitech MX Master 3", "hidpp20"),
    known(0x046D, 0x4085, false, "Logitech G604", "hidpp20"),
    known(0x046D, 0x4086, false, "Logitech G703 Hero", "hidpp20"),
    known(0x046D, 0x4087, false, "Logitech G903 Hero", "hidpp20"),
    known(0x046D, 0x4090, false, "Logitech MX Anywhere 3", "hidpp20"),
    known(0x046D, 0x4093, false, "Logitech G Pro X Wireless Superlight", "hidpp20"),
    known(0x046D, 0x4099, false, "Logitech G502 X PLUS", "hidpp20"),
    known(0x046D, 0x409D, false, "Logitech G705", "hidpp20"),
    known(0x046D, 0x409F, false, "Logitech G502 X Wireless", "hidpp20"),
    known(0x046D, 0x4101, false, "Logitech T650", "hidpp20"),
    known(0x046D, 0xB012, true, "Logitech MX Master", "hidpp20"),
    known(0x046D, 0xB013, true, "Logitech MX Anywhere 2", "hidpp20"),
    known(0x046D, 0xB015, true, "Logitech M720", "hidpp20"),
    known(0x046D, 0xB017, true, "Logitech MX Master", "hidpp20"),
    known(0x046D, 0xB018, true, "Logitech MX Anywhere 2", "hidpp20"),
    known(0x046D, 0xB019, true, "Logitech MX Master 2S", "hidpp20"),
    known(0x046D, 0xB01A, true, "Logitech MX Anywhere 2S", "hidpp20"),
    known(0x046D, 0xB01B, true, "Logitech M585/M590", "hidpp20"),
    known(0x046D, 0xB01C, true, "Logitech G603", "hidpp20"),
    known(0x046D, 0xB01D, true, "Logitech MX Ergo", "hidpp20"),
    known(0x046D, 0xB01E, true, "Logitech MX Master", "hidpp20"),
    known(0x046D, 0xB01F, true, "Logitech MX Anywhere 2", "hidpp20"),
    known(0x046D, 0xB020, true, "Logitech MX Vertical", "hidpp20"),
    known(0x046D, 0xB023, true, "Logitech MX Master 3", "hidpp20"),
    known(0x046D, 0xB024, true, "Logitech G604", "hidpp20"),
    known(0x046D, 0xB025, true, "Logitech MX Anywhere 3", "hidpp20"),
    known(0x046D, 0xB02D, true, "Logitech MX Anywhere 3B", "hidpp20"),
    known(0x046D, 0xB02E, true, "Logitech G705", "hidpp20"),
    known(0x046D, 0xB034, true, "Logitech MX Master 3S", "hidpp20"),
    known(0x046D, 0xB035, true, "Logitech MX Master 3S for Business", "hidpp20"),
    known(0x046D, 0xB037, true, "Logitech MX Anywhere 3S", "hidpp20"),
    known(0x046D, 0xB042, true, "Logitech MX Master 4", "hidpp20"),
    known(0x046D, 0xB35F, true, "Logitech G915 TKL", "hidpp20"),
    known(0x046D, 0xC041, false, "Logitech G5", "hidpp10"),
    known(0x046D, 0xC048, false, "Logitech G9", "hidpp10"),
    known(0x046D, 0xC049, false, "Logitech G5", "hidpp10"),
    known(0x046D, 0xC066, false, "Logitech G9x [Original]", "hidpp10"),
    known(0x046D, 0xC068, false, "Logitech G500", "hidpp10"),
    known(0x046D, 0xC06B, false, "Logitech G700", "hidpp10"),
    known(0x046D, 0xC077, false, "Logitech MX Vertical", "hidpp20"),
    known(0x046D, 0xC07C, false, "Logitech G700s", "hidpp10"),
    known(0x046D, 0xC07D, false, "Logitech G502 Proteus Core", "hidpp20"),
    known(0x046D, 0xC07E, false, "Logitech G402 Gaming Mouse", "hidpp20"),
    known(0x046D, 0xC07F, false, "Logitech Gaming Mouse G302", "hidpp20"),
    known(0x046D, 0xC080, false, "Logitech Gaming Mouse G303", "hidpp20"),
    known(0x046D, 0xC081, false, "Logitech G900", "hidpp20"),
    known(0x046D, 0xC082, false, "Logitech G403 Wireless", "hidpp20"),
    known(0x046D, 0xC083, false, "Logitech G403", "hidpp20"),
    known(0x046D, 0xC084, false, "Logitech Gaming Mouse G102/G103/G203", "hidpp20"),
    known(0x046D, 0xC085, false, "Logitech Gaming Mouse G Pro", "hidpp20"),
    known(0x046D, 0xC086, false, "Logitech G903", "hidpp20"),
    known(0x046D, 0xC087, false, "Logitech G703", "hidpp20"),
    known(0x046D, 0xC088, false, "Logitech G Pro Wireless", "hidpp20"),
    known(0x046D, 0xC08A, false, "Logitech MX Vertical", "hidpp20"),
    known(0x046D, 0xC08B, false, "Logitech G502 Hero", "hidpp20"),
    known(0x046D, 0xC08C, false, "Logitech Gaming Mouse G Pro", "hidpp20"),
    known(0x046D, 0xC08D, false, "Logitech G502 Hero Wireless", "hidpp20"),
    known(0x046D, 0xC08E, false, "Logitech MX518", "hidpp20"),
    known(0x046D, 0xC08F, false, "Logitech G403 Hero", "hidpp20"),
    known(0x046D, 0xC090, false, "Logitech G703 Hero", "hidpp20"),
    known(0x046D, 0xC091, false, "Logitech G903 Hero", "hidpp20"),
    known(0x046D, 0xC092, false, "Logitech Gaming Mouse G102/G103/G203", "hidpp20"),
    known(0x046D, 0xC093, false, "Logitech M500s", "hidpp20"),
    known(0x046D, 0xC094, false, "Logitech G Pro X Wireless Superlight", "hidpp20"),
    known(0x046D, 0xC095, false, "Logitech G502 X PLUS", "hidpp20"),
    known(0x046D, 0xC096, false, "Logitech G705", "hidpp20"),
    known(0x046D, 0xC097, false, "Logitech G303 Shroud Edition", "hidpp20"),
    known(0x046D, 0xC098, false, "Logitech G502 X Wireless", "hidpp20"),
    known(0x046D, 0xC099, false, "Logitech G502 X", "hidpp20"),
    known(0x046D, 0xC09D, false, "Logitech Gaming Mouse G102/G103/G203", "hidpp20"),
    known(0x046D, 0xC246, false, "Logitech G300", "logitech_g300"),
    known(0x046D, 0xC249, false, "Logitech G9x [Call of Duty MW3 Edition]", "hidpp10"),
    known(0x046D, 0xC24A, false, "Logitech G600", "logitech_g600"),
    known(0x046D, 0xC24E, false, "Logitech G500s", "hidpp10"),
    known(0x046D, 0xC332, false, "Logitech G502 Proteus Spectrum", "hidpp20"),
    known(0x046D, 0xC335, false, "Logitech G910", "hidpp20"),
    known(0x046D, 0xC339, false, "Logitech G PRO Keyboard", "hidpp20"),
    known(0x046D, 0xC33A, false, "Logitech G413", "hidpp20"),
    known(0x046D, 0xC33C, false, "Logitech G513", "hidpp20"),
    known(0x046D, 0xC33E, false, "Logitech G915", "hidpp20"),
    known(0x046D, 0xC33F, false, "Logitech G815", "hidpp20"),
    known(0x046D, 0xC343, false, "Logitech G915 TKL", "hidpp20"),
    known(0x046D, 0xC51A, false, "Logitech G7", "hidpp10"),
    known(0x046D, 0xC531, false, "Logitech G700", "hidpp10"),
    known(0x04D9, 0xFA58, false, "Mars Gaming MM4", "marsgaming"),
    known(0x0B05, 0x1816, false, "ASUS ROG GX860 Buzzard Mouse", "asus"),
    known(0x0B05, 0x1845, false, "ASUS ROG Gladius II", "asus"),
    known(0x0B05, 0x1846, false, "ASUS ROG Pugio", "asus"),
    known(0x0B05, 0x1847, false, "ASUS ROG Strix Impact", "asus"),
    known(0x0B05, 0x1877, false, "ASUS ROG Gladius II Origin", "asus"),
    known(0x0B05, 0x18B4, false, "ASUS ROG Strix Carry", "asus"),
    known(0x0B05, 0x18CD, false, "ASUS ROG Gladius II Origin PNK LTD", "asus"),
    known(0x0B05, 0x18E1, false, "ASUS ROG Strix Impact II", "asus"),
    known(0x0B05, 0x18E3, false, "ASUS ROG Chakram", "asus"),
    known(0x0B05, 0x18E5, false, "ASUS ROG Chakram", "asus"),
    known(0x0B05, 0x1947, false, "ASUS ROG Strix Impact II Wireless", "asus"),
    known(0x0B05, 0x1949, false, "ASUS ROG Strix Impact II Wireless", "asus"),
    known(0x0B05, 0x1958, false, "ASUS ROG Chakram Core", "asus"),
    known(0x0B05, 0x195C, false, "ASUS ROG Keris", "asus"),
    known(0x0B05, 0x195E, false, "ASUS ROG Keris Wireless", "asus"),
    known(0x0B05, 0x1960, false, "ASUS ROG Keris Wireless", "asus"),
    known(0x0B05, 0x1977, false, "ASUS ROG Spatha X", "asus"),
    known(0x0B05, 0x1979, false, "ASUS ROG Spatha X", "asus"),
    known(0x0B05, 0x1A03, false, "ASUS TUF GAMING M4 AIR", "asus"),
    known(0x0B05, 0x1A18, false, "ASUS ROG Chakram X", "asus"),
    known(0x0B05, 0x1A1A, false, "ASUS ROG Chakram X", "asus"),
    known(0x0B05, 0x1A66, false, "ASUS ROG Keris Wireless AimPoint", "asus"),
    known(0x0B05, 0x1A68, false, "ASUS ROG Keris Wireless AimPoint", "asus"),
    known(0x0B05, 0x1A88, false, "ASUS ROG Strix Impact III", "asus"),
    known(0x0B05, 0x1A92, false, "ASUS ROG Harpe Wireless", "asus"),
    known(0x0B05, 0x1A9B, false, "ASUS TUF GAMING M3 GEN II", "asus"),
    known(0x0B05, 0x1ACE, false, "ASUS ROG Omni Receiver", "asus"),
    known(0x0B05, 0x1AD7, false, "ASUS ROG Strix Impact III Wireless", "asus"),
    known(0x0B05, 0x1C56, false, "ASUS TUF GAMING MINI WL MOUSE MIKU", "asus"),
    known(0x0B05, 0x1C57, false, "ASUS TUF GAMING MINI WL MOUSE MIKU", "asus"),
    known(0x1038, 0x1366, false, "SteelSeries Kinzu V2 Pro Edition", "steelseries"),
    known(0x1038, 0x1369, false, "SteelSeries Sensei Raw", "steelseries"),
    known(0x1038, 0x1378, false, "SteelSeries Kinzu V2", "steelseries"),
    known(0x1038, 0x1384, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x1388, false, "SteelSeries Kinzu V3", "steelseries"),
    known(0x1038, 0x1392, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x1394, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x1702, false, "SteelSeries Rival 100/105", "steelseries"),
    known(0x1038, 0x170A, false, "SteelSeries Rival 100/105", "steelseries"),
    known(0x1038, 0x170B, false, "SteelSeries Rival 100/105", "steelseries"),
    known(0x1038, 0x170C, false, "SteelSeries Rival 100/105", "steelseries"),
    known(0x1038, 0x1710, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x1712, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x1714, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x1716, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x1718, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x171A, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x171C, false, "SteelSeries Rival", "steelseries"),
    known(0x1038, 0x1720, false, "SteelSeries Rival 310", "steelseries"),
    known(0x1038, 0x1722, false, "SteelSeries Sensei 310", "steelseries"),
    known(0x1038, 0x1724, false, "SteelSeries Rival 600", "steelseries"),
    known(0x1038, 0x1726, false, "SteelSeries Rival 650 Wireless", "steelseries"),
    known(0x1038, 0x172B, false, "SteelSeries Rival 650 Wireless", "steelseries"),
    known(0x1038, 0x1814, false, "SteelSeries Rival 100/105", "steelseries"),
    known(0x1D50, 0x616A, false, "openinput", "openinput"),
    known(0x1E7D, 0x2DBE, false, "Roccat Kone Pure", "roccat-kone-pure"),
    known(0x1E7D, 0x2DC2, false, "Roccat Kone Pure", "roccat-kone-pure"),
    known(0x1E7D, 0x2DCB, false, "Roccat Kone Pure", "roccat-kone-pure"),
    known(0x1E7D, 0x2E22, false, "Roccat Kone XTD", "roccat"),
    known(0x1E7D, 0x2E24, false, "Roccat Kone EMP", "roccat-kone-emp"),
    known(0x1EA7, 0x4011, false, "Etekcity Scroll Alpha", "etekcity"),
    known(0x258A, 0x0012, false, "Nubwo x7 spectrum", "sinowealth_nubwo"),
    known(0x258A, 0x0027, false, "SinoWealth Generic Mouse (0027)", "sinowealth"),
    known(0x258A, 0x0029, false, "SinoWealth Generic Mouse (0029)", "sinowealth"),
    known(0x258A, 0x0033, false, "Glorious Model D", "sinowealth"),
    known(0x258A, 0x0036, false, "Glorious Model O/O-", "sinowealth"),
    known(0x258A, 0x0051, false, "Sinowealth Generic Mouse (0051)", "sinowealth"),
    known(0x258A, 0x1007, false, "SinoWealth Generic Mouse (1007)", "sinowealth"),
    known(0x28DA, 0x3101, false, "G.Skill MX-780", "gskill"),
    known(0x3794, 0xA000, false, "Glorious Model O Eternal", "sinowealth"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_id_is_listed_once() {
        let ids: Vec<_> = KNOWN
            .iter()
            .map(|k| (k.vendor_id, k.product_id, k.bluetooth))
            .collect();
        assert!(ids.is_sorted_by(|a, b| a < b));
    }

    #[test]
    fn the_connection_counts() {
        let cable = find(0x046D, 0xC088, Bus::Usb).expect("listed");
        assert_eq!(cable.name, "Logitech G Pro Wireless");
        assert_eq!(cable.driver, "hidpp20");
        assert!(find(0x046D, 0xC088, Bus::BluetoothLe).is_none());
        assert!(find(0x046D, 0xC088, Bus::Other).is_none());
    }
}
