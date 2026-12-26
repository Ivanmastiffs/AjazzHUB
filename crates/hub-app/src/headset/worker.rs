//! The thread that watches the headset and changes it.

use super::sound::{Before, Found, NAME, Sound};
use super::{Level, Link, Side, State};
use crate::battery::{self, Alerts};
use crate::devices::Notices;
use eframe::egui;
use hub_device::Model;
use hub_device::g435::{self, Charge, Gauge};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// How often it is looked at: with its page open, and otherwise.
const LOOK_OPEN: Duration = Duration::from_millis(200);
const LOOK: Duration = Duration::from_secs(2);
/// How often the battery is read again over Bluetooth, from Windows.
const BATTERY: Duration = Duration::from_secs(20);
/// How often it is asked through the receiver, on its page and otherwise,
/// and how long the headset must have been silent: asking stops the sound
/// for a moment.
const ASK_OPEN: Duration = Duration::from_secs(5);
const ASK: Duration = Duration::from_secs(30);
const SILENCE: Duration = Duration::from_secs(3);
/// With a sound that never ends (the mixer passed on to the headset) it is
/// asked all the same, more rarely.
const ANYWAY_OPEN: Duration = Duration::from_secs(60);
const ANYWAY: Duration = Duration::from_secs(5 * 60);
/// After so many questions without an answer it is asked only this often,
/// until it answers or the receiver is plugged in again.
const GIVE_UP: u8 = 3;
const RETRY: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Request {
    /// A volume to change.
    Set { seq: u64, side: Side, level: Level },
    /// The headset becomes the default device of Windows.
    Use,
    /// The default devices of before.
    GoBack,
}

pub enum Reply {
    /// After every change up to the number; `None`: no headset.
    State(u64, Option<State>),
    Battery(Result<Charge, g435::Error>),
    Failed(String),
    /// The default device was not changed.
    NotUsed(String),
}

/// When the battery is asked through the receiver.
#[derive(Default)]
struct Turn {
    last: Option<Instant>,
    silent: Option<Instant>,
    unanswered: u8,
    /// The headset was off: there is no sound to stop.
    off: bool,
}

impl Turn {
    /// Time to ask again, if the headset is silent.
    fn due(&self, now: Instant, open: bool) -> bool {
        let every = match open {
            _ if self.unanswered >= GIVE_UP => RETRY,
            true => ASK_OPEN,
            false => ASK,
        };
        self.last.is_none_or(|at| now.duration_since(at) >= every)
    }

    /// Too long ago to wait for silence any more, or never.
    fn overdue(&self, now: Instant, open: bool) -> bool {
        let wait = if open { ANYWAY_OPEN } else { ANYWAY };
        self.off || self.last.is_none_or(|at| now.duration_since(at) >= wait)
    }

    /// Whether it has been silent for long enough.
    fn listen(&mut self, now: Instant, quiet: bool) -> bool {
        if !quiet {
            self.silent = None;
            return false;
        }
        now.duration_since(*self.silent.get_or_insert(now)) >= SILENCE
    }

    fn asked(&mut self, now: Instant, read: &Result<u16, g435::Error>) {
        self.last = Some(now);
        self.silent = None;
        self.off = matches!(read, Err(g435::Error::Off));
        self.unanswered = match read {
            Ok(_) | Err(g435::Error::Off) => 0,
            Err(_) => self.unanswered.saturating_add(1),
        };
    }
}

pub struct Worker {
    tx: Option<Sender<Request>>,
    pub rx: Receiver<Reply>,
    open: Arc<AtomicBool>,
    /// The microphone test goes on: the battery is not asked, which would
    /// stop the sound.
    pub busy: Arc<AtomicBool>,
    #[cfg(test)]
    pub sent: Option<Receiver<Request>>,
}

impl Worker {
    pub fn start(ctx: egui::Context, notices: Notices) -> Self {
        let (tx, requests) = channel();
        let (replies, rx) = channel();
        let open = Arc::new(AtomicBool::new(false));
        let busy = Arc::<AtomicBool>::default();
        let watcher = Watcher {
            requests,
            replies,
            open: open.clone(),
            busy: busy.clone(),
            notices,
            alerts: Alerts::default(),
            before: Vec::new(),
            ctx,
            seq: 0,
            told: (0, None),
            battery: None,
            turn: Turn::default(),
            gauge: Gauge::default(),
            read: None,
            failure: None,
        };
        std::thread::spawn(move || watcher.run());
        Self {
            tx: Some(tx),
            rx,
            open,
            busy,
            #[cfg(test)]
            sent: None,
        }
    }

