//! Key remapping (04 11 base layer, 04 27 Fn layer). Static analysis only.

use crate::frame::{TRAILER, blocks, op};
use crate::layout::{ANSI, BANK_SLOTS};
use crate::session::{ProtocolError, Timing, write_blocks};
use crate::transport::Transport;
use hub_i18n::tr;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const BANK_LEN: usize = BANK_SLOTS * 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layer {
    Base,
    Fn,
}

impl Layer {
    pub fn label(self) -> &'static str {
        match self {
            Layer::Base => "livello base",
            Layer::Fn => "livello Fn",
        }
    }

    fn op(self) -> u8 {
        match self {
            Layer::Base => op::KEYMAP_BASE,
            Layer::Fn => op::KEYMAP_FN,
        }
    }
}

/// Modifier mask used by page 2 (left: Ctrl 01, Shift 02, Alt 04, Win 08; right ×16).
pub mod modifier {
    pub const CTRL: u8 = 0x01;
    pub const SHIFT: u8 = 0x02;
    pub const ALT: u8 = 0x04;
    pub const WIN: u8 = 0x08;
}

/// What a key does. Slots not in the map keep the firmware default (page 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyAction {
    Default,
    /// Page 2: modifiers + HID usage (a bare modifier usage E0–E7 becomes a mask).
    Key {
        modifiers: u8,
        usage: u8,
    },
    /// Page 1: mouse button (1 left, 2 right, 4 middle) [sub-action 1 = click, hypothesis].
    Mouse {
        button: u8,
    },
    /// Page 5, 03: key disabled.
    Disabled,
    /// Page 6: macro `index` (0-based) played as `mode`.
    Macro {
        index: u8,
        #[serde(default)]
        mode: MacroMode,
    },
}

/// How a key plays its macro: bytes 2–3 of the page-6 action. All four modes
/// captured from the original app on 2026-12-09: "Play Once" `00 00`, "Play
/// Multiple Times" `01 <n>`, "Stop when key is pressed again" `02 00`,
/// "Release to stop" `03 00`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MacroMode {
    #[default]
    Once,
    /// Repeats `n` times (1–255).
    Times(u8),
    /// Repeats until the key is pressed again.
    UntilPressedAgain,
    /// Repeats while the key is held.
    WhileHeld,
}

impl MacroMode {
    fn bytes(self) -> [u8; 2] {
        match self {
            MacroMode::Once => [0x00, 0x00],
            MacroMode::Times(n) => [0x01, n.max(1)],
            MacroMode::UntilPressedAgain => [0x02, 0x00],
            MacroMode::WhileHeld => [0x03, 0x00],
        }
    }
}

/// Usages of the modifiers in `mask` (Ctrl, Shift, Alt, Win; left then right).
fn modifier_usages(mask: u8) -> impl Iterator<Item = u8> {
    // Bit i of the mask is HID usage E0 + i.
    (0..8u8)
        .filter(move |i| mask & (1 << i) != 0)
        .map(|i| 0xE0 + i)
}

/// A combination fits page 7 with at most 3 usages in total.
pub const MAX_COMBO_KEYS: usize = 3;

