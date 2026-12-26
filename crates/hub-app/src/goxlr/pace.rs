//! The time of the board's lights. The processor that moves them also works
//! on the sound, and the more it has to do the slower they go: a clock of
//! the PC would be a second off after a minute of noise near the microphone.

use std::sync::{Arc, Mutex};
use std::time::Instant;

/// What the microphone takes away at most, and between which decibels it
/// comes to that. Measured on films, and only roughly so: the board also
/// stops its lights for a moment now and then, without a reason we can see.
const MICROPHONE: f64 = 0.043;
const HEARD: [f32; 2] = [-46.0, -26.0];
/// What each output of the PC being played takes away.
const OUTPUT: f64 = 0.005;

pub fn speed(microphone: f32, playing: usize) -> f64 {
    let [from, to] = HEARD;
    let heard = ((microphone - from) / (to - from)).clamp(0.0, 1.0);
    1.0 - MICROPHONE * f64::from(heard) - OUTPUT * playing as f64
}

struct Now {
    at: Instant,
    board: f64,
    speed: f64,
}

/// Seconds of the board, shared between threads: they never go back.
#[derive(Clone)]
pub struct Pace(Arc<Mutex<Now>>);

impl Default for Pace {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Now {
            at: Instant::now(),
            board: 0.0,
            speed: 1.0,
        })))
    }
}

impl Pace {
    pub fn time(&self) -> f64 {
        self.at(Instant::now(), None)
    }

    /// How quick the lights are from now on.
    pub fn set(&self, speed: f64) {
        self.at(Instant::now(), Some(speed));
    }

    fn at(&self, at: Instant, speed: Option<f64>) -> f64 {
        let mut now = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let gone = at.saturating_duration_since(now.at).as_secs_f64();
        let board = now.board + gone * now.speed;
        if let Some(speed) = speed {
            *now = Now {
                at: at.max(now.at),
                board,
                speed,
            };
        }
        board
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_board_is_slower_with_more_to_do() {
        assert_eq!(speed(-60.0, 0), 1.0);
        assert!((speed(-36.0, 0) - 0.9785).abs() < 1e-9);
        assert_eq!(speed(-10.0, 0), 0.957);
        assert!(speed(-60.0, 2) < speed(-60.0, 1));
        assert!(speed(-30.0, 8) > 0.5);
    }

    #[test]
    fn only_the_time_to_come_changes() {
        let pace = Pace::default();
        let start = pace.0.lock().unwrap().at;
        let after = |seconds| start + Duration::from_secs(seconds);
        assert_eq!(pace.at(after(10), Some(0.5)), 10.0);
        assert_eq!(pace.at(after(10), None), 10.0);
        assert_eq!(pace.at(after(20), Some(1.0)), 15.0);
        assert_eq!(pace.at(after(30), None), 25.0);
        assert_eq!(pace.at(after(12), None), 15.0, "never back");
    }
}
