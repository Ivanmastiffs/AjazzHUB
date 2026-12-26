//! The worker thread that drives the board, the only code that touches it.
//!
//! The board is taken only after the user asked for it once (the settings
//! file exists from then on), and never while another program drives it:
//! when GoXLR Utility starts, the board is left to it at once.

use super::profiles::{Kind, Names, Profiles};
use super::sound::{self, Levels};
use super::{settings, utility};
use crate::share;
use crate::updates::Driver;
use eframe::egui;
use hub_goxlr::lights::AnimationMode;
use hub_goxlr::mixer::Mixer;
use hub_goxlr::protocol::Channel;
use hub_goxlr::protocol::{PRODUCT_MINI, VENDOR};
use hub_goxlr::show::Clock;
use hub_goxlr::{Program, Session};
use hub_i18n::tr;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Longest wait for the user's hands, which is also how late a change made
/// on a page can be: with a page open, and otherwise.
const WAIT_OPEN: Duration = Duration::from_millis(30);
const WAIT_IDLE: Duration = Duration::from_millis(100);
/// From a moment of an effect to the next.
const FRAME: Duration = Duration::from_millis(50);
/// How often the microphone's level is asked, if it shows on the page.
const LISTEN: Duration = Duration::from_millis(50);
/// How often the other programs are looked for while the board is ours.
const GUARD: Duration = Duration::from_millis(500);
/// How often the board is looked for while it is not.
const LOOK: Duration = Duration::from_secs(3);
/// A fader being moved is saved once, when it stops.
const SAVE_AFTER: Duration = Duration::from_secs(1);
/// Time given to GoXLR Utility to close.
const CLOSING: Duration = Duration::from_secs(15);

pub enum Request {
    /// A new value for the setting `at`.
    Set { seq: u64, at: String, value: Value },
    Profile {
        seq: u64,
        kind: Kind,
        action: Action,
    },
    /// The user wants the board driven from here.
    TakeOver,
}

/// What is done with a profile.
pub enum Action {
    /// `phantom`: the user agreed to 48 V on the microphone input.
    Use {
        name: String,
        phantom: bool,
    },
    Create(String),
    Rename {
        old: String,
        new: String,
    },
    Delete(String),
    /// Back to what it says in the original app.
    Restore(String),
    /// Written to a file.
    Export {
        name: String,
        file: PathBuf,
    },
    /// A new one from a file, not used yet.
    Import(PathBuf),
}

/// Who has the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Board {
    Absent,
    /// Connected, but not ours. `saved`: it was used from here before.
    Free {
        other: Option<Program>,
        saved: bool,
    },
    /// `stream2`: the firmware has the second stream mix.
    Ours {
        stream2: bool,
    },
}

/// What is installed for the board, as far as it is known.
#[derive(Debug, Clone, Default)]
pub struct About {
    pub firmware: Option<[u32; 4]>,
    pub driver: Option<Driver>,
}

pub enum Reply {
    /// The settings after every change up to `seq`.
    State {
        seq: u64,
        board: Board,
        settings: Option<Value>,
        profiles: Names,
    },
    /// This microphone profile turns 48 V on: not used yet.
    AskPhantom(String),
    /// Changes taken by the board.
    Applied,
    /// Something else was done.
    Told(String),
    Failed(String),
}

