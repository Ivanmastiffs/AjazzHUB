//! The mouse's worker thread: one per connected AJ179 PRO, the only code
//! that talks to it. It reads everything at start (in the original's order),
//! then runs the queued commands one at a time and follows what the mouse
//! reports on its event collection (DPI button, profile switch).
//!
//! Through the 2.4 GHz receiver it also asks the receiver's status every
//! 2 s, as the original: the mouse may be off, asleep or out of range, and
//! is read again when it comes back. The status is recorded in
//! `hub_device::link`, so the home screen hides a receiver whose mouse is off.

use eframe::egui;
use hub_device::DetectedDevice;
use hub_device::link::{self as rf, Link};
use hub_device::mouse::{MouseEvents, MouseLink};
use hub_protocol::mouse::receiver;
use hub_protocol::mouse::{self as proto, Action, Button, DpiTable, Notice, Options, Report, cmd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

/// What was read from the mouse.
#[derive(Debug, Clone)]
pub struct State {
    pub variant: &'static proto::Variant,
    pub firmware: u16,
    pub options: Options,
    /// DPI levels of the active profile, one per slot of the model.
    pub dpi: DpiTable,
    /// Button slots of every onboard profile: a macro slot is only free
    /// when no profile plays it.
    pub profiles: [[[u8; 4]; 16]; proto::PROFILES as usize],
    /// Fastest polling rate offered on this connection (Hz).
    pub max_rate: u32,
}

impl State {
    /// Button slots of the active profile.
    pub fn keys(&self) -> &[[u8; 4]; 16] {
        &self.profiles[usize::from(self.options.profile()).min(self.profiles.len() - 1)]
    }
}

pub enum Command {
    Options(Options),
    Dpi(u8, DpiTable),
    /// Macro reports first (each its own write), then the button.
    Key {
        profile: u8,
        button: Button,
        action: Action,
        macro_reports: Vec<Report>,
    },
    /// Rewrites macro slots, each a list of reports.
    Macros(Vec<Vec<Report>>),
    /// Makes another onboard profile active (the options with its number).
    Profile(Options),
    FactoryReset,
    Notice(Notice),
    /// The worker ends (sent when its handle is dropped).
    Stop,
}

pub enum Reply {
    Loaded(Box<State>),
    Options(Options),
    Dpi(DpiTable),
    Keys(u8, [[u8; 4]; 16]),
    /// A command finished; `Err` with the reason.
    Done(Result<(), String>),
    /// Through the receiver: the mouse is off, asleep or out of range.
    Offline,
    /// The link could not be opened or was lost.
    Failed(String),
}

pub struct Worker {
    pub key: String,
    tx: Sender<Command>,
    pub rx: Receiver<Reply>,
}

impl Worker {
    pub fn start(dev: DetectedDevice, ctx: egui::Context) -> Self {
        let (tx, commands) = channel();
        let (replies, rx) = channel();
        let key = dev.device.key.clone();
        let notices = tx.clone();
        std::thread::Builder::new()
            .name("mouse".into())
            .spawn(move || run(dev, commands, notices, replies, ctx))
            .ok();
        Self { key, tx, rx }
    }

    pub fn send(&self, command: Command) -> bool {
        self.tx.send(command).is_ok()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Stop);
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn run(
    dev: DetectedDevice,
    commands: Receiver<Command>,
    notices: Sender<Command>,
    replies: Sender<Reply>,
    ctx: egui::Context,
) {
    let send = |r: Reply| {
        let _ = replies.send(r);
        ctx.request_repaint();
    };
    let mut link = match MouseLink::open(&dev) {
        Ok(l) => l,
        Err(e) => return send(Reply::Failed(e.to_string())),
    };
    let key = dev.device.key.clone();
    let max_rate = if link.is_receiver() {
        receiver::max_rate(dev.device.product_id).unwrap_or(1000)
    } else {
        1000
    };
    let Some(mut state) = start(&mut link, &key, max_rate, &commands, &send) else {
        return;
    };
    let mut polled = std::time::Instant::now();
    // The event thread stops with this one.
    let alive = Arc::new(AtomicBool::new(true));
    let _alive = Alive(alive.clone());
    listen(&dev, notices, alive);

    // Commands that came in during a reset, run once it is done.
    let mut later = std::collections::VecDeque::new();
    loop {
        let next = match later.pop_front() {
            Some(c) => Ok(c),
            None => commands.recv_timeout(Duration::from_millis(500)),
        };
        let command = match next {
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => {
                if link.is_receiver() && polled.elapsed() >= receiver::POLL {
                    polled = std::time::Instant::now();
                    match link.status() {
                        Ok(Some(s)) if usable(&s) => note(&key, &s),
                        Ok(Some(s)) => {
                            note(&key, &s);
                            send(Reply::Offline);
                            let Some(s) = start(&mut link, &key, max_rate, &commands, &send) else {
                                return;
                            };
                            state = s;
                            polled = std::time::Instant::now();
                        }
                        Ok(None) => {}
                        Err(e) => return send(Reply::Failed(e.to_string())),
                    }
                }
                continue;
            }
        };
        let is_write = !matches!(command, Command::Notice(_));
        // The original handles each notice 300 ms after it arrives.
        if matches!(command, Command::Notice(n) if !matches!(n, Notice::Busy(_))) {
            std::thread::sleep(Duration::from_millis(300));
        }
        let result = handle(&mut link, &mut state, command, &commands, &mut later, &send);
        match result {
            Ok(()) if is_write => send(Reply::Done(Ok(()))),
            Ok(()) => {}
            // Stopped while waiting: the handle is gone, nobody listens.
            Err(e) if e.is_empty() => return,
            Err(e) => {
                tracing::warn!(error = %e, "mouse");
                if is_write {
                    send(Reply::Done(Err(e.clone())));
                }
                return send(Reply::Failed(e));
            }
        }
    }
}

/// A mouse behind the receiver that can be talked to.
fn usable(s: &receiver::Status) -> bool {
    s.paired && s.online && !s.rf_boot
}

/// Records the receiver's status for the home screen.
fn note(key: &str, s: &receiver::Status) {
    rf::note(key, if usable(s) { Link::Linked } else { Link::Lost });
    if s.paired {
        rf::note_battery(key, s.battery);
    }
}

/// Reads the mouse and announces it. Through the receiver, first waits for
/// the mouse (status every 2 s), and keeps quiet about a receiver whose
/// mouse is not an AJ179 PRO. `None` when the worker must end.
fn start(
    link: &mut MouseLink,
    key: &str,
    max_rate: u32,
    commands: &Receiver<Command>,
    send: &impl Fn(Reply),
) -> Option<State> {
    loop {
        if link.is_receiver() {
            wait_online(link, key, commands, send)?;
            match link.device_id() {
                Ok(Some(id)) if proto::variant(id).is_none() => {
                    tracing::info!(id, "receiver paired with another mouse");
                    rf::note(key, Link::Lost);
                    return idle(commands, send);
                }
                Ok(Some(_)) => {}
                // Gone again while asked: wait for it.
                Ok(None) | Err(_) => continue,
            }
        }
        match load(link, max_rate) {
            Ok(s) => {
                send(Reply::Loaded(Box::new(s.clone())));
                return Some(s);
            }
            // Switched off while being read.
            Err(_) if link.is_receiver() && !matches!(link.status(), Ok(Some(s)) if usable(&s)) => {
                continue;
            }
            Err(e) => {
                send(Reply::Failed(e));
                return None;
            }
        }
    }
}

/// Asks the receiver's status every 2 s until the mouse can be talked to.
/// Commands sent meanwhile fail. `None` when the worker must end.
fn wait_online(
    link: &mut MouseLink,
    key: &str,
    commands: &Receiver<Command>,
    send: &impl Fn(Reply),
) -> Option<()> {
    loop {
        match link.status() {
            Ok(Some(s)) => {
                note(key, &s);
                if usable(&s) {
                    return Some(());
                }
            }
            Ok(None) => return Some(()),
            Err(e) => {
                send(Reply::Failed(e.to_string()));
                return None;
            }
        }
        let until = std::time::Instant::now() + receiver::POLL;
        while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
            match commands.recv_timeout(left) {
                Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return None,
                Ok(Command::Notice(_)) => {}
                Ok(_) => send(Reply::Done(Err(offline().into()))),
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
    }
}

fn offline() -> &'static str {
    hub_i18n::tr(
        "periferica spenta o fuori portata",
        "device off or out of range",
    )
}

/// Waits for the end without talking to the device.
fn idle(commands: &Receiver<Command>, send: &impl Fn(Reply)) -> Option<State> {
    loop {
        match commands.recv() {
            Ok(Command::Stop) | Err(_) => return None,
            Ok(Command::Notice(_)) => {}
            Ok(_) => send(Reply::Done(Err(offline().into()))),
        }
    }
}

/// Startup reads, in the original's order: id, boot state, firmware,
/// options, then the active profile's DPI levels and buttons; then the
/// other profiles' buttons (reads only), so macro slots in use are known.
/// Through the receiver the boot state is the receiver's (the original
/// asks the mouse only on the cable).
fn load(link: &mut MouseLink, max_rate: u32) -> Result<State, String> {
    let id = link.device_id().map_err(err)?.ok_or_else(|| {
        hub_i18n::tr("la periferica non risponde", "the device does not answer").to_owned()
    })?;
    let boot = if link.is_receiver() {
        link.status().map_err(err)?.is_some_and(|s| s.rf_boot)
    } else {
        proto::in_bootloader(&link.ask(cmd::GET_BOOT, None).map_err(err)?)
    };
    if boot {
        return Err(hub_i18n::tr(
            "la periferica è in modalità aggiornamento firmware",
            "the device is in firmware update mode",
        )
        .into());
    }
    let variant = proto::variant(id).ok_or_else(|| {
        hub_i18n::tr!("modello {id} non riconosciuto", "model {id} not recognised")
    })?;
    let firmware = proto::firmware(&link.ask(cmd::GET_FIRMWARE, None).map_err(err)?).unwrap_or(0);
    let options = read_options(link)?;
    let profile = options.profile();
    let dpi = read_dpi(link, variant, profile)?;
    let mut profiles = [[[0u8; 4]; 16]; proto::PROFILES as usize];
    profiles[usize::from(profile)] = read_keys(link, profile)?;
    for p in (0..proto::PROFILES).filter(|p| *p != profile) {
        profiles[usize::from(p)] = read_keys(link, p)?;
    }
    Ok(State {
        variant,
        firmware,
        options,
        dpi,
        profiles,
        max_rate,
    })
}

fn unexpected() -> String {
    hub_i18n::tr(
        "risposta inattesa dalla periferica",
        "unexpected reply from the device",
    )
    .into()
}

/// The option block; the reply must echo `0xD3` (it is the template of
/// every later `0x53`).
fn read_options(link: &mut MouseLink) -> Result<Options, String> {
    let reply = link.ask(cmd::GET_OPTIONS, None).map_err(err)?;
    if reply[0] != cmd::GET_OPTIONS || usize::from(reply[8]) >= usize::from(proto::PROFILES) {
        return Err(unexpected());
    }
    Ok(Options::from_reply(reply))
}

fn read_dpi(
    link: &mut MouseLink,
    variant: &proto::Variant,
    profile: u8,
) -> Result<DpiTable, String> {
    let reply = link.ask(cmd::GET_DPI, Some(profile)).map_err(err)?;
    if reply[0] != cmd::GET_DPI || reply[1] != profile {
        return Err(unexpected());
    }
    let mut t = DpiTable::from_reply(&reply);
    t.levels.resize(
        variant.dpi_slots,
        proto::DpiLevel {
            x: 0,
            y: 0,
            color: [0xFF, 0xFF, 0xFF],
        },
    );
    if usize::from(t.current) >= variant.dpi_slots {
        t.current = 0;
    }
    Ok(t)
}

fn read_keys(link: &mut MouseLink, profile: u8) -> Result<[[u8; 4]; 16], String> {
    Ok(proto::key_matrix(
        &link.ask(cmd::GET_KEYS, Some(profile)).map_err(err)?,
    ))
}

fn handle(
    link: &mut MouseLink,
    state: &mut State,
    command: Command,
    commands: &Receiver<Command>,
    later: &mut std::collections::VecDeque<Command>,
    send: &impl Fn(Reply),
) -> Result<(), String> {
    let profile = state.options.profile();
    match command {
        Command::Options(o) => {
            link.write(&[o.write_report()]).map_err(err)?;
            state.options = o;
        }
        Command::Dpi(p, t) => {
            link.write(&[t.write_report(p)]).map_err(err)?;
            if p == profile {
                state.dpi = t;
            }
        }
        Command::Key {
            profile,
            button,
            action,
            macro_reports,
        } => {
            // The chunks back to back, as the original.
            if !macro_reports.is_empty() {
                link.write(&macro_reports).map_err(err)?;
            }
            link.write(&[proto::key_report(profile, button, action)])
                .map_err(err)?;
            let keys = read_keys(link, profile)?;
            state.profiles[usize::from(profile)] = keys;
            send(Reply::Keys(profile, keys));
        }
        Command::Macros(slots) => {
            for reports in slots.iter().filter(|r| !r.is_empty()) {
                link.write(reports).map_err(err)?;
            }
        }
        Command::Profile(o) => {
            link.write(&[o.write_report()]).map_err(err)?;
            reread_profile(link, state, send)?;
        }
        Command::FactoryReset => {
            link.write(&[proto::factory_reset()]).map_err(err)?;
            // The mouse says when it is done; then 2 s, as the original.
            let deadline = std::time::Instant::now() + Duration::from_secs(6);
            let mut deferred = Vec::new();
            while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
                match commands.recv_timeout(left) {
                    Ok(Command::Notice(Notice::Reset)) => break,
                    Ok(Command::Stop) => return Err(String::new()),
                    // Notices are stale once the state is read again.
                    Ok(Command::Notice(_)) => {}
                    // Anything else runs after the reset, so it is answered.
                    Ok(c) => deferred.push(c),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return Err(String::new()),
                }
            }
            std::thread::sleep(Duration::from_secs(2));
            *state = load(link, state.max_rate)?;
            send(Reply::Loaded(Box::new(state.clone())));
            later.extend(deferred);
        }
        Command::Notice(Notice::Dpi) => {
            state.dpi = read_dpi(link, state.variant, profile)?;
            send(Reply::Dpi(state.dpi.clone()));
        }
        Command::Notice(Notice::Rate) => {
            state.options = read_options(link)?;
            send(Reply::Options(state.options));
        }
        Command::Notice(Notice::Profile) => {
            // Through the receiver the original waits 1.5 s more.
            if link.is_receiver() {
                std::thread::sleep(receiver::PROFILE_WAIT);
            }
            reread_profile(link, state, send)?;
        }
        Command::Notice(Notice::Reset) => {
            std::thread::sleep(Duration::from_secs(2));
            *state = load(link, state.max_rate)?;
            send(Reply::Loaded(Box::new(state.clone())));
        }
        Command::Notice(Notice::Busy(_)) | Command::Stop => {}
    }
    Ok(())
}

/// After a profile switch: options, then the new profile's buttons and DPI.
fn reread_profile(
    link: &mut MouseLink,
    state: &mut State,
    send: &impl Fn(Reply),
) -> Result<(), String> {
    state.options = read_options(link)?;
    let p = state.options.profile();
    let keys = read_keys(link, p)?;
    state.profiles[usize::from(p)] = keys;
    if link.is_receiver() {
        std::thread::sleep(receiver::KEYS_WAIT);
    }
    // As the original: a short pause before the DPI levels.
    std::thread::sleep(Duration::from_millis(200));
    state.dpi = read_dpi(link, state.variant, p)?;
    send(Reply::Options(state.options));
    send(Reply::Keys(p, keys));
    send(Reply::Dpi(state.dpi.clone()));
    Ok(())
}

/// Forwards the mouse's notices to the worker until either side is gone.
/// Clears its flag when dropped.
struct Alive(Arc<AtomicBool>);

impl Drop for Alive {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

fn listen(dev: &DetectedDevice, notices: Sender<Command>, alive: Arc<AtomicBool>) {
    let Some(mut events) = MouseEvents::open(dev) else {
        tracing::debug!("mouse event collection not available");
        return;
    };
    std::thread::Builder::new()
        .name("mouse-events".into())
        .spawn(move || {
            while alive.load(Ordering::Relaxed) {
                match events.next(Duration::from_millis(500)) {
                    Ok(Some(n)) => {
                        if notices.send(Command::Notice(n)).is_err() {
                            return;
                        }
                    }
                    Ok(None) => {}
                    Err(_) => return,
                }
            }
        })
        .ok();
}