impl KeyAction {
    /// Encoding of the original app (captured 2026-12-09):
    /// - a single key is page 2 `02 00 <usage> 00` (Fn+J → A: `02 00 04 00`);
    /// - a combination is page 7 with the usages in order, modifiers first
    ///   (Win+D: `07 E3 07 00`); several modifiers in ascending usage
    ///   (Ctrl+Shift+A: `07 E0 E1 04`, captured 2026-12-09). The app allows 3
    ///   keys at most.
    /// - disabled `05 03 00 00`, macro `06 <index> <mode> <n>`.
    pub fn encode(self) -> [u8; 4] {
        match self {
            KeyAction::Default => [0, 0, 0, 0],
            KeyAction::Key {
                modifiers: 0,
                usage,
            } => [0x02, 0x00, usage, 0x00],
            KeyAction::Key { modifiers, usage } => {
                let mut out = [0x07, 0, 0, 0];
                for (slot, u) in out[1..]
                    .iter_mut()
                    .zip(modifier_usages(modifiers).chain(std::iter::once(usage)))
                {
                    *slot = u;
                }
                out
            }
            KeyAction::Mouse { button } => [0x01, 0x01, button, 0x00],
            KeyAction::Disabled => [0x05, 0x03, 0x00, 0x00],
            KeyAction::Macro { index, mode } => {
                let [m, n] = mode.bytes();
                [0x06, index, m, n]
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Keymap {
    /// Overrides by key id.
    pub keys: BTreeMap<String, KeyAction>,
}

/// Each key's LED index and 4-byte action, checked.
pub fn encode_keys(
    keys: &BTreeMap<String, KeyAction>,
) -> Result<Vec<(u8, [u8; 4])>, ProtocolError> {
    keys.iter()
        .map(|(id, action)| {
            let k = crate::layout::key(id).ok_or_else(|| {
                ProtocolError::Invalid(hub_i18n::tr!(
                    "tasto sconosciuto: {id}",
                    "unknown key: {id}"
                ))
            })?;
            if let KeyAction::Key { modifiers, .. } = action
                && modifier_usages(*modifiers).count() + 1 > MAX_COMBO_KEYS
            {
                return Err(ProtocolError::Invalid(tr!(
                    "{id}: al massimo {MAX_COMBO_KEYS} tasti in una combinazione",
                    "{id}: at most {MAX_COMBO_KEYS} keys in a combination"
                )));
            }
            if k.id == "Fn" && *action != KeyAction::Default {
                return Err(ProtocolError::Invalid(
                    tr(
                        "il tasto Fn non è rimappabile",
                        "the Fn key cannot be remapped",
                    )
                    .into(),
                ));
            }
            Ok((k.led, action.encode()))
        })
        .collect()
}

/// Refuses a remap of a key the Fn layer keeps for the firmware
/// ([`crate::layout::FN_LAYER_LOCKED`]); going back to the default is allowed.
pub fn check_layer(layer: Layer, keys: &BTreeMap<String, KeyAction>) -> Result<(), ProtocolError> {
    if layer != Layer::Fn {
        return Ok(());
    }
    match keys
        .iter()
        .find(|(id, a)| **a != KeyAction::Default && crate::layout::fn_layer_locked(id))
    {
        Some((id, _)) => Err(ProtocolError::Invalid(tr!(
            "{id}: non rimappabile nel livello Fn",
            "{id}: cannot be remapped in the Fn layer"
        ))),
        None => Ok(()),
    }
}

/// The keys whose action differs between `from` and `to`, with their new action.
pub fn changes(from: &Keymap, to: &Keymap) -> BTreeMap<String, KeyAction> {
    let get = |m: &Keymap, id: &str| m.keys.get(id).copied().unwrap_or(KeyAction::Default);
    from.keys
        .keys()
        .chain(to.keys.keys())
        .filter(|id| get(from, id) != get(to, id))
        .map(|id| (id.clone(), get(to, id)))
        .collect()
}

/// 144 × `[page, p1, p2, p3]` at `led * 4`, `AA 55` at 574..575.
pub fn encode(m: &Keymap) -> Result<[u8; BANK_LEN], ProtocolError> {
    let mut bank = [0u8; BANK_LEN];
    for (led, action) in encode_keys(&m.keys)? {
        let at = led as usize * 4;
        bank[at..at + 4].copy_from_slice(&action);
    }
    debug_assert!(ANSI.iter().all(|k| (k.led as usize) < BANK_SLOTS - 1));
    bank[BANK_LEN - 2..].copy_from_slice(&TRAILER);
    Ok(bank)
}

pub fn apply<T: Transport + ?Sized>(
    t: &mut T,
    layer: Layer,
    m: &Keymap,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let bank = encode(m)?;
    write_blocks(t, 1, layer.op(), 0, &blocks(&bank), timing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::MockTransport;

    #[test]
    fn fn_layer_refuses_the_locked_keys_only() {
        let esc = KeyAction::Key {
            modifiers: 0,
            usage: 0x29,
        };
        let keys = |id: &str, a| BTreeMap::from([(id.to_owned(), a)]);
        assert!(check_layer(Layer::Fn, &keys("Home", esc)).is_err());
        assert!(check_layer(Layer::Fn, &keys("MetaLeft", esc)).is_err());
        assert!(check_layer(Layer::Fn, &keys("Home", KeyAction::Default)).is_ok());
        assert!(check_layer(Layer::Fn, &keys("J", esc)).is_ok());
        assert!(check_layer(Layer::Base, &keys("Home", esc)).is_ok());
        for id in crate::layout::FN_LAYER_LOCKED {
            assert!(crate::layout::key(id).is_some(), "{id}");
        }
    }

    #[test]
    fn fixture_caps_to_ctrl_and_ctrl_c() {
        let mut m = Keymap::default();
        m.keys.insert(
            "CapsLock".into(),
            KeyAction::Key {
                modifiers: 0,
                usage: 0xE0,
            },
        );
        m.keys.insert(
            "F1".into(),
            KeyAction::Key {
                modifiers: modifier::CTRL,
                usage: 0x06,
            },
        );
        m.keys.insert("Esc".into(), KeyAction::Disabled);
        let bank = encode(&m).unwrap();
        assert_eq!(&bank[55 * 4..56 * 4], &[0x02, 0x00, 0xE0, 0x00]);
        assert_eq!(&bank[2 * 4..3 * 4], &[0x07, 0xE0, 0x06, 0x00]);
        assert_eq!(&bank[4..8], &[0x05, 0x03, 0, 0]);
        assert_eq!(&bank[574..], &[0xAA, 0x55]);
    }

    #[test]
    fn macro_actions_match_original_app() {
        let a = |mode| KeyAction::Macro { index: 0, mode }.encode();
        assert_eq!(a(MacroMode::Once), [0x06, 0x00, 0x00, 0x00]);
        assert_eq!(a(MacroMode::WhileHeld), [0x06, 0x00, 0x03, 0x00]);
        assert_eq!(a(MacroMode::Times(1)), [0x06, 0x00, 0x01, 0x01]);
        assert_eq!(a(MacroMode::UntilPressedAgain), [0x06, 0x00, 0x02, 0x00]);
    }

    #[test]
    fn keys_match_original_app() {
        let k = |modifiers, usage| KeyAction::Key { modifiers, usage }.encode();
        assert_eq!(k(0, 0x04), [0x02, 0x00, 0x04, 0x00], "Fn+J → A");
        assert_eq!(k(modifier::WIN, 0x07), [0x07, 0xE3, 0x07, 0x00], "Win+D");
        assert_eq!(KeyAction::Disabled.encode(), [0x05, 0x03, 0x00, 0x00]);
    }

    /// F12 = Ctrl+Shift+A set in the original app, 2026-12-09.
    #[test]
    fn fixture_ctrl_shift_a() {
        let k = KeyAction::Key {
            modifiers: modifier::SHIFT | modifier::CTRL,
            usage: 0x04,
        };
        assert_eq!(k.encode(), [0x07, 0xE0, 0xE1, 0x04]);
    }

    #[test]
    fn combination_of_four_keys_is_refused() {
        let mut m = Keymap::default();
        m.keys.insert(
            "F1".into(),
            KeyAction::Key {
                modifiers: modifier::CTRL | modifier::SHIFT | modifier::ALT,
                usage: 0x29,
            },
        );
        assert!(encode(&m).is_err());
    }

    #[test]
    fn fn_key_cannot_be_remapped() {
        let mut m = Keymap::default();
        m.keys.insert("Fn".into(), KeyAction::Disabled);
        assert!(encode(&m).is_err());
    }

    #[test]
    fn base_layer_uses_0x11() {
        let mut t = MockTransport::new();
        apply(&mut t, Layer::Base, &Keymap::default(), &Timing::default()).unwrap();
        assert_eq!(
            t.control_ops(),
            [op::START, op::KEYMAP_BASE, op::COMMIT, op::FINISH]
        );
        let sent = t.sent_features();
        assert_eq!(sent[0][8], 1, "START flag");
        assert_eq!(sent[1][8], 9, "bank block count");
        assert_eq!(sent.len(), 3 + 9 + 1);
        assert_eq!(
            &sent[10][62..],
            &[0xAA, 0x55],
            "trailer at the end of block 9"
        );
    }

    #[test]
    fn fn_layer_uses_0x27() {
        let mut t = MockTransport::new();
        apply(&mut t, Layer::Fn, &Keymap::default(), &Timing::default()).unwrap();
        assert_eq!(t.control_ops()[1], 0x27);
        assert_eq!(t.sent_features()[1][8], 9);
    }
}