pub struct Worker {
    tx: Option<Sender<Request>>,
    pub rx: Receiver<Reply>,
    pub levels: Levels,
    /// Where the effect of the lights is.
    pub clock: Arc<Mutex<Clock>>,
    pub about: Arc<Mutex<About>>,
    open: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(ctx: egui::Context, file: PathBuf, profiles_file: PathBuf) -> Self {
        let (tx, requests) = channel();
        let (replies, rx) = channel();
        let open = Arc::new(AtomicBool::new(false));
        let levels = Levels::default();
        let clock = Arc::<Mutex<Clock>>::default();
        let about = Arc::<Mutex<About>>::default();
        let listen = Arc::new(AtomicBool::new(false));
        let outputs = (levels.clone(), Arc::downgrade(&listen));
        std::thread::spawn(move || sound::follow(outputs.0, outputs.1));
        let keeper = Keeper {
            levels: levels.clone(),
            clock: clock.clone(),
            about: about.clone(),
            listen,
            requests,
            replies,
            open: open.clone(),
            ctx,
            settings: settings::load(&file),
            file,
            fresh: false,
            profiles: None,
            profiles_file,
            seq: 0,
            shown: Board::Absent,
            unsaved: None,
            failure: None,
        };
        let thread = std::thread::spawn(move || keeper.run());
        Self {
            tx: Some(tx),
            rx,
            levels,
            clock,
            about,
            open,
            thread: Some(thread),
        }
    }

    /// One that touches nothing.
    #[cfg(test)]
    pub fn idle() -> Self {
        Self {
            tx: None,
            rx: channel().1,
            levels: Levels::default(),
            clock: Arc::default(),
            about: Arc::default(),
            open: Arc::default(),
            thread: None,
        }
    }

    pub fn send(&self, request: Request) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(request);
        }
    }

    /// Whether a GoXLR page is on screen.
    pub fn set_open(&self, open: bool) {
        self.open.store(open, Ordering::Relaxed);
    }
}

