//! 2.4 GHz receiver frames (`0C45:FDFD`, interface MI_03, collection
//! `0xFF60`, 33-byte output and input reports).
//!
//! Everything here comes from the original app V1.0.0.5 talking to the
//! receiver on 2026-12-09 (docs/captures/2026-12-09-original-app-24g.txt)
//! [captured; keep-alive, lighting and clock confirmed on the user's keyboard
//! on 2026-12-10, `0x02` never sent by AJAZZ HUB]:
//!
//! - frame: `[00][cmd][len][idx][data 28][checksum]`, checksum = sum of bytes
//!   1..=31 modulo 256;
//! - `0x02`, no data: sent when the app opens the receiver, no reply seen;
//! - `0x20`, len 1, no data: sent every 15 s; the receiver echoes it. It is a
//!   keep-alive, not a battery read (an earlier probe with data `01` got the
//!   same echo);
//! - `0x05`, len 16: lighting; the data is the first 16 bytes of the USB
//!   lighting block (`04 13`), trailer `AA 55` included;
//! - `0x0C`, len 16: clock; the data is the first 14 bytes of the USB clock
//!   block (`04 28`) followed by `AA 55`;
//! - `0x14`, len 28 (last 16), idx 0..=20: per-key colours, the USB colour
//!   bank cut into pieces, after a `0x05` frame selecting custom mode
//!   (2026-12-10 capture, docs/captures/2026-12-10-original-app-24g-perkey.txt);
//! - `0x03`, len 4, idx = LED index: one key of the base layer, data = the
//!   USB keymap action; `0x09`, idx 0..: the macro library in 28-byte pieces
//!   plus a closing frame (2026-12-10 capture,
//!   docs/captures/2026-12-10-original-app-24g-keys-macros.txt);
//! - `0x0D`, len 4, idx = LED index: one key of the Fn layer, same data as
//!   `0x03`. Resetting a key sends its own code (`02 00 <usage> 00`), not
//!   zeros (2026-12-11 capture,
//!   docs/captures/2026-12-11-original-app-24g-fn-layer.txt);
//! - `0x0B`, len 28, idx 0: music rhythm, one frame about every 31 ms while
//!   the PC plays sound, nothing while it is silent; see [`music`]
//!   (2026-12-18 captures of the original app's "Music Rhythm" page through
//!   the receiver). Over 2.4 GHz the app streams no per-key colours: the
//!   keyboard draws the bars itself. Through the receiver the app has no
//!   "Real-time Lighting" page at all, only Lighting Mode, User Lighting and
//!   Music Rhythm (2026-12-19 capture);
//! - `0x10` / `0x12`: the whole base / Fn layer bank in 21 pieces, sent by
//!   the app when it switches layer, from its own database; not used by
//!   AJAZZ HUB;
//! - reply: the same cmd and len, zero data, valid checksum, 7–600 ms later
//!   (a key takes up to 600 ms).
//!   Replies can arrive late, after another command: match them by cmd.
//!
//! The 64-byte collection on MI_04 (`0xFF59`) is not used by the app.

use crate::frame::{Packet, TRAILER};
use crate::ops::music::{MUSIC_BANDS, MUSIC_LEVEL_MAX, MusicColour};
use crate::ops::{self, Operation};
use crate::session::ProtocolError;
use hub_i18n::tr;

pub const FRAME_LEN: usize = 33;
pub const DATA_LEN: usize = 28;

pub const CMD_OPEN: u8 = 0x02;
pub const CMD_LIGHTING: u8 = 0x05;
pub const CMD_CLOCK: u8 = 0x0C;
pub const CMD_PER_KEY: u8 = 0x14;
pub const CMD_KEY: u8 = 0x03;
pub const CMD_FN_KEY: u8 = 0x0D;
pub const CMD_MACROS: u8 = 0x09;
/// Sleep timer and key response level (captured 2026-12-11).
pub const CMD_SYSTEM: u8 = 0x07;
/// Music rhythm: the sound's levels, drawn by the keyboard (captured 2026-12-18).
pub const CMD_MUSIC: u8 = 0x0B;

