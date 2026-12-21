//! Per-key colours streamed from the PC (04 20): the base of real-time
//! lighting and music effects (roadmap phase 11).
//!
//! Captured from the original app V1.0.0.5 on 2026-12-09
//! (docs/captures/2026-12-09-original-app-realtime-music.txt):
//! - before streaming the app selects "LED Off" (04 13, empty block);
//! - each frame is `04 20` with 8 blocks, 8 blocks of 16 records
//!   `[led, R, G, B]` (the 81 keys in layout order, then zeros), `04 02`;
//! - no START/FINISH; the status of `04 20` and `04 02` is read right away
//!   (IOCTL_HID_GET_FEATURE, seen only once the proxy logged
//!   DeviceIoControl), the blocks are not read; about 52 ms between frames.

use crate::frame::{Ack, Packet, ack, control, op};
use crate::layout::ANSI;
use crate::session::{ProtocolError, Timing};
use crate::transport::Transport;
use std::time::Duration;

use super::lighting::{self, LightingEffect, LightingMode};
use super::perkey::{PerKeyColors, Rgb};

/// Blocks per frame, as the original app sends them.
pub const FRAME_BLOCKS: usize = 8;
/// Time between two frames in the original app.
pub const FRAME_INTERVAL: Duration = Duration::from_millis(52);

/// The 8 data blocks of one frame.
pub fn encode_frame(c: &PerKeyColors) -> Result<[Packet; FRAME_BLOCKS], ProtocolError> {
    if let Some(bad) = c.keys.keys().find(|id| crate::layout::key(id).is_none()) {
        return Err(ProtocolError::Invalid(hub_i18n::tr!(
            "tasto sconosciuto: {bad}",
            "unknown key: {bad}"
        )));
    }
    let mut data = [0u8; FRAME_BLOCKS * 64];
    for (n, k) in ANSI.iter().enumerate() {
        let Rgb(r, g, b) = c.get(k.id);
        data[n * 4..n * 4 + 4].copy_from_slice(&[k.led, r, g, b]);
    }
    let mut blocks = [[0u8; 64]; FRAME_BLOCKS];
    for (i, b) in blocks.iter_mut().enumerate() {
        b.copy_from_slice(&data[i * 64..(i + 1) * 64]);
    }
    Ok(blocks)
}

/// The original app starts streaming about 1 s after the "LED Off" session.
pub const AFTER_LIGHTS_OFF: Duration = Duration::from_secs(1);
/// The original app's pause after `04 20` and `04 02` before reading their
/// status, and after the last block before `04 02` (capture of 2026-12-09,
/// 840 frames: gaps of 5.4 ms at least, against 2.5 ms between blocks). With
/// it the first read always carries the answer (1724 reads, no `00`).
/// Reading at once instead finds `00` (busy), and polling a busy keyboard
/// every 2 ms left it stuck within 40 frames, then refusing every command
/// (tests of 2026-12-09, AJAZZ HUB and hub-probe alike).
pub const STATUS_WAIT: Duration = Duration::from_millis(5);
/// Pause between two colour blocks. The original app's blocks start 3.1 ms
/// apart on average, 2.45 ms at least (capture of 2026-12-09, 5886 gaps);
/// AJAZZ HUB's took 0.9 ms without a pause, and streams stopped at random
/// (after 11 to 38 frames: `HidD_SetFeature` error 31 on a block, or `04 02`
/// never answered) while a run at the app's pace went through.
pub const BLOCK_GAP: Duration = Duration::from_millis(2);
/// Further reads if the answer is still `00`, [`STATUS_WAIT`] apart.
const ACK_POLLS: usize = 10;

/// Sends a control packet and reads its status as the original app does:
/// [`STATUS_WAIT`], then one read (IOCTL_HID_GET_FEATURE, capture of
/// 2026-12-09). Without these reads the keyboard shows the first frame only
/// (two tests on 2026-12-09).
fn quick_command<T: Transport + ?Sized>(
    t: &mut T,
    opcode: u8,
    value: u16,
) -> Result<(), ProtocolError> {
    t.set_feature(&control(opcode, 0, value))?;
    t.pause(STATUS_WAIT);
    for _ in 0..ACK_POLLS {
        match ack(&t.get_feature()?, opcode) {
            Ack::Accepted => return Ok(()),
            Ack::Rejected(status) => return Err(ProtocolError::Rejected { op: opcode, status }),
            Ack::Pending | Ack::Unrelated => t.pause(STATUS_WAIT),
        }
    }
    Err(ProtocolError::NoAck { op: opcode })
}

