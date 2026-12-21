//! A running real-time or music lighting session (roadmap phase 11): the effects of
//! [`hub_protocol::ops::effects`] computed on a background thread and streamed with
//! `hub_device::write::stream`, the sound captured only for the music
//! effects.
//!
//! The effect and colour can change while it runs. Stopping ends the stream
//! the way the original app does (lights off); then the lighting AJAZZ HUB
//! last applied, if any, is sent again so the keyboard is as it was.

use crate::audio::Loopback;
use hub_device::DetectedDevice;
use hub_device::write;
use hub_i18n::tr;
use hub_protocol::dongle;
use hub_protocol::layout::ANSI;
use hub_protocol::ops::PerKeyColors;
use hub_protocol::ops::effects::{
    BANDS, Engine, MusicStyle, PcEffect, SPECTRUM_ROWS, hue_rgb, spectrum,
};
use hub_protocol::ops::music::{self, MUSIC_BANDS, MusicColour};
use hub_protocol::{Operation, Timing};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the session shows, editable while it runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub effect: PcEffect,
    pub colour: [u8; 3],
    /// Colorful and Lighting Speed of the Real-time Lighting page.
    pub colourful: bool,
    pub speed: u8,
    /// The "Music Rhythm" page: over cable the bars are drawn here, through
    /// the 2.4 GHz receiver by the keyboard.
    pub music: MusicStyle,
    /// The keys the Real-time Lighting page lights.
    pub keys: KeySet,
}

/// The keys a Real-time Lighting effect lights, as chosen on the original
/// app's page (Select All, Numeric, WASD); the others stay off. Bit `n` is
/// key `n` of [`ANSI`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeySet(u128);

impl KeySet {
    pub const ALL: KeySet = KeySet((1u128 << ANSI.len()) - 1);

    /// The number row, 1 to 0: the keyboard has no keypad.
    pub fn numeric() -> Self {
        Self::of(&["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"])
    }

    pub fn wasd() -> Self {
        Self::of(&["W", "A", "S", "D"])
    }

    fn of(ids: &[&str]) -> Self {
        Self(
            ids.iter()
                .filter_map(|id| Self::bit(id))
                .fold(0, |m, b| m | b),
        )
    }

    fn bit(id: &str) -> Option<u128> {
        ANSI.iter().position(|k| k.id == id).map(|n| 1u128 << n)
    }

    pub fn contains(self, id: &str) -> bool {
        Self::bit(id).is_some_and(|b| self.0 & b != 0)
    }

    /// Adds or removes one key.
    pub fn toggle(&mut self, id: &str) {
        if let Some(b) = Self::bit(id) {
            self.0 ^= b;
        }
    }

    /// Turns off the keys left out.
    pub fn apply(self, frame: &mut PerKeyColors) {
        frame.keys.retain(|id, _| self.contains(id));
    }
}

/// Whether the session goes through the 2.4 GHz receiver.
pub fn through_receiver(device: &DetectedDevice) -> bool {
    device
        .recognition
        .as_ref()
        .is_some_and(|r| r.connection == hub_device::Connection::Receiver24G)
}

/// How fast the moving rhythms turn, in hue degrees per second: a full
/// turn takes about 6 s on the keyboard (webcam, 2026-12-18).
const MUSIC_TURN_PER_S: f64 = 60.0;

