//! High-level operations and their execution over a [`Transport`].

pub mod clock;
pub mod effects;
pub mod keymap;
pub mod lighting;
pub mod macros;
pub mod music;
pub mod perkey;
pub mod realtime;
pub mod sleep;
pub mod stream;
pub mod tft;

use crate::catalog::{self, CommandSpec};
use crate::session::{ProtocolError, Timing};
use crate::transport::Transport;
use hub_i18n::tr;

pub use clock::ClockTime;
pub use keymap::{KeyAction, Keymap, Layer, MacroMode};
pub use lighting::{Direction, LightingEffect, LightingMode};
pub use macros::{Macro, MacroEvent, MacroSet};
pub use perkey::{PerKeyColors, Rgb};
pub use sleep::{SleepLayout, SleepTimer};
pub use tft::TftImage;

/// One user-level change to the keyboard.
#[derive(Debug, Clone, PartialEq)]
pub enum Operation {
    SetLighting(LightingEffect),
    SetPerKey {
        colors: PerKeyColors,
        brightness: u8,
    },
    SyncClock(ClockTime),
    SetSleep(SleepTimer, SleepLayout),
    /// Sleep timer and key response level (1..=5) together, in one block as
    /// the original app sends them over the cable and the 2.4 GHz receiver
    /// (both captured 2026-12-11).
    SetSystem {
        sleep: SleepTimer,
        response: u8,
    },
    SetKeymap {
        layer: Layer,
        map: Keymap,
    },
    /// Only the keys listed, the others untouched (`Default` gives a key its
    /// default back). The 2.4 GHz receiver writes keys one at a time; over
    /// USB the whole layer is written with [`Operation::SetKeymap`].
    SetKeys {
        layer: Layer,
        keys: std::collections::BTreeMap<String, KeyAction>,
    },
    SetMacros(MacroSet),
    UploadTft(TftImage),
    /// A finite stream of per-key frames (phase 11): lights off, frames, lights off.
    StreamFrames {
        frames: Vec<PerKeyColors>,
        interval: std::time::Duration,
    },
}