/// Sends one frame: header (status read), 8 blocks (not read), `04 02`
/// (status read), as the original app does.
pub fn send_frame<T: Transport + ?Sized>(
    t: &mut T,
    blocks: &[Packet; FRAME_BLOCKS],
) -> Result<(), ProtocolError> {
    quick_command(t, op::RGB_STREAM, FRAME_BLOCKS as u16)?;
    for (i, b) in blocks.iter().enumerate() {
        if i > 0 {
            t.pause(BLOCK_GAP);
        }
        t.set_feature(b)?;
    }
    t.pause(STATUS_WAIT);
    // The original app, on FF to `04 02`, sends `04 02` once more and then
    // goes on with the next frame whatever the answer (capture of
    // 2026-12-09: once in 841 frames). The frame is then lost, not the stream.
    for attempt in 0..2 {
        match quick_command(t, op::COMMIT, 0) {
            Err(ProtocolError::Rejected { .. }) if attempt == 0 => continue,
            Err(ProtocolError::Rejected { .. }) => return Ok(()),
            r => return r,
        }
    }
    Ok(())
}

/// Turns the on-board effect off, as the original app does before streaming
/// and when it stops: session flag 0, as captured.
pub fn lights_off<T: Transport + ?Sized>(t: &mut T, timing: &Timing) -> Result<(), ProtocolError> {
    let block = lighting::encode(&LightingEffect {
        mode: LightingMode::Off,
        ..LightingEffect::default()
    })?;
    crate::session::write_blocks(t, 0, op::LIGHTING, 0, &[block], timing)
}

/// A finite stream: lights off, every frame `interval` apart, lights off.
pub fn play<T: Transport + ?Sized>(
    t: &mut T,
    frames: &[PerKeyColors],
    interval: Duration,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let encoded = frames
        .iter()
        .map(encode_frame)
        .collect::<Result<Vec<_>, _>>()?;
    lights_off(t, timing)?;
    t.pause(AFTER_LIGHTS_OFF);
    // Frames start `interval` apart (start to start), as in the original app.
    let streamed = encoded.iter().try_for_each(|f| {
        let started = std::time::Instant::now();
        send_frame(t, f)?;
        if let Some(rest) = interval.checked_sub(started.elapsed()) {
            t.pause(rest);
        }
        Ok(())
    });
    let off = lights_off(t, timing);
    streamed.and(off)
}