/// What the keyboard shows for a music frame, for the photo. The firmware
/// draws it; this follows webcam photos of the keyboard (2026-12-18):
/// - green-yellow-red: red at the bottom, yellow in the middle, green on top;
/// - rainbow: one hue per row, red at the bottom to magenta on top;
///   reverse rainbow the other way round;
/// - gradient: a colour wheel centred on the keys that turns, red on the
///   right, green on top, blue on the left, magenta at the bottom;
/// - spectrum cycle: every key the same hue, going red, magenta, blue,
///   cyan, green, yellow;
/// - the solid colours and the background as they are.
pub fn dongle_preview(m: &MusicStyle, levels: &[u8; MUSIC_BANDS], t: f64) -> PerKeyColors {
    let bars: [f32; BANDS] =
        std::array::from_fn(|b| f32::from(levels[b]) / f32::from(music::MUSIC_LEVEL_MAX));
    let unlit = m.background.and_then(MusicColour::rgb).map_or([0; 3], |c| {
        c.map(|v| (u32::from(v) * u32::from(m.background_brightness.min(100)) / 100) as u8)
    });
    let rows = SPECTRUM_ROWS as f32;
    // The hue at a key goes down as time goes on.
    let turn = (-(t * MUSIC_TURN_PER_S) % 360.0) as f32;
    spectrum(
        &bars,
        |row, col| {
            let up = (SPECTRUM_ROWS - 1 - row) as f32 / (rows - 1.0);
            match m.rhythm {
                MusicColour::GreenYellowRed => hue_rgb(120.0 * up),
                MusicColour::Rainbow => hue_rgb(300.0 * up),
                MusicColour::ReverseRainbow => hue_rgb(300.0 * (1.0 - up)),
                MusicColour::Gradient => {
                    // In key widths: the 18 bars span about 16 keys.
                    let x = (col as f32 - (BANDS - 1) as f32 / 2.0) * 0.9;
                    let y = (up - 0.5) * (rows - 1.0);
                    hue_rgb(y.atan2(x).to_degrees() + turn)
                }
                MusicColour::SpectrumCycle => hue_rgb(turn),
                solid => solid.rgb().unwrap_or([255; 3]),
            }
        },
        unlit,
    )
}

pub struct LiveRun {
    stop: Arc<AtomicBool>,
    /// Whether it goes through the 2.4 GHz receiver.
    receiver: bool,
    settings: Arc<Mutex<Settings>>,
    frame: Arc<Mutex<Option<PerKeyColors>>>,
    warning: Arc<Mutex<Option<String>>>,
    /// Sent after the stream ends; cleared when other lighting replaces it.
    restore: Arc<Mutex<Option<Operation>>>,
    done: Receiver<Result<String, String>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LiveRun {
    /// Starts streaming to `device`. `restore` is sent after the stream ends.
    pub fn start(
        device: DetectedDevice,
        settings: Settings,
        restore: Option<Operation>,
        ctx: eframe::egui::Context,
    ) -> Self {
        let receiver = through_receiver(&device);
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(settings));
        let frame = Arc::new(Mutex::new(None));
        let warning = Arc::new(Mutex::new(None));
        let restore = Arc::new(Mutex::new(restore));
        let (tx, done) = channel();
        let thread = {
            let (stop, shared, frame, warning, restore) = (
                stop.clone(),
                shared.clone(),
                frame.clone(),
                warning.clone(),
                restore.clone(),
            );
            std::thread::Builder::new()
                .name("live-lighting".into())
                .spawn(move || {
                    let r = run(&device, &stop, &shared, &frame, &warning, &restore);
                    let _ = tx.send(r);
                    ctx.request_repaint();
                })
                .ok()
        };
        Self {
            stop,
            receiver,
            settings: shared,
            frame,
            warning,
            restore,
            done,
            thread,
        }
    }

    pub fn set(&self, s: Settings) {
        if let Ok(mut cur) = self.settings.lock() {
            *cur = s;
        }
    }

    /// What the stream is showing now.
    pub fn settings(&self) -> Option<Settings> {
        self.settings.lock().ok().map(|s| *s)
    }

    /// Ends the stream for other lighting about to be applied: nothing is
    /// restored, and it returns once the device is free.
    pub fn replace(self) {
        if let Ok(mut r) = self.restore.lock() {
            *r = None;
        }
        // Dropping stops the stream and waits for its thread.
    }

