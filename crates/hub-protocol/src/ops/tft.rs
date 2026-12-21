//! TFT display upload (04 72 on 0xFF13, data on 0xFF68).
//!
//! Payload: 256-byte header `[N, delay_1 … delay_(N-1), 00, FF…]` (delays in
//! 2 ms units, ak820-center), then N frames of 128×128 RGB565 LE, `FF` padding
//! to a multiple of 4096. Each 4096-byte chunk is one output report followed
//! by a 64-byte ACK on the same interface.

use crate::frame::op;
use crate::session::{ProtocolError, Timing, command, transaction};
use crate::transport::{Transport, TransportError};
use hub_i18n::tr;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const SIDE: usize = 128;
pub const FRAME_LEN: usize = SIDE * SIDE * 2;
pub const HEADER_LEN: usize = 256;
pub const CHUNK_LEN: usize = 4096;
/// `gif_maxframes` in the official V1.0.0.5 configuration.
pub const MAX_FRAMES: usize = 140;
/// Frame delay range offered by the official app (ms).
pub const MIN_DELAY_MS: u16 = 30;
pub const MAX_DELAY_MS: u16 = 500;
/// Slot byte: must be 1 on V1.0.0.5 ANSI (third-party hardware test).
pub const SLOT: u8 = 1;

/// One or more 128×128 RGB565 frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TftImage {
    /// Each frame: `FRAME_LEN` bytes, RGB565 little-endian, row-major.
    pub frames: Vec<Vec<u8>>,
    /// Delay after each frame in ms (ignored for a single frame).
    pub delays_ms: Vec<u16>,
}

pub fn encode(img: &TftImage) -> Result<Vec<u8>, ProtocolError> {
    let n = img.frames.len();
    if n == 0 || n > MAX_FRAMES {
        return Err(ProtocolError::Invalid(tr!(
            "da 1 a {MAX_FRAMES} fotogrammi",
            "from 1 to {MAX_FRAMES} frames"
        )));
    }
    if img.frames.iter().any(|f| f.len() != FRAME_LEN) {
        return Err(ProtocolError::Invalid(
            tr("fotogramma non 128×128 RGB565", "frame not 128×128 RGB565").into(),
        ));
    }
    let mut out = vec![0xFFu8; HEADER_LEN];
    out[0] = n as u8;
    for i in 0..n.saturating_sub(1) {
        let ms = img.delays_ms.get(i).copied().unwrap_or(100);
        out[1 + i] = (ms.clamp(MIN_DELAY_MS, MAX_DELAY_MS) / 2) as u8;
    }
    out[n] = 0x00;
    for f in &img.frames {
        out.extend_from_slice(f);
    }
    let padded = out.len().div_ceil(CHUNK_LEN) * CHUNK_LEN;
    out.resize(padded, 0xFF);
    Ok(out)
}

/// Discards stale input reports (known firmware bug: late ACKs from a previous
/// upload corrupt the next one).
fn drain<T: Transport + ?Sized>(t: &mut T) -> Result<(), ProtocolError> {
    for _ in 0..64 {
        match t.read_input(Duration::ZERO) {
            Ok(_) => continue,
            Err(TransportError::Timeout) => return Ok(()),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

pub fn apply<T: Transport + ?Sized>(
    t: &mut T,
    img: &TftImage,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let payload = encode(img)?;
    let chunks = payload.len() / CHUNK_LEN;
    let count = u16::try_from(chunks)
        .map_err(|_| ProtocolError::Invalid("immagine troppo grande".into()))?;
    drain(t)?;
    transaction(t, 0, timing, |t| {
        command(t, op::TFT_UPLOAD, SLOT, count, timing)?;
        for (index, chunk) in payload.chunks(CHUNK_LEN).enumerate() {
            t.write_output(chunk)?;
            match t.read_input(timing.tft_ack_timeout) {
                Ok(_) => {}
                Err(TransportError::Timeout) => return Err(ProtocolError::TftChunk { index }),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    })
}

/// RGB888 → RGB565 little-endian.
pub fn rgb565(r: u8, g: u8, b: u8) -> [u8; 2] {
    let v = (u16::from(r >> 3) << 11) | (u16::from(g >> 2) << 5) | u16::from(b >> 3);
    v.to_le_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::MockTransport;

    fn solid(r: u8, g: u8, b: u8) -> Vec<u8> {
        rgb565(r, g, b).repeat(SIDE * SIDE)
    }

    #[test]
    fn rgb565_values() {
        assert_eq!(rgb565(255, 0, 0), [0x00, 0xF8]);
        assert_eq!(rgb565(0, 255, 0), [0xE0, 0x07]);
        assert_eq!(rgb565(0, 0, 255), [0x1F, 0x00]);
        assert_eq!(rgb565(255, 255, 255), [0xFF, 0xFF]);
    }

    #[test]
    fn static_image_layout() {
        let p = encode(&TftImage {
            frames: vec![solid(255, 0, 0)],
            delays_ms: vec![],
        })
        .unwrap();
        // 256 + 32768 = 33024 → 9 chunks (36864 B).
        assert_eq!(p.len(), 9 * CHUNK_LEN);
        assert_eq!(&p[..3], &[1, 0x00, 0xFF]);
        assert_eq!(&p[256..258], &[0x00, 0xF8]);
        assert!(p[256 + FRAME_LEN..].iter().all(|&b| b == 0xFF));
    }

    #[test]
    fn animation_header_and_delay_clamp() {
        let p = encode(&TftImage {
            frames: vec![solid(0, 0, 0); 3],
            delays_ms: vec![100, 10, 999],
        })
        .unwrap();
        assert_eq!(&p[..5], &[3, 50, 15, 0x00, 0xFF]);
    }

    #[test]
    fn frame_limits() {
        let none = TftImage {
            frames: vec![],
            delays_ms: vec![],
        };
        assert!(encode(&none).is_err());
        let bad = TftImage {
            frames: vec![vec![0; 10]],
            delays_ms: vec![],
        };
        assert!(encode(&bad).is_err());
    }

    #[test]
    fn upload_sequence() {
        let mut t = MockTransport::new();
        apply(
            &mut t,
            &TftImage {
                frames: vec![solid(1, 2, 3)],
                delays_ms: vec![],
            },
            &Timing::default(),
        )
        .unwrap();
        assert_eq!(
            t.control_ops(),
            [op::START, op::TFT_UPLOAD, op::COMMIT, op::FINISH]
        );
        let sent = t.sent_features();
        assert_eq!(&sent[1][..3], &[0x04, 0x72, 0x01]);
        assert_eq!(sent[1][8], 9);
        let outputs = t
            .log
            .iter()
            .filter(|r| matches!(r, crate::TxRecord::WriteOutput(d) if d.len() == CHUNK_LEN))
            .count();
        assert_eq!(outputs, 9);
    }

    #[test]
    fn missing_chunk_ack_aborts_without_commit() {
        let mut t = MockTransport::new();
        t.input_replies.push_back(Err(TransportError::Timeout)); // drain: empty
        t.input_replies.push_back(Ok(vec![1, 0x5A, 2]));
        t.input_replies.push_back(Err(TransportError::Timeout));
        let err = apply(
            &mut t,
            &TftImage {
                frames: vec![solid(0, 0, 0)],
                delays_ms: vec![],
            },
            &Timing::default(),
        )
        .unwrap_err();
        assert_eq!(err, ProtocolError::TftChunk { index: 1 });
        assert!(t.finished());
        assert!(!t.control_ops().contains(&op::COMMIT));
    }
}