    /// One that touches nothing.
    #[cfg(test)]
    pub fn idle() -> Self {
        let (tx, sent) = channel();
        Self {
            tx: Some(tx),
            rx: channel().1,
            open: Arc::default(),
            busy: Arc::default(),
            sent: Some(sent),
        }
    }

    pub fn send(&self, request: Request) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(request);
        }
    }

    pub fn set_open(&self, open: bool) {
        self.open.store(open, Ordering::Relaxed);
    }
}

struct Watcher {
    requests: Receiver<Request>,
    replies: Sender<Reply>,
    open: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    notices: Notices,
    alerts: Alerts,
    /// The default devices the headset took the place of.
    before: Vec<Before>,
    ctx: egui::Context,
    seq: u64,
    told: (u64, Option<State>),
    /// Over Bluetooth: when it was read, and what.
    battery: Option<(Instant, Option<u8>)>,
    turn: Turn,
    gauge: Gauge,
    /// What the last question gave.
    read: Option<Result<Charge, g435::Error>>,
    /// The last failure told: one that goes on is told once.
    failure: Option<String>,
}

/// Of many steps of one slider only the last counts.
fn last_of_each(requests: Vec<Request>) -> (u64, Vec<(Side, Level)>) {
    let (mut last, mut changes) = (0, Vec::new());
    for request in requests {
        if let Request::Set { seq, side, level } = request {
            last = seq;
            changes.retain(|(s, _)| *s != side);
            changes.push((side, level));
        }
    }
    (last, changes)
}