    /// Whether it goes through the 2.4 GHz receiver.
    pub fn through_receiver(&self) -> bool {
        self.receiver
    }

    /// Asks the stream to end after the current frame.
    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// The last frame sent to the keyboard.
    pub fn frame(&self) -> Option<PerKeyColors> {
        self.frame.lock().ok().and_then(|f| f.clone())
    }

    /// A problem that does not stop the stream (no audio, say).
    pub fn warning(&self) -> Option<String> {
        self.warning.lock().ok().and_then(|w| w.clone())
    }

    /// The outcome, once the session has ended.
    pub fn finished(&self) -> Option<Result<String, String>> {
        self.done.try_recv().ok()
    }
}

impl Drop for LiveRun {
    /// Closing the window ends the stream properly (lights off, restore):
    /// left running, the keyboard would keep the last frame.
    fn drop(&mut self) {
        self.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn seed() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.subsec_nanos() ^ d.as_secs() as u32)
}

fn run(
    device: &DetectedDevice,
    stop: &AtomicBool,
    settings: &Mutex<Settings>,
    frame_out: &Mutex<Option<PerKeyColors>>,
    warning: &Mutex<Option<String>>,
    restore: &Mutex<Option<Operation>>,
) -> Result<String, String> {
    if through_receiver(device) {
        return run_dongle(device, stop, settings, frame_out, warning, restore);
    }
    let mut current = settings.lock().map(|s| *s).map_err(|e| e.to_string())?;
    let mut engine = Engine::new(current.effect, seed());
    let mut origin = Duration::ZERO;
    let mut audio: Option<Loopback> = None;
    let mut audio_failed = false;

    let report = write::stream(device, &Timing::default(), stop, |t| {
        let s = settings.lock().map(|s| *s).unwrap_or(current);
        if s.effect != current.effect {
            engine = Engine::new(s.effect, seed());
            origin = t;
        }
        current = s;
        engine.set_colour(s.colour);
        engine.set_colourful(s.colourful);
        engine.set_speed(s.speed);
        engine.set_music(s.music);
        if s.effect.needs_screen()
            && let Some(cells) = crate::screen::grid()
        {
            engine.set_screen(cells);
        }
        let levels = if s.effect.needs_audio() {
            if audio.is_none() && !audio_failed {
                match Loopback::start() {
                    Ok(a) => audio = Some(a),
                    Err(e) => {
                        audio_failed = true;
                        if let Ok(mut w) = warning.lock() {
                            *w = Some(tr!(
                                "Audio non disponibile: {e}",
                                "Audio not available: {e}"
                            ));
                        }
                    }
                }
            }
            audio.as_mut().map_or([0.0; BANDS], Loopback::levels)
        } else {
            [0.0; BANDS]
        };
        let mut f = engine.frame((t - origin).as_secs_f64(), &levels);
        if !s.effect.on_music_page() {
            s.keys.apply(&mut f);
        }
        if let Ok(mut out) = frame_out.lock() {
            *out = Some(f.clone());
        }
        Some(f)
    })
    .map_err(|r| r.to_string())?;
    drop(audio);
    finish(
        device,
        &report,
        (
            tr("Luci in tempo reale fermate", "Real-time lighting stopped"),
            tr(
                "Luci in tempo reale interrotte",
                "Real-time lighting interrupted",
            ),
        ),
        restore,
        tr("la periferica resta spenta", "the device stays off"),
    )
}

