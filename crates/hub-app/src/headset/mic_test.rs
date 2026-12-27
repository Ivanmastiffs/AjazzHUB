//! The microphone test: a few seconds are recorded, with their level on
//! screen, and played back into the headset. They stay in memory only.

use super::Side;
use super::sound::{RATE, Sound};
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SPEAK: Duration = Duration::from_secs(5);
/// How long it stays on screen that nothing was heard.
const TELL: Duration = Duration::from_secs(3);
/// A recording that never gets louder than this has no voice in it.
const VOICE: f32 = 0.004;

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Idle,
    /// Recording: how loud it is (0..1) and the seconds left.
    Speak(f32, u64),
    /// Playing back: how much of it is done (0..1).
    Listen(f32),
    /// No voice in the recording.
    Nothing,
    Failed(String),
}

pub struct MicTest {
    phase: Arc<Mutex<Phase>>,
    stop: Arc<AtomicBool>,
    /// While it goes on nothing else may stop the sound.
    busy: Arc<AtomicBool>,
    /// `None` in tests, where nothing is recorded.
    ctx: Option<egui::Context>,
}

/// How loud a peak looks: 50 dB from end to end.
fn loudness(peak: f32) -> f32 {
    (1.0 + 20.0 * peak.max(1e-6).log10() / 50.0).clamp(0.0, 1.0)
}

impl MicTest {
    pub fn new(ctx: Option<egui::Context>, busy: Arc<AtomicBool>) -> Self {
        Self {
            phase: Arc::new(Mutex::new(Phase::Idle)),
            stop: Arc::default(),
            busy,
            ctx,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase.lock().map_or(Phase::Idle, |p| p.clone())
    }

    /// Something went wrong, in words: told once.
    pub fn failure(&self) -> Option<String> {
        let mut phase = self.phase.lock().ok()?;
        let Phase::Failed(e) = &*phase else {
            return None;
        };
        let e = e.clone();
        *phase = Phase::Idle;
        Some(e)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Starts it, or stops the one that goes on.
    pub fn press(&self) {
        // Until its thread is over.
        if self.busy.swap(true, Ordering::Relaxed) {
            self.stop();
            return;
        }
        self.stop.store(false, Ordering::Relaxed);
        let phase = self.phase.clone();
        let show = move |now: Phase| {
            if let Ok(mut phase) = phase.lock() {
                *phase = now;
            }
        };
        show(Phase::Speak(0.0, SPEAK.as_secs()));
        let Some(ctx) = self.ctx.clone() else {
            return;
        };
        let (stop, busy) = (self.stop.clone(), self.busy.clone());
        std::thread::spawn(move || {
            let show = |now| {
                show(now);
                ctx.request_repaint();
            };
            let end = match run(&stop, &show) {
                Ok(()) => Phase::Idle,
                Err(e) => {
                    tracing::warn!(error = %e, "headset: microphone test");
                    Phase::Failed(e.message())
                }
            };
            busy.store(false, Ordering::Relaxed);
            show(end);
        });
    }
}

fn run(stop: &AtomicBool, show: &dyn Fn(Phase)) -> windows::core::Result<()> {
    let going = || !stop.load(Ordering::Relaxed);
    let sound = Sound::new()?;
    let Some(found) = sound.find()? else {
        return Ok(());
    };
    let (Some(microphone), Some(speakers)) =
        (found.device(Side::Microphone), found.device(Side::Speakers))
    else {
        return Ok(());
    };
    let start = Instant::now();
    let mut loudest = 0.0_f32;
    let voice = super::sound::record(microphone, |peak| {
        loudest = loudest.max(peak);
        let left = SPEAK.saturating_sub(start.elapsed());
        show(Phase::Speak(
            loudness(peak),
            left.as_millis().div_ceil(1000) as u64,
        ));
        going() && !left.is_zero()
    })?;
    if !going() {
        return Ok(());
    }
    tracing::info!(samples = voice.len(), loudest, "headset: microphone test");
    if loudest < VOICE {
        show(Phase::Nothing);
        let since = Instant::now();
        while going() && since.elapsed() < TELL {
            std::thread::sleep(Duration::from_millis(50));
        }
        return Ok(());
    }
    // What the microphone gives at once is a click, not voice.
    let voice = voice.get(RATE as usize / 10..).unwrap_or_default();
    super::sound::play(speakers, voice, |done| {
        show(Phase::Listen(done));
        going()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_louder_voice_fills_more() {
        assert_eq!(loudness(0.0), 0.0);
        assert_eq!(loudness(1.0), 1.0);
        assert!(loudness(0.05) > 0.3 && loudness(0.05) < loudness(0.3));
    }

    #[test]
    fn a_second_press_stops_it() {
        let test = MicTest::new(None, Arc::default());
        assert_eq!(test.phase(), Phase::Idle);
        test.press();
        assert!(matches!(test.phase(), Phase::Speak(..)));
        assert!(!test.stop.load(Ordering::Relaxed));
        test.press();
        assert!(test.stop.load(Ordering::Relaxed));
    }
}
