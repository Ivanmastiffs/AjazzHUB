//! Family B feature payloads.
//!
//! On the wire each payload is preceded by report ID `0x00` (65 bytes in total);
//! the transport adds that byte. `0x04` at offset 0 is data, not a report ID.

/// One 64-byte feature payload (without the report ID byte).
pub type Packet = [u8; PAYLOAD_LEN];

pub const PAYLOAD_LEN: usize = 64;
/// End-of-data marker used by banks and settings blocks (not a checksum).
pub const TRAILER: [u8; 2] = [0xAA, 0x55];

/// Command codes (second byte of a control packet).
pub mod op {
    pub const COMMIT: u8 = 0x02;
    pub const KEYMAP_BASE: u8 = 0x11;
    pub const LIGHTING: u8 = 0x13;
    pub const MACRO_DATA: u8 = 0x15;
    pub const SYSTEM: u8 = 0x17;
    pub const START: u8 = 0x18;
    pub const MACRO_OPEN: u8 = 0x19;
    pub const RGB_STREAM: u8 = 0x20;
    pub const RGB_BANK: u8 = 0x23;
    pub const KEYMAP_FN: u8 = 0x27;
    pub const CLOCK: u8 = 0x28;
    pub const TFT_UPLOAD: u8 = 0x72;
    pub const FINISH: u8 = 0xF0;
    pub const RGB_READ: u8 = 0xF5;
}

/// Control packet `[04, op, sub, 0, 0, 0, 0, 0, value_lo, value_hi, 0…]`.
pub fn control(op: u8, sub: u8, value: u16) -> Packet {
    let mut p = [0u8; PAYLOAD_LEN];
    p[0] = 0x04;
    p[1] = op;
    p[2] = sub;
    p[8..10].copy_from_slice(&value.to_le_bytes());
    p
}

/// Meaning of a reply to a control packet: `04 <op> ?? <status>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ack {
    /// Status `01`.
    Accepted,
    /// Status `00`: echo of the request, the firmware has not answered yet.
    Pending,
    /// Any other status, `FF` in practice.
    Rejected(u8),
    /// The reply is not about this command.
    Unrelated,
}

pub fn ack(reply: &Packet, op: u8) -> Ack {
    if reply[0] != 0x04 || reply[1] != op {
        return Ack::Unrelated;
    }
    match reply[3] {
        0x01 => Ack::Accepted,
        0x00 => Ack::Pending,
        s => Ack::Rejected(s),
    }
}

/// Splits `data` into 64-byte payloads, zero-padding the last one.
pub fn blocks(data: &[u8]) -> Vec<Packet> {
    data.chunks(PAYLOAD_LEN)
        .map(|c| {
            let mut p = [0u8; PAYLOAD_LEN];
            p[..c.len()].copy_from_slice(c);
            p
        })
        .collect()
}

/// Lowercase hex with spaces, for logs and the dry-run view.
pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&format!("{b:02x}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_layout() {
        let p = control(op::TFT_UPLOAD, 1, 0x0011);
        assert_eq!(&p[..10], &[0x04, 0x72, 0x01, 0, 0, 0, 0, 0, 0x11, 0x00]);
        assert!(p[10..].iter().all(|&b| b == 0));
    }

    #[test]
    fn ack_statuses() {
        let mut r = control(op::START, 0, 1);
        assert_eq!(ack(&r, op::START), Ack::Pending);
        r[3] = 1;
        assert_eq!(ack(&r, op::START), Ack::Accepted);
        r[3] = 0xFF;
        assert_eq!(ack(&r, op::START), Ack::Rejected(0xFF));
        assert_eq!(ack(&r, op::COMMIT), Ack::Unrelated);
    }

    #[test]
    fn blocks_pad_last() {
        let b = blocks(&[1u8; 70]);
        assert_eq!(b.len(), 2);
        assert_eq!(b[1][5], 1);
        assert_eq!(b[1][6], 0);
        assert_eq!(blocks(&[0u8; 576]).len(), 9);
    }
}