/// Music through the 2.4 GHz receiver: the levels of the sound and the
/// page's settings, one frame per beat while the PC plays sound.
fn run_dongle(
    device: &DetectedDevice,
    stop: &AtomicBool,
    settings: &Mutex<Settings>,
    frame_out: &Mutex<Option<PerKeyColors>>,
    warning: &Mutex<Option<String>>,
    restore: &Mutex<Option<Operation>>,
) -> Result<String, String> {
    let mut audio = match Loopback::start() {
        Ok(a) => Some(a),
        Err(e) => {
            if let Ok(mut w) = warning.lock() {
                *w = Some(tr!(
                    "Audio non disponibile: {e}",
                    "Audio not available: {e}"
                ));
            }
            None
        }
    };
    let started = std::time::Instant::now();
    let report = write::stream_music(device, stop, || {
        let mut m = settings.lock().map(|s| s.music).unwrap_or_default();
        // The receiver takes only solid backgrounds; the others are cable only.
        m.background = m.background.filter(|c| c.rgb().is_some());
        // Nothing playing, nothing sent, as in the original app.
        let playing = audio.as_mut().and_then(|a| a.playing().then_some(a));
        let silent = playing.is_none();
        let levels = playing.map_or([0; MUSIC_BANDS], |a| {
            a.levels().map(|l| music::music_level(l, m.amplitude))
        });
        if let Ok(mut out) = frame_out.lock() {
            *out = Some(dongle_preview(&m, &levels, started.elapsed().as_secs_f64()));
        }
        if silent {
            return Some(None);
        }
        let frame = dongle::music(m.rhythm, m.background, m.background_brightness, &levels).ok()?;
        Some(Some(frame))
    })
    .map_err(|r| r.to_string())?;
    drop(audio);
    finish(
        device,
        &report,
        (
            tr("Ritmo musicale fermato", "Music rhythm stopped"),
            tr("Ritmo musicale interrotto", "Music rhythm interrupted"),
        ),
        restore,
        tr(
            "la periferica resta sull'ultimo ritmo",
            "the device keeps the last rhythm",
        ),
    )
}

/// The outcome of a stream, then the lighting AJAZZ HUB last applied sent
/// again, if any.
fn finish(
    device: &DetectedDevice,
    report: &write::StreamReport,
    (stopped, broken): (&str, &str),
    restore: &Mutex<Option<Operation>>,
    left_as: &str,
) -> Result<String, String> {
    let n = report.frames_sent;
    let streamed = match &report.result {
        Ok(()) => Ok(tr!(
            "{stopped} dopo {n} fotogrammi",
            "{stopped} after {n} frames"
        )),
        Err(e) => Err(tr!(
            "{broken} dopo {n} fotogrammi: {e}",
            "{broken} after {n} frames: {e}"
        )),
    };
    let Some(op) = restore.lock().ok().and_then(|mut r| r.take()) else {
        return streamed.map(|m| format!("{m}; {left_as}."));
    };
    let restored = match write::send(device, &op, &[], &Timing::default()) {
        Ok(r) => r.result.map_err(|e| e.to_string()),
        Err(refusal) => Err(refusal.to_string()),
    };
    match (streamed, restored) {
        (Ok(m), Ok(())) => Ok(tr!(
            "{m}; luci precedenti ripristinate.",
            "{m}; previous lighting restored."
        )),
        (Ok(m), Err(e)) => Err(tr!(
            "{m}, ma il ripristino delle luci non è riuscito: {e}",
            "{m}, but restoring the lighting failed: {e}"
        )),
        (Err(m), _) => Err(m),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_protocol::ops::Rgb;

    #[test]
    fn key_groups_light_only_their_keys() {
        assert!(ANSI.iter().all(|k| KeySet::ALL.contains(k.id)));
        let numbers = ANSI.iter().filter(|k| KeySet::numeric().contains(k.id));
        assert_eq!(numbers.count(), 10);
        let mut frame = PerKeyColors::filled(Rgb(255, 0, 0));
        KeySet::wasd().apply(&mut frame);
        let lit: Vec<&str> = frame.keys.keys().map(String::as_str).collect();
        assert_eq!(lit, ["A", "D", "S", "W"]);
        let mut keys = KeySet::wasd();
        keys.toggle("W");
        keys.toggle("Q");
        assert!(!keys.contains("W") && keys.contains("Q") && keys.contains("A"));
    }
}