/// Length of the lighting and clock data.
const BLOCK_LEN: usize = 16;

pub type Frame = [u8; FRAME_LEN];

pub fn checksum(frame: &Frame) -> u8 {
    frame[1..32].iter().fold(0u8, |a, &b| a.wrapping_add(b))
}

/// Frame with an explicit length byte (the keep-alive declares 1 byte but
/// carries none).
fn build(cmd: u8, len: u8, data: &[u8]) -> Frame {
    let mut f = [0u8; FRAME_LEN];
    f[1] = cmd;
    f[2] = len;
    f[4..4 + data.len()].copy_from_slice(data);
    f[32] = checksum(&f);
    f
}

pub fn encode(cmd: u8, index: u8, payload: &[u8]) -> Option<Frame> {
    if payload.len() > DATA_LEN {
        return None;
    }
    let mut f = build(cmd, payload.len() as u8, payload);
    f[3] = index;
    f[32] = checksum(&f);
    Some(f)
}

pub fn open() -> Frame {
    build(CMD_OPEN, 0, &[])
}

/// Lighting frame from a USB lighting block ([`crate::ops::lighting::encode`]).
pub fn lighting(block: &Packet) -> Frame {
    build(CMD_LIGHTING, BLOCK_LEN as u8, &block[..BLOCK_LEN])
}

/// Clock frame from a USB clock block ([`crate::ops::clock::encode`]).
pub fn clock(block: &Packet) -> Frame {
    let mut data = [0u8; BLOCK_LEN];
    data[..14].copy_from_slice(&block[..14]);
    data[14..].copy_from_slice(&TRAILER);
    build(CMD_CLOCK, BLOCK_LEN as u8, &data)
}

/// Per-key colour frames from the USB colour bank
/// ([`crate::ops::perkey::encode_bank`], 576 bytes ending `AA 55`): the bank
/// cut into 28-byte pieces, `idx` = piece number, so 20 frames of 28 bytes
/// and a last one of 16 (captured 2026-12-10, original app, User Lighting).
pub fn per_key(bank: &[u8]) -> Vec<Frame> {
    bank.chunks(DATA_LEN)
        .enumerate()
        .filter_map(|(i, piece)| encode(CMD_PER_KEY, i as u8, piece))
        .collect()
}

/// Sleep timer and key response level in one frame, as the original app
/// sends them (captured 2026-12-11, receiver 0C45:FDFD): data
/// `00 01 00 00 00 01 <sleep 0..3> 00 <level 1..5>`, then `AA 55` at 14.
/// Bytes 1 and 5 are always 1 in the capture; their meaning is unknown, so
/// they are sent exactly as the original app sends them.
pub fn system(sleep: ops::SleepTimer, response: u8) -> Frame {
    let mut data = [0u8; BLOCK_LEN];
    data[1] = 1;
    data[5] = 1;
    data[6] = sleep.code();
    data[8] = response;
    data[14..].copy_from_slice(&TRAILER);
    build(CMD_SYSTEM, BLOCK_LEN as u8, &data)
}