impl Operation {
    /// Catalogue entries this operation sends.
    pub fn commands(&self) -> Vec<&'static CommandSpec> {
        let mut c = vec![&catalog::SESSION];
        c.push(match self {
            Operation::SetLighting(_) => &catalog::LIGHTING,
            Operation::SetPerKey { .. } => &catalog::RGB_BANK,
            Operation::SyncClock(_) => &catalog::CLOCK,
            Operation::SetSleep(..) => &catalog::SLEEP,
            Operation::SetSystem { .. } => &catalog::SLEEP,
            Operation::SetKeymap { .. } | Operation::SetKeys { .. } => &catalog::KEYMAP,
            Operation::SetMacros(_) => &catalog::MACROS,
            Operation::UploadTft(_) => &catalog::TFT,
            Operation::StreamFrames { .. } => &catalog::RGB_STREAM,
        });
        if matches!(self, Operation::StreamFrames { .. }) {
            c.push(&catalog::LIGHTING);
        }
        if matches!(self, Operation::SetPerKey { .. }) {
            c.push(&catalog::CUSTOM_MODE);
        }
        c
    }

    pub fn title(&self) -> String {
        match self {
            Operation::SetLighting(e) => format!("Luce: {}", e.mode.name()),
            Operation::SetPerKey { .. } => tr("Colori per tasto", "Per-key colours").into(),
            Operation::SyncClock(t) => format!(
                "Orologio: {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                t.year, t.month, t.day, t.hour, t.minute, t.second
            ),
            Operation::SetSleep(s, layout) => match layout {
                SleepLayout::CodeAtByte6 => format!("Sospensione: {}", s.label()),
                l => format!("Sospensione: {} (codice al byte {})", s.label(), l.offset()),
            },
            Operation::SetSystem { sleep, response } => {
                format!(
                    "Sospensione: {}, risposta tasti: livello {response}",
                    sleep.label()
                )
            }
            Operation::SetKeymap { layer, .. } => format!("Keymap: {}", layer.label()),
            Operation::SetKeys { layer, keys } => {
                format!("Keymap: {}, {} tasti", layer.label(), keys.len())
            }
            Operation::SetMacros(m) => format!("Macro: {}", m.macros.len()),
            Operation::UploadTft(i) => format!("Display: {} fotogrammi", i.frames.len()),
            Operation::StreamFrames { frames, .. } => {
                tr!(
                    "Luci in tempo reale: {} fotogrammi",
                    "Real-time lighting: {} frames",
                    frames.len()
                )
            }
        }
    }

    /// Checks the input without touching any transport.
    pub fn validate(&self) -> Result<(), ProtocolError> {
        match self {
            Operation::SetLighting(e) => lighting::encode(e).map(|_| ()),
            Operation::SetPerKey { colors, brightness } => {
                perkey::encode_bank(colors)?;
                perkey::mode_packet(*brightness).map(|_| ())
            }
            Operation::SyncClock(t) => clock::encode(t).map(|_| ()),
            Operation::SetSleep(..) => Ok(()),
            Operation::SetSystem { response, .. } => {
                if (1..=5).contains(response) {
                    Ok(())
                } else {
                    Err(ProtocolError::Invalid(tr!(
                        "livello di risposta {response} fuori da 1..=5",
                        "response level {response} outside 1..=5"
                    )))
                }
            }
            Operation::SetKeymap { layer, map } => {
                keymap::check_layer(*layer, &map.keys)?;
                keymap::encode(map).map(|_| ())
            }
            Operation::SetKeys { layer, keys } => {
                keymap::check_layer(*layer, keys)?;
                keymap::encode_keys(keys).map(|_| ())
            }
            Operation::SetMacros(m) => macros::encode(m).map(|_| ()),
            Operation::UploadTft(i) => tft::encode(i).map(|_| ()),
            Operation::StreamFrames { frames, .. } => frames
                .iter()
                .try_for_each(|f| stream::encode_frame(f).map(|_| ())),
        }
    }

    /// Runs the operation. With a [`crate::RecordingTransport`] this is a dry run.
    pub fn execute<T: Transport + ?Sized>(
        &self,
        t: &mut T,
        timing: &Timing,
    ) -> Result<(), ProtocolError> {
        self.validate()?;
        match self {
            Operation::SetLighting(e) => lighting::apply(t, e, timing),
            Operation::SetPerKey { colors, brightness } => {
                perkey::apply(t, colors, *brightness, timing)
            }
            Operation::SyncClock(c) => clock::apply(t, c, timing),
            Operation::SetSleep(s, layout) => sleep::apply(t, *s, *layout, timing),
            Operation::SetSystem { sleep, response } => {
                sleep::apply_system(t, *sleep, *response, timing)
            }
            Operation::SetKeymap { layer, map } => keymap::apply(t, *layer, map, timing),
            Operation::SetKeys { .. } => Err(ProtocolError::NotSupported(tr(
                "via USB si scrive tutto il livello",
                "over USB the whole layer is written",
            ))),
            Operation::SetMacros(m) => macros::apply(t, m, timing),
            Operation::UploadTft(i) => tft::apply(t, i, timing),
            Operation::StreamFrames { frames, interval } => {
                stream::play(t, frames, *interval, timing)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Verification;
    use crate::transport::MockTransport;

    /// One instance of every operation.
    fn samples() -> Vec<Operation> {
        vec![
            Operation::SetLighting(LightingEffect::default()),
            Operation::SetPerKey {
                colors: PerKeyColors::filled(Rgb(1, 2, 3)),
                brightness: 5,
            },
            Operation::SyncClock(ClockTime {
                year: 2026,
                month: 12,
                day: 8,
                hour: 9,
                minute: 0,
                second: 0,
            }),
            Operation::SetSleep(SleepTimer::FiveMinutes, SleepLayout::default()),
            Operation::SetKeymap {
                layer: Layer::Base,
                map: Keymap::default(),
            },
            Operation::SetMacros(MacroSet {
                macros: vec![Macro {
                    name: "a".into(),
                    events: vec![MacroEvent::Delay { ms: 10 }],
                }],
            }),
            Operation::UploadTft(TftImage {
                frames: vec![vec![0; tft::FRAME_LEN]],
                delays_ms: vec![],
            }),
            Operation::StreamFrames {
                frames: stream::sweep_test(2),
                interval: std::time::Duration::ZERO,
            },
        ]
    }

    /// Phase 5 exit criterion: every planned command (all but the
    /// `Unknown` ones, which have no encoder) is reached by an operation,
    /// and that operation really sends the command code.
    #[test]
    fn every_planned_command_is_exercised() {
        let runs: Vec<(Operation, Vec<u8>)> = samples()
            .into_iter()
            .map(|o| {
                let mut t = MockTransport::new();
                o.execute(&mut t, &Timing::default()).unwrap();
                // The original app ends a macro upload with COMMIT, without FINISH.
                let last = if matches!(o, Operation::SetMacros(_)) {
                    crate::frame::op::COMMIT
                } else {
                    crate::frame::op::FINISH
                };
                assert_eq!(t.control_ops().last(), Some(&last), "{}", o.title());
                (o, t.control_ops())
            })
            .collect();
        for spec in catalog::ALL
            .iter()
            // The 2.4 GHz frames are not USB operations (crate::dongle).
            .filter(|c| c.verification != Verification::Unknown && c.id != catalog::DONGLE.id)
        {
            let hit = runs
                .iter()
                .any(|(o, ops)| o.commands().contains(&spec) && ops.contains(&spec.op));
            assert!(hit, "nessuna operazione copre {}", spec.id);
        }
    }

    /// The planned commands that are not yet covered are exactly the ones
    /// whose format is unknown; a new catalogue entry must update this list.
    #[test]
    fn uncovered_commands_are_the_unknown_ones() {
        let unknown: Vec<_> = catalog::ALL
            .iter()
            .filter(|c| c.verification == Verification::Unknown)
            .map(|c| c.id)
            .collect();
        assert_eq!(unknown, ["rgb-read"]);
    }
}