impl Watcher {
    fn run(mut self) {
        let sound = match Sound::new() {
            Ok(sound) => sound,
            Err(e) => {
                tracing::warn!(error = %e, "headset: no audio");
                return;
            }
        };
        let mut requests = Vec::new();
        loop {
            self.defaults(&sound, &requests);
            let (seq, changes) = last_of_each(std::mem::take(&mut requests));
            self.seq = self.seq.max(seq);
            match self.look(&sound, &changes) {
                Ok(()) => self.failure = None,
                Err(e) => self.failed(e.to_string(), !changes.is_empty()),
            }
            let open = self.open.load(Ordering::Relaxed);
            if !self.busy.load(Ordering::Relaxed) && self.may_ask(&sound, open) {
                self.ask();
            }
            let wait = if open { LOOK_OPEN } else { LOOK };
            match self.requests.recv_timeout(wait) {
                Ok(first) => {
                    requests.push(first);
                    requests.extend(self.requests.try_iter());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Takes the place of the default devices, or gives it back.
    fn defaults(&mut self, sound: &Sound, requests: &[Request]) {
        let asked = |r: &&Request| matches!(r, Request::Use | Request::GoBack);
        let Some(request) = requests.iter().rev().find(asked) else {
            return;
        };
        let done = sound.find().and_then(|found| {
            let Some(found) = found else {
                return Ok(());
            };
            if *request == Request::Use {
                let before = sound.use_headset(&found)?;
                tracing::info!(changed = before.len(), "headset: default device");
                if !before.is_empty() {
                    self.before = before;
                }
                Ok(())
            } else {
                tracing::info!("headset: default devices of before");
                sound.go_back(&found, &std::mem::take(&mut self.before))
            }
        });
        if let Err(e) = done {
            tracing::warn!(error = %e, "headset: default device");
            self.tell(Reply::NotUsed(e.message()));
        }
    }

    /// Tells Windows' notifications how the battery is.
    fn warn(&mut self, charging: bool, percent: Option<u8>) {
        if self.notices.on.load(Ordering::Relaxed)
            && let Some(state) = battery::State::new(charging, percent)
        {
            let name = Model::G435.name().to_owned();
            self.alerts.show(&[(name, state)], &self.notices.icon);
        }
    }

    /// Whether to ask the battery now.
    fn may_ask(&mut self, sound: &Sound, open: bool) -> bool {
        if self.told.1.is_none_or(|s| s.link != Link::Receiver) {
            self.turn = Turn::default();
            self.gauge.forget();
            return false;
        }
        let now = Instant::now();
        self.turn.due(now, open)
            && (self.turn.overdue(now, open) || {
                let quiet = sound.quiet().unwrap_or(false);
                self.turn.listen(now, quiet)
            })
    }

    fn ask(&mut self) {
        let read = g435::read_battery();
        let now = Instant::now();
        self.turn.asked(now, &read);
        if read == Err(g435::Error::Off) {
            self.gauge.forget();
        }
        let millivolts = read.as_ref().ok().copied();
        let read = read.map(|millivolts| self.gauge.add(millivolts, now));
        if self.read.as_ref() != Some(&read) {
            tracing::info!(?millivolts, ?read, "g435 battery");
            self.read = Some(read.clone());
        }
        if let Ok(charge) = &read {
            self.warn(charge.charging, Some(charge.percent));
        }
        self.tell(Reply::Battery(read));
    }

    /// `asked`: the user was changing something. Otherwise it is a headset
    /// that left while it was looked at, which is no news.
    fn failed(&mut self, e: String, asked: bool) {
        if self.failure.as_ref() == Some(&e) {
            return;
        }
        tracing::warn!(error = %e, "headset");
        if asked {
            self.tell(Reply::Failed(e.clone()));
        }
        self.failure = Some(e);
    }

    fn tell(&self, reply: Reply) {
        let _ = self.replies.send(reply);
        self.ctx.request_repaint();
    }

    fn look(&mut self, sound: &Sound, changes: &[(Side, Level)]) -> windows::core::Result<()> {
        let found = sound.find()?;
        let mut done = Ok(());
        if let Some(found) = &found {
            for (side, level) in changes {
                done = done.and(found.set(*side, *level));
            }
        }
        let state = found.map(|f| self.state(sound, &f));
        if self.told != (self.seq, state) {
            if let Some(percent) = state.and_then(|s| s.battery) {
                self.warn(false, Some(percent));
            }
            self.told = (self.seq, state);
            self.tell(Reply::State(self.seq, state));
        }
        done
    }

    fn state(&mut self, sound: &Sound, found: &Found) -> State {
        if found.link != Link::Bluetooth {
            self.battery = None;
        } else if self.battery.is_none_or(|(at, _)| at.elapsed() > BATTERY) {
            self.battery = Some((Instant::now(), hub_device::bluetooth_battery(NAME)));
        }
        State {
            link: found.link,
            speakers: found.level(Side::Speakers),
            microphone: found.level(Side::Microphone),
            battery: self.battery.and_then(|(_, percent)| percent),
            in_use: sound.in_use(found),
            can_go_back: !self.before.is_empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_battery_is_asked_in_silence_and_not_for_ever() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut turn = Turn::default();
        assert!(turn.due(start, false) && turn.overdue(start, false));
        assert!(!turn.listen(start, true));
        assert!(!turn.listen(at(2), false), "a sound");
        assert!(!turn.listen(at(4), true));
        assert!(turn.listen(at(8), true));
        turn.asked(at(8), &Ok(4100));
        assert!(!turn.due(at(12), true));
        assert!(turn.due(at(13), true) && !turn.due(at(13), false));
        assert!(turn.due(at(38), false) && !turn.overdue(at(38), false));
        assert!(turn.overdue(at(68), true) && !turn.overdue(at(68), false));
        assert!(turn.overdue(at(308), false));
        for _ in 0..GIVE_UP {
            turn.asked(at(400), &Err(g435::Error::NoAnswer));
        }
        assert!(!turn.due(at(999), true), "more rarely");
        assert!(turn.due(at(1000), false), "but never given up");
        turn.asked(at(1000), &Err(g435::Error::Off));
        assert!(turn.due(at(1030), false) && turn.overdue(at(1030), false));
        turn.asked(at(1030), &Ok(4100));
        assert!(!turn.overdue(at(1031), false));
    }

    #[test]
    fn only_the_last_step_of_a_slider_is_sent() {
        let level = |percent| Level {
            percent,
            muted: false,
        };
        let set = |seq, side, percent| Request::Set {
            seq,
            side,
            level: level(percent),
        };
        let (seq, changes) = last_of_each(vec![
            set(1, Side::Speakers, 10),
            set(2, Side::Microphone, 50),
            Request::Use,
            set(3, Side::Speakers, 12),
        ]);
        assert_eq!(seq, 3);
        let last = [(Side::Microphone, level(50)), (Side::Speakers, level(12))];
        assert_eq!(changes, last);
        assert_eq!(last_of_each(Vec::new()), (0, Vec::new()));
    }
}