/// Pause between music frames, start to start: 31 ms in the 2026-12-18
/// capture, each frame acknowledged in between.
pub const MUSIC_INTERVAL: std::time::Duration = std::time::Duration::from_millis(31);
/// One music frame (captured 2026-12-18): data = bars' colour, background
/// colour (`00` = Off), background brightness in percent (0..=100), then the
/// 18 band levels (0..=[`MUSIC_LEVEL_MAX`], bass first), zeros to the end.
/// The page's Amplitude is not in the frame: the app scales the levels
/// before sending them (see [`crate::ops::music::music_level`]).
pub fn music(
    rhythm: MusicColour,
    background: Option<MusicColour>,
    background_brightness: u8,
    levels: &[u8; MUSIC_BANDS],
) -> Result<Frame, ProtocolError> {
    if background_brightness > 100 {
        return Err(ProtocolError::Invalid(
            tr(
                "luminosità dello sfondo oltre 100",
                "background brightness over 100",
            )
            .into(),
        ));
    }
    if background.is_some_and(|b| b.rgb().is_none()) {
        return Err(ProtocolError::Invalid(
            tr("sfondo non a tinta unita", "background not a solid colour").into(),
        ));
    }
    if levels.iter().any(|&l| l > MUSIC_LEVEL_MAX) {
        return Err(ProtocolError::Invalid(
            tr("livello audio oltre 6", "audio level over 6").into(),
        ));
    }
    let mut data = [0u8; DATA_LEN];
    data[0] = rhythm.code();
    data[1] = background.map_or(0, MusicColour::code);
    data[2] = background_brightness;
    data[3..3 + MUSIC_BANDS].copy_from_slice(levels);
    Ok(encode(CMD_MUSIC, 0, &data).expect("28 bytes fit"))
}

/// One key of the base layer: `idx` = the key's LED index, data = the same
/// 4-byte action as in the USB keymap bank (captured 2026-12-10: CapsLock →
/// Esc `03 04 37 | 02 00 29 00`, D → macro 1 `03 04 3a | 06 00 00 00`).
pub fn key(led: u8, action: [u8; 4]) -> Frame {
    encode(CMD_KEY, led, &action).expect("4 bytes fit")
}

/// One key of the Fn layer, as [`key`] (captured 2026-12-11: Fn+J → A
/// `0d 04 3e | 02 00 04 00`).
pub fn fn_key(led: u8, action: [u8; 4]) -> Frame {
    encode(CMD_FN_KEY, led, &action).expect("4 bytes fit")
}

/// The frames for single keys of a layer. A key back to its default sends
/// the key's own code, as the original app did resetting Fn+J
/// (`02 00 0d 00`); the Fn key itself has no code and keeps the zero action.
fn layer_keys(
    layer: ops::Layer,
    keys: &std::collections::BTreeMap<String, ops::KeyAction>,
) -> Result<Vec<Frame>, ProtocolError> {
    let frame = match layer {
        ops::Layer::Base => key,
        ops::Layer::Fn => fn_key,
    };
    // `encode_keys` keeps the map's order, so it zips with the map.
    Ok(ops::keymap::encode_keys(keys)?
        .into_iter()
        .zip(keys)
        .map(|((led, action), (id, wanted))| {
            let own = crate::layout::key(id).map_or(0, |k| k.usage);
            let action = if *wanted == ops::KeyAction::Default && own != 0 {
                [0x02, 0x00, own, 0x00]
            } else {
                action
            };
            frame(led, action)
        })
        .collect())
}

/// The macro library ([`crate::ops::macros::encode_data`]: index, headers,
/// events) cut into 28-byte pieces, the last one zero-padded, `idx` = piece
/// number; then one more frame, len 4, zero data with `AA 55` in its last
/// two data bytes (captured 2026-12-10: 424 bytes → 16 frames + the closing
/// one) [closing frame for other sizes: HYPOTHESIS, seen for one size].
pub fn macros(data: &[u8]) -> Vec<Frame> {
    let mut frames: Vec<Frame> = data
        .chunks(DATA_LEN)
        .enumerate()
        .map(|(i, piece)| {
            let mut padded = [0u8; DATA_LEN];
            padded[..piece.len()].copy_from_slice(piece);
            encode(CMD_MACROS, i as u8, &padded).expect("28 bytes fit")
        })
        .collect();
    let mut close = [0u8; DATA_LEN];
    close[DATA_LEN - 2..].copy_from_slice(&TRAILER);
    let mut last = build(CMD_MACROS, 4, &close);
    last[3] = frames.len() as u8;
    last[32] = checksum(&last);
    frames.push(last);
    frames
}

/// Most macro frames: the index takes 15, so at most 240 more frames of
/// events (`idx` is one byte).
const MAX_MACRO_FRAMES: usize = 255;

