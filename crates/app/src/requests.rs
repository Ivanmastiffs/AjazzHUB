//! Asking for a device Cygnus does not support: its page on GitHub, already
//! filled in. Nothing is sent from here: the browser shows the text, and the
//! user sends it or not.

use device::{PhysicalDevice, Unsupported};

const NEW_ISSUE: &str = "https://github.com/Ivanmastiffs/Cygnus/issues/new";
/// Windows opens no longer addresses (`INTERNET_MAX_URL_LENGTH` is 2083).
const MAX_ADDRESS: usize = 2000;

/// The address of the request. No serial number, path or container id: those
/// tell one copy of the device from another.
pub fn address(wanted: &Unsupported) -> String {
    let PhysicalDevice {
        vendor_id,
        product_id,
        release,
        bus,
        interfaces,
        ..
    } = wanted.device;
    let own = wanted.device.product.as_deref().unwrap_or("-");
    let mut body = format!(
        "**Device:** {}\n**Product string:** {}\n**ID:** {vendor_id:04X}:{product_id:04X}, \
         release {release:04X}\n**Connection:** {bus}\n",
        short(&wanted.name()),
        short(own),
    );
    if let Some(known) = wanted.known {
        body.push_str(&format!("**libratbag driver:** {}\n", known.driver));
    }
    body.push_str(&format!(
        "**Cygnus:** {}\n\nWhat I would like to configure:\n\n\n\
         HID collections (interface, usage, input/output/feature length):\n",
        common::VERSION
    ));
    let title = format!("Device request: {}", short(&wanted.name()));
    let mut address = format!(
        "{NEW_ISSUE}?title={}&body={}",
        encode(&title),
        encode(&body)
    );
    for i in interfaces {
        let number = i.interface_number.map_or("-".into(), |n| n.to_string());
        let line = encode(&format!(
            "- {number}, {:04X}:{:04X}, {}/{}/{}\n",
            i.usage_page, i.usage, i.input_len, i.output_len, i.feature_len
        ));
        if address.len() + line.len() > MAX_ADDRESS {
            break;
        }
        address.push_str(&line);
    }
    address
}

/// A name as the device gives it can be of any length.
fn short(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(60).collect()
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use device::{Bus, HidInterface};

    #[test]
    fn the_request_says_which_product_and_not_which_copy() {
        let interface = HidInterface {
            path: "SECRET-path".into(),
            instance_id: "SECRET-instance".into(),
            container_id: Some("SECRET-container".into()),
            vendor_id: 0x046D,
            product_id: 0xC088,
            release: 0x0111,
            usage_page: 0xFF00,
            usage: 2,
            input_len: 20,
            output_len: 20,
            feature_len: 0,
            manufacturer: None,
            product: None,
            bus: Bus::Usb,
            interface_number: Some(2),
            collection: None,
            function_driver: None,
        };
        let device = PhysicalDevice {
            key: "SECRET-key".into(),
            vendor_id: 0x046D,
            product_id: 0xC088,
            release: 0x0111,
            bus: Bus::Usb,
            manufacturer: None,
            product: Some("Più & più ".repeat(50)),
            interfaces: vec![interface; 200],
        };
        let known = device::catalog::find(0x046D, 0xC088, Bus::Usb);
        for known in [known, None] {
            let address = address(&Unsupported {
                device: &device,
                known,
            });
            assert!(address.len() <= MAX_ADDRESS, "{}", address.len());
            assert!(address.starts_with(&format!("{NEW_ISSUE}?title=Device%20request%3A%20")));
            assert!(address.contains("046D%3AC088"));
            assert!(address.contains("FF00%3A0002%2C%2020%2F20%2F0"));
            assert!(!address.contains("SECRET"));
            assert_eq!(address.matches('&').count(), 1, "text stays encoded");
        }
    }
}