impl Drop for Worker {
    /// Lets the last changes be saved, without holding the app back.
    fn drop(&mut self) {
        self.tx = None;
        let end = Instant::now() + Duration::from_secs(2);
        while let Some(thread) = &self.thread
            && !thread.is_finished()
            && Instant::now() < end
        {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The app is closing.
struct Closed;

struct Keeper {
    levels: Levels,
    clock: Arc<Mutex<Clock>>,
    about: Arc<Mutex<About>>,
    /// The sound is followed: a page shows it.
    listen: Arc<AtomicBool>,
    requests: Receiver<Request>,
    replies: Sender<Reply>,
    open: Arc<AtomicBool>,
    ctx: egui::Context,
    file: PathBuf,
    /// `None` until the user takes the board over.
    settings: Option<Value>,
    /// The settings are the defaults, not yet the user's.
    fresh: bool,
    /// Read when the board is ours for the first time.
    profiles: Option<Profiles>,
    profiles_file: PathBuf,
    seq: u64,
    shown: Board,
    unsaved: Option<Instant>,
    /// The last failure told: one that goes on is told once.
    failure: Option<String>,
}

impl Keeper {
    fn run(mut self) {
        while let Ok(session) = self.wait_board() {
            let done = self.drive(session);
            self.listen.store(false, Ordering::Relaxed);
            self.save();
            if done.is_err() {
                return;
            }
        }
    }

    /// Until the board is ours.
    fn wait_board(&mut self) -> Result<Session, Closed> {
        let mut next = Instant::now();
        loop {
            if Instant::now() >= next {
                if let Some(session) = self.look() {
                    return Ok(session);
                }
                next = Instant::now() + LOOK;
            }
            match self.requests.recv_timeout(Duration::from_millis(200)) {
                Ok(Request::TakeOver) => {
                    self.failure = None;
                    if let Err(e) = self.take_over() {
                        self.fail(e);
                    }
                    next = Instant::now();
                }
                // For a board that has just gone.
                Ok(Request::Set { seq, .. } | Request::Profile { seq, .. }) => self.seq = seq,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Closed),
            }
        }
    }

    fn look(&mut self) -> Option<Session> {
        let saved = self.settings.is_some();
        let other = match hub_goxlr::other_program() {
            Ok(other) => other,
            Err(e) => {
                self.fail(e.to_string());
                return None;
            }
        };
        // The board is asked nothing while GoXLR Utility has it.
        let present = match other {
            Some(Program::Utility) => match utility::settings() {
                Ok(settings) => settings.is_some(),
                // Still starting, or closing.
                Err(_) => self.shown != Board::Absent,
            },
            _ => self.find(),
        };
        if present && other.is_none() && saved {
            match Session::open() {
                Ok(session) => return Some(session),
                Err(e) => self.fail(e.to_string()),
            }
        }
        let board = if present {
            Board::Free { other, saved }
        } else {
            Board::Absent
        };
        if board != self.shown {
            let _ = self.show(board);
        }
        None
    }

    /// Whether a board is connected, with what is known of its driver.
    fn find(&self) -> bool {
        let found = hub_goxlr::find();
        let driver = match &found {
            Ok(found) if found.minis > 0 => {
                found.driver.as_ref().map(|v| Driver::Version(v.0.clone()))
            }
            // Windows sees it even without TC-Helicon's driver.
            _ => hub_device::usb_driver(VENDOR as u16, PRODUCT_MINI as u16).and_then(|d| {
                match (&found, d.problem_code) {
                    (Err(hub_goxlr::Error::NoDriver), _) => Some(Driver::Missing),
                    (_, Some(code)) if code != 0 => Some(Driver::Problem(code)),
                    _ => None,
                }
            }),
        };
        let mut about = self.about.lock().unwrap_or_else(PoisonError::into_inner);
        if about.firmware.is_some() || about.driver != driver {
            self.ctx.request_repaint();
        }
        *about = About {
            firmware: None,
            driver,
        };
        found.is_ok_and(|found| found.minis > 0)
    }

    /// The first time the settings are GoXLR Utility's, if it is running.
    fn take_over(&mut self) -> Result<(), String> {
        let running = || hub_goxlr::other_program().map_err(|e| e.to_string());
        let mut new = self.settings.clone();
        match running()? {
            Some(Program::Official) => {
                return Err(tr("GoXLR App è aperta.", "GoXLR App is open.").into());
            }
            Some(Program::Utility) => {
                if new.is_none() {
                    let theirs = utility::settings()?.ok_or(tr(
                        "GoXLR Utility non vede la scheda.",
                        "GoXLR Utility does not see the device.",
                    ))?;
                    new = Some(settings::adopt(&theirs));
                }
                utility::close()?;
                let end = Instant::now() + CLOSING;
                while running()?.is_some() {
                    if Instant::now() > end {
                        return Err(tr(
                            "GoXLR Utility non si è chiuso.",
                            "GoXLR Utility did not close.",
                        )
                        .into());
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                // Or it would take the board back at the next start.
                if let Some(folder) = self.file.parent()
                    && let Err(e) = std::fs::create_dir_all(folder)
                        .and_then(|()| utility::no_longer_start(folder))
                {
                    tracing::warn!(error = %e, "GoXLR Utility still starts with Windows");
                }
                // The driver has to notice that it has gone.
                std::thread::sleep(Duration::from_secs(1));
            }
            None => {}
        }
        self.fresh = new.is_none();
        self.settings = Some(new.unwrap_or_else(settings::default));
        self.unsaved = Some(Instant::now());
        self.save();
        Ok(())
    }

    /// Until the board is lost, or left to another program.
    fn drive(&mut self, mut session: Session) -> Result<(), Closed> {
        self.open_profiles();
        let Some(current) = &self.settings else {
            return Ok(());
        };
        let mut mixer = settings::mixer(current);
        // From the beginning, whatever it was doing.
        *self.clock.lock().unwrap_or_else(PoisonError::into_inner) = Clock::default();
        self.play(&mut mixer, Instant::now());
        if let Err(e) = session.apply(&mut mixer) {
            self.fail(e.to_string());
            return Ok(());
        }
        tracing::info!(firmware = %session.firmware(), "driving the GoXLR Mini");
        self.about
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .firmware = Some(session.firmware().0);
        self.failure = None;
        let ours = Board::Ours {
            stream2: session.firmware().has_stream2(),
        };
        self.show(ours)?;
        let mut guard = Instant::now();
        let mut listened = Instant::now();
        let mut played = Instant::now();
        loop {
            let changed = self.take_changes(&mut mixer);
            if changed.is_err() && mixer.lights.animation.mode != AnimationMode::None {
                // With the app closed the board goes on by itself.
                mixer.playing = None;
                let _ = session.apply(&mut mixer);
            }
            let changed = changed?;
            let open = self.open.load(Ordering::Relaxed);
            self.listen.store(open, Ordering::Relaxed);
            let wait = if changed {
                Duration::ZERO
            } else if open {
                WAIT_OPEN
            } else {
                WAIT_IDLE
            };
            let animated = mixer.lights.animation.mode != AnimationMode::None;
            let wait = if animated {
                wait.min(FRAME.saturating_sub(played.elapsed()))
            } else {
                wait
            };
            // The hands on the faders wake this up more often than needed.
            if changed || played.elapsed() + wait >= FRAME {
                played = Instant::now() + wait;
                self.play(&mut mixer, played);
            }
            if let Err(e) = session.follow(&mut mixer, wait) {
                self.fail(e.to_string());
                return Ok(());
            }
            if open && listened.elapsed() > LISTEN {
                listened = Instant::now();
                match session.mic_level() {
                    Ok(level) => self.levels.set(Channel::Mic, 10f32.powf(level / 20.0)),
                    Err(e) => {
                        self.fail(e.to_string());
                        return Ok(());
                    }
                }
            }
            let moved = self
                .settings
                .as_mut()
                .is_some_and(|s| settings::read_back(&mixer, s));
            if changed {
                self.replies.send(Reply::Applied).map_err(|_| Closed)?;
            }
            if changed || moved {
                self.unsaved = Some(Instant::now());
                self.show(ours)?;
            }
            if self.unsaved.is_some_and(|t| t.elapsed() > SAVE_AFTER) {
                self.save();
            }
            if guard.elapsed() > GUARD {
                guard = Instant::now();
                match hub_goxlr::other_program() {
                    Ok(None) => {}
                    other => {
                        tracing::info!(?other, "GoXLR Mini left to another program");
                        return Ok(());
                    }
                }
            }
        }
    }

    /// The lights as their effect has them at that moment.
    fn play(&self, mixer: &mut Mixer, at: Instant) {
        let mut clock = self.clock.lock().unwrap_or_else(PoisonError::into_inner);
        clock.follow(mixer.lights.animation, at);
        mixer.playing = Some(clock.at(at));
    }

    /// The first time, those of GoXLR Utility are copied; the settings in
    /// use always have a profile to be kept in.
    fn open_profiles(&mut self) {
        let (None, Some(settings)) = (&self.profiles, &mut self.settings) else {
            return;
        };
        let mut profiles = Profiles::load(self.profiles_file.clone());
        let settled = profiles.settle(settings, std::mem::take(&mut self.fresh));
        let result = settled.and_then(|()| profiles.save().map_err(|e| e.to_string()));
        self.profiles = Some(profiles);
        self.unsaved = Some(Instant::now());
        self.save();
        if let Err(e) = result {
            self.fail(tr!("profili: {e}", "profiles: {e}"));
        }
    }

    /// `true` if it was done.
    fn profile(&mut self, mixer: &mut Mixer, kind: Kind, action: Action) -> bool {
        let (Some(profiles), Some(settings)) = (&mut self.profiles, &mut self.settings) else {
            return false;
        };
        // These do not touch the board.
        let told = match &action {
            Action::Export { name, file } => Some(
                profiles
                    .export(kind, name, settings, file)
                    .map(|()| share::exported(name, file))
                    .map_err(share::export_failed),
            ),
            Action::Import(file) => Some(
                profiles
                    .import(kind, file)
                    .and_then(|name| profiles.save().map(|()| name).map_err(|e| e.to_string()))
                    .map(|name| {
                        tr!(
                            "Profilo importato come «{name}»",
                            "Profile imported as “{name}”"
                        )
                    })
                    .map_err(share::import_failed),
            ),
            _ => None,
        };
        if let Some(told) = told {
            self.failure = None;
            match told {
                Ok(text) => {
                    let _ = self.replies.send(Reply::Told(text));
                }
                Err(e) => self.fail(e),
            }
            let _ = self.show(self.shown);
            return false;
        }
        let result = match action {
            Action::Export { .. } | Action::Import(_) => Ok(()),
            Action::Use { name, phantom } => {
                let now = settings.pointer("/mic_status/mic_type");
                let powered = now.and_then(Value::as_str) == Some("Condenser");
                if kind == Kind::Mic && !phantom && !powered && profiles.is_condenser(&name) {
                    let _ = self.replies.send(Reply::AskPhantom(name));
                    return false;
                }
                profiles
                    .use_one(kind, &name, settings)
                    .map(|()| mixer.become_like(settings::mixer(settings)))
            }
            Action::Create(name) => profiles.create(kind, &name, settings),
            Action::Rename { old, new } => profiles.rename(kind, &old, &new),
            Action::Delete(name) => profiles.delete(kind, &name),
            Action::Restore(name) => profiles
                .restore(kind, &name, settings)
                .map(|()| mixer.become_like(settings::mixer(settings))),
        };
        profiles.write_names(settings);
        let result = result.and_then(|()| profiles.save().map_err(|e| e.to_string()));
        self.failure = None;
        self.unsaved = Some(Instant::now());
        self.save();
        let done = result.is_ok();
        if let Err(e) = result {
            self.fail(tr!("profili: {e}", "profiles: {e}"));
            // Part of it may have been done.
            let _ = self.show(self.shown);
        }
        done
    }

    /// The changes waiting; `true` if there were any.
    fn take_changes(&mut self, mixer: &mut Mixer) -> Result<bool, Closed> {
        let mut changed = false;
        loop {
            match self.requests.try_recv() {
                Ok(Request::Set { seq, at, value }) => {
                    self.seq = seq;
                    if let Some(s) = &mut self.settings {
                        settings::change(mixer, s, &at, value);
                    }
                    changed = true;
                }
                Ok(Request::Profile { seq, kind, action }) => {
                    self.seq = seq;
                    changed |= self.profile(mixer, kind, action);
                }
                Ok(Request::TakeOver) => {}
                Err(TryRecvError::Empty) => return Ok(changed),
                Err(TryRecvError::Disconnected) => {
                    // A last change made while closing.
                    if changed {
                        self.unsaved = Some(Instant::now());
                    }
                    return Err(Closed);
                }
            }
        }
    }

    fn show(&mut self, board: Board) -> Result<(), Closed> {
        self.shown = board;
        let settings = match board {
            Board::Ours { .. } => self.settings.clone(),
            _ => None,
        };
        let state = Reply::State {
            seq: self.seq,
            board,
            settings,
            profiles: self
                .profiles
                .as_ref()
                .map(Profiles::names)
                .unwrap_or_default(),
        };
        self.replies.send(state).map_err(|_| Closed)?;
        self.ctx.request_repaint();
        Ok(())
    }

    fn fail(&mut self, why: String) {
        if self.failure.as_ref() == Some(&why) {
            return;
        }
        tracing::warn!(error = %why, "GoXLR Mini");
        let _ = self.replies.send(Reply::Failed(why.clone()));
        self.failure = Some(why);
        self.ctx.request_repaint();
    }

    fn save(&mut self) {
        if self.unsaved.take().is_none() {
            return;
        }
        let saved = self
            .settings
            .as_ref()
            .map(|s| settings::save(&self.file, s));
        if let Some(Err(e)) = saved {
            self.fail(tr!(
                "impostazioni non salvate ({e})",
                "settings not saved ({e})"
            ));
        }
    }
}