/// The frames for an operation the receiver accepts, in sending order:
/// on-board lighting, clock, per-key colours, keys of either layer one by
/// one and the macro library. Every other operation needs the USB cable.
pub fn for_operation(operation: &Operation) -> Result<Vec<Frame>, ProtocolError> {
    match operation {
        Operation::SetLighting(effect) => Ok(vec![lighting(&ops::lighting::encode(effect)?)]),
        Operation::SyncClock(time) => Ok(vec![clock(&ops::clock::encode(time)?)]),
        Operation::SetSystem { sleep, response } => Ok(vec![system(*sleep, *response)]),
        // As over the cable: custom mode first, then the colour bank.
        Operation::SetPerKey { colors, brightness } => {
            let mode = ops::perkey::mode_packet(*brightness)?;
            let mut frames = vec![lighting(&mode)];
            frames.extend(per_key(&ops::perkey::encode_bank(colors)?));
            Ok(frames)
        }
        Operation::SetKeys { layer, keys } => layer_keys(*layer, keys),
        Operation::SetMacros(set) => {
            let frames = macros(&ops::macros::encode_data(set)?);
            if frames.len() > MAX_MACRO_FRAMES {
                return Err(ProtocolError::Invalid(
                    tr("macro troppo lunghe", "macros too long").into(),
                ));
            }
            Ok(frames)
        }
        _ => Err(ProtocolError::NotSupported(
            "via 2.4 GHz only lighting, per-key colours, clock, single keys and macros",
        )),
    }
}

/// Whether [`for_operation`] accepts the operation.
pub fn supports(operation: &Operation) -> bool {
    matches!(
        operation,
        Operation::SetLighting(_)
            | Operation::SyncClock(_)
            | Operation::SetSystem { .. }
            | Operation::SetPerKey { .. }
            | Operation::SetKeys { .. }
            | Operation::SetMacros(_)
    )
}

/// Validates a frame's layout and checksum.
pub fn check(frame: &Frame) -> bool {
    frame[0] == 0 && usize::from(frame[2]) <= DATA_LEN && frame[32] == checksum(frame)
}

/// Whether `reply` says no keyboard is linked to the receiver: `00 55 FC 04`
/// and zeros, without a checksum, seen in answer to the keep-alive while the
/// keyboard was switched off (2026-12-10 capture).
pub fn not_linked(reply: &Frame) -> bool {
    reply[..4] == [0x00, 0x55, 0xFC, 0x04]
}