/// Test pattern for the hardware check: a red column sweeping left to right
/// over a dim blue keyboard, one column step every 4 frames (about 5 columns
/// per second at the original app's frame rate).
#[cfg(test)]
pub(crate) fn sweep_test(frames: usize) -> Vec<PerKeyColors> {
    (0..frames)
        .map(|f| {
            let col = ((f / 4) % 16) as f32;
            PerKeyColors {
                keys: ANSI
                    .iter()
                    .map(|k| {
                        let lit = k.x <= col && col < k.x + k.w;
                        let c = if lit { Rgb(255, 0, 0) } else { Rgb(0, 0, 40) };
                        (k.id.to_owned(), c)
                    })
                    .collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::MockTransport;

    fn hex_blocks(s: &str) -> Vec<u8> {
        s.split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect()
    }

    /// LED order of the first captured frame: the 81 keys of the layout, in
    /// layout order. Any key colour works: only the index bytes are checked.
    #[test]
    fn records_follow_the_captured_led_order() {
        let captured = hex_blocks(
            "01 02 03 04 05 06 07 08 09 0a 0b 0c 0d 77 13 14 15 16 17 18 19 1a 1b 1c 1d 1e 1f 67 75 \
             25 26 27 28 29 2a 2b 2c 2d 2e 2f 30 31 43 76 37 38 39 3a 3b 3c 3d 3e 3f 40 41 42 55 79 \
             49 4a 4b 4c 4d 4e 4f 50 51 52 53 54 65 5b 5c 5d 5e 5f 60 62 63 64 66",
        );
        let blocks = encode_frame(&PerKeyColors::filled(Rgb(1, 2, 3))).unwrap();
        let flat: Vec<u8> = blocks.iter().flatten().copied().collect();
        let leds: Vec<u8> = flat.chunks(4).take(81).map(|r| r[0]).collect();
        assert_eq!(leds, captured);
        assert!(flat.chunks(4).take(81).all(|r| r[1..] == [1, 2, 3]));
        assert!(flat[81 * 4..].iter().all(|&b| b == 0));
    }

    /// A frame captured during "Static On", 2026-12-09, at 190.003 s: the
    /// first two records are [01 14 15 16] [02 14 15 15].
    #[test]
    fn colours_sit_after_the_led_index() {
        let mut c = PerKeyColors::default();
        c.keys.insert("Esc".into(), Rgb(0x14, 0x15, 0x16));
        c.keys.insert("F1".into(), Rgb(0x14, 0x15, 0x15));
        let b = encode_frame(&c).unwrap();
        assert_eq!(
            &b[0][..8],
            &[0x01, 0x14, 0x15, 0x16, 0x02, 0x14, 0x15, 0x15]
        );
        assert_eq!(&b[0][8..12], &[0x03, 0, 0, 0], "missing keys are black");
    }

    /// Order captured on 2026-12-09: SET 04 20, GET, 8 × SET, SET 04 02, GET.
    #[test]
    fn frame_reads_the_status_of_header_and_commit_only() {
        use crate::transport::TxRecord;
        let mut t = MockTransport::new();
        let b = encode_frame(&PerKeyColors::default()).unwrap();
        send_frame(&mut t, &b).unwrap();
        let shape: String = t
            .log
            .iter()
            .filter_map(|r| match r {
                TxRecord::SetFeature(_) => Some('S'),
                TxRecord::GetFeature(_) => Some('G'),
                TxRecord::Pause(d) if *d == STATUS_WAIT => Some('w'),
                TxRecord::Pause(d) if *d == BLOCK_GAP => Some('b'),
                _ => None,
            })
            .collect();
        // As captured: 5 ms before each status read and before the commit,
        // blocks about 3 ms apart.
        assert_eq!(shape, "SwGSbSbSbSbSbSbSbSwSwG");
        let sent = t.sent_features();
        assert_eq!(&sent[0][..9], &[0x04, 0x20, 0, 0, 0, 0, 0, 0, 8]);
        assert_eq!(&sent[9][..2], &[0x04, 0x02]);
    }

    /// As the original app: FF to `04 02` → `04 02` again → next frame.
    #[test]
    fn a_rejected_commit_is_retried_once_then_skipped() {
        let mut t = MockTransport::new();
        t.reply_status(op::RGB_STREAM, 1);
        t.reply_status(op::COMMIT, 0xFF);
        t.reply_status(op::COMMIT, 0xFF);
        let b = encode_frame(&PerKeyColors::default()).unwrap();
        send_frame(&mut t, &b).unwrap();
        assert_eq!(t.control_ops(), [op::RGB_STREAM, op::COMMIT, op::COMMIT]);

        let mut t = MockTransport::new();
        t.reply_status(op::RGB_STREAM, 1);
        t.reply_status(op::COMMIT, 0xFF);
        send_frame(&mut t, &b).unwrap();
        assert_eq!(t.control_ops(), [op::RGB_STREAM, op::COMMIT, op::COMMIT]);
    }

    #[test]
    fn a_rejected_header_is_an_error() {
        let mut t = MockTransport::new();
        t.reply_status(op::RGB_STREAM, 0xFF);
        let b = encode_frame(&PerKeyColors::default()).unwrap();
        assert_eq!(
            send_frame(&mut t, &b),
            Err(ProtocolError::Rejected {
                op: op::RGB_STREAM,
                status: 0xFF
            })
        );
    }

    #[test]
    fn play_starts_and_ends_with_lights_off() {
        let mut t = MockTransport::new();
        play(&mut t, &sweep_test(3), Duration::ZERO, &Timing::default()).unwrap();
        let ops = t.control_ops();
        let streams = ops.iter().filter(|&&o| o == op::RGB_STREAM).count();
        assert_eq!(streams, 3);
        assert_eq!(ops.iter().filter(|&&o| o == op::LIGHTING).count(), 2);
        assert_eq!(ops.first(), Some(&op::START));
        assert_eq!(ops.last(), Some(&op::FINISH));
    }
}