/// Whether `reply` is the receiver's acknowledgement of `sent`: same cmd and
/// len, valid checksum.
pub fn acknowledges(reply: &Frame, sent: &Frame) -> bool {
    check(reply) && reply[1] == sent[1] && reply[2] == sent[2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::clock::{self, ClockTime};
    use crate::ops::lighting::{self, ColourMode, Direction, LightingEffect, LightingMode};

    fn parse(hex: &str) -> Frame {
        let v: Vec<u8> = hex
            .split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect();
        v.try_into().unwrap()
    }

    fn levels(first: &[u8]) -> [u8; MUSIC_BANDS] {
        let mut l = [0u8; MUSIC_BANDS];
        l[..first.len()].copy_from_slice(first);
        l
    }

    /// Frames of the 2026-12-18 captures, byte for byte.
    #[test]
    fn music_frames_match_the_capture() {
        // Rhythm Rainbow, background Red at 52 %.
        assert_eq!(
            music(
                MusicColour::Rainbow,
                Some(MusicColour::Red),
                52,
                &levels(&[2, 4, 4, 3, 2, 0, 1])
            )
            .unwrap(),
            parse(
                "00 0b 1c 00 02 07 34 02 04 04 03 02 00 01 00 00 00 00 00 00 00 00 00 00 \
                 00 00 00 00 00 00 00 00 74"
            )
        );
        // Rhythm Green/Yellow/Red, background Off at 100 %.
        assert_eq!(
            music(MusicColour::GreenYellowRed, None, 100, &levels(&[1, 1])).unwrap(),
            parse(
                "00 0b 1c 00 01 00 64 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
                 00 00 00 00 00 00 00 00 8e"
            )
        );
        // Last band used: 18 levels end at byte 24.
        let mut all = [0u8; MUSIC_BANDS];
        all[MUSIC_BANDS - 1] = 1;
        let f = music(MusicColour::Green, Some(MusicColour::Green), 52, &all).unwrap();
        assert_eq!((f[4], f[5], f[6], f[24], f[25]), (0x0b, 0x0b, 0x34, 1, 0));
    }

    #[test]
    fn music_frame_limits() {
        let quiet = [0u8; MUSIC_BANDS];
        assert!(music(MusicColour::Red, None, 101, &quiet).is_err());
        assert!(music(MusicColour::Red, Some(MusicColour::Rainbow), 50, &quiet).is_err());
        assert!(music(MusicColour::Red, None, 50, &[7; MUSIC_BANDS]).is_err());
    }

    #[test]
    fn roundtrip_and_checksum() {
        let f = encode(0x05, 0, &[0x01, 0xFF, 0x80]).unwrap();
        assert_eq!(
            f[32],
            (0x05u8)
                .wrapping_add(3)
                .wrapping_add(0x01)
                .wrapping_add(0xFF)
                .wrapping_add(0x80)
        );
        assert!(check(&f));
        let mut bad = f;
        bad[5] ^= 1;
        assert!(!check(&bad));
        assert!(encode(0, 0, &[0; 29]).is_none());
    }

    #[test]
    fn fixture_open() {
        assert_eq!(
            open(),
            parse(
                "00 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 02"
            )
        );
    }

    /// Static red, brightness 5, speed 3, as the original app sent it at 50.6 s.
    #[test]
    fn fixture_static_red() {
        let block = lighting::encode(&LightingEffect {
            mode: LightingMode::Static,
            color: [0xFF, 0, 0],
            colour_mode: ColourMode::Fixed,
            brightness: 5,
            speed: 3,
            direction: Direction::Right,
        })
        .unwrap();
        assert_eq!(
            lighting(&block),
            parse(
                "00 05 10 00 01 ff 00 00 00 00 00 00 00 05 03 00 00 00 aa 55 00 00 00 00 00 00 00 00 00 00 00 00 1c"
            )
        );
    }

    /// The clock at 2026-12-09 20:52:40, a Wednesday.
    #[test]
    fn fixture_clock() {
        let block = clock::encode(&ClockTime {
            year: 2026,
            month: 12,
            day: 9,
            hour: 20,
            minute: 52,
            second: 40,
        })
        .unwrap();
        assert_eq!(
            clock(&block),
            parse(
                "00 0c 10 00 00 01 5a 1a 0c 09 14 34 28 00 03 00 00 00 aa 55 00 00 00 00 00 00 00 00 00 00 00 00 18"
            )
        );
    }

    #[test]
    fn operations_map_to_the_captured_frames() {
        let red = LightingEffect {
            mode: LightingMode::Static,
            color: [0xFF, 0, 0],
            colour_mode: ColourMode::Fixed,
            brightness: 5,
            speed: 3,
            direction: Direction::Right,
        };
        let op = Operation::SetLighting(red);
        assert!(supports(&op));
        assert_eq!(
            for_operation(&op).unwrap(),
            [lighting(&lighting::encode(&red).unwrap())]
        );
        let time = ClockTime {
            year: 2026,
            month: 12,
            day: 9,
            hour: 20,
            minute: 52,
            second: 40,
        };
        let op = Operation::SyncClock(time);
        assert!(supports(&op));
        assert_eq!(
            for_operation(&op).unwrap(),
            [clock(&clock::encode(&time).unwrap())]
        );
        let keymap = Operation::SetKeymap {
            layer: ops::Layer::Base,
            map: Default::default(),
        };
        assert!(!supports(&keymap));
        assert!(for_operation(&keymap).is_err());
    }

    /// CapsLock → Esc, then D → macro 1 played once (2026-12-10 capture).
    #[test]
    fn fixture_keys() {
        use ops::KeyAction;
        let mut keys = std::collections::BTreeMap::new();
        keys.insert(
            "CapsLock".to_owned(),
            KeyAction::Key {
                modifiers: 0,
                usage: 0x29,
            },
        );
        keys.insert(
            "D".to_owned(),
            KeyAction::Macro {
                index: 0,
                mode: ops::MacroMode::Once,
            },
        );
        let op = Operation::SetKeys {
            layer: ops::Layer::Base,
            keys,
        };
        assert!(supports(&op));
        assert_eq!(
            for_operation(&op).unwrap(),
            [
                parse(
                    "00 03 04 37 02 00 29 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 69"
                ),
                parse(
                    "00 03 04 3a 06 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 47"
                ),
            ]
        );
    }

    /// Fn+J → A, then Fn+J back to its default (2026-12-11 capture).
    #[test]
    fn fixture_system() {
        // Captured 2026-12-11: sleep "No Sleep", level 3; sleep 30 min, level 2.
        let level3 = "00 07 10 00 00 01 00 00 00 01 00 00 03 00 00 00 00 00 aa 55 00 00 00 00 00 00 00 00 00 00 00 00 1b";
        let sleep30 = "00 07 10 00 00 01 00 00 00 01 03 00 02 00 00 00 00 00 aa 55 00 00 00 00 00 00 00 00 00 00 00 00 1d";
        let hex = |f: &Frame| {
            f.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(hex(&system(ops::SleepTimer::Never, 3)), level3);
        assert_eq!(hex(&system(ops::SleepTimer::ThirtyMinutes, 2)), sleep30);
        let op = Operation::SetSystem {
            sleep: ops::SleepTimer::Never,
            response: 3,
        };
        assert!(supports(&op));
        assert_eq!(
            for_operation(&op).unwrap(),
            vec![system(ops::SleepTimer::Never, 3)]
        );
    }

    #[test]
    fn fixture_fn_keys() {
        use ops::KeyAction;
        let op = |action| Operation::SetKeys {
            layer: ops::Layer::Fn,
            keys: [("J".to_owned(), action)].into(),
        };
        let to_a = op(KeyAction::Key {
            modifiers: 0,
            usage: 0x04,
        });
        assert!(supports(&to_a));
        assert_eq!(
            for_operation(&to_a).unwrap(),
            [parse(
                "00 0d 04 3e 02 00 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 55"
            )]
        );
        assert_eq!(
            for_operation(&op(KeyAction::Default)).unwrap(),
            [parse(
                "00 0d 04 3e 02 00 0d 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 5e"
            )]
        );
        // The base layer resets the same way, with its own command.
        let base = Operation::SetKeys {
            layer: ops::Layer::Base,
            keys: [("CapsLock".to_owned(), KeyAction::Default)].into(),
        };
        assert_eq!(
            for_operation(&base).unwrap(),
            [key(55, [0x02, 0x00, 0x39, 0x00])]
        );
    }

    #[test]
    fn captured_replies_acknowledge_their_command() {
        let lighting_reply = parse(
            "00 05 10 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 15",
        );
        let clock_reply = parse(
            "00 0c 10 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 1c",
        );
        let block = lighting::encode(&LightingEffect::default()).unwrap();
        let sent = lighting(&block);
        assert!(acknowledges(&lighting_reply, &sent));
        assert!(!acknowledges(&clock_reply, &sent));
        assert!(acknowledges(&open(), &open()));
    }

    #[test]
    fn receiver_without_keyboard() {
        let reply = parse(
            "00 55 fc 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
        );
        assert!(not_linked(&reply));
        assert!(!acknowledges(&reply, &open()));
        assert!(!not_linked(&open()));
    }
}
