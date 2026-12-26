//! The AK33 RGB's worker thread: one per connected keyboard, the only code
//! that talks to it. It reads everything at start, then runs the queued
//! commands one at a time; every change is read back and compared.

use eframe::egui;
use hub_device::DetectedDevice;
use hub_device::ak33::{Ak33Link, LinkError};
use hub_i18n::tr;
use hub_protocol::ak33::{Colors, Config, KeyMap, Macros, PROFILES};
use std::sync::mpsc::{Receiver, Sender, channel};

/// What was read from the keyboard.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// The active profile.
    pub profile: u8,
    /// Lighting and keys of every profile.
    pub configs: Vec<Config>,
    pub keys: Vec<KeyMap>,
    /// The factory key map, which tells where each key is.
    pub default_keys: KeyMap,
    /// Per-key colours, shared by the profiles.
    pub colors: Colors,
    /// The macros, shared by the profiles, and the bytes there are for them.
    pub macros: Macros,
    pub macro_room: usize,
}

impl State {
    pub fn config(&self) -> &Config {
        &self.configs[usize::from(self.profile)]
    }

    pub fn keymap(&self) -> &KeyMap {
        &self.keys[usize::from(self.profile)]
    }
}

pub enum Command {
    Config(u8, Config),
    Keys(u8, KeyMap),
    Colors(Colors),
    /// The macros with every profile's keys, which name them by position.
    Macros(Macros, Vec<KeyMap>),
    Profile(u8),
    /// Reads the lighting again: Fn shortcuts change it on the keyboard.
    Refresh,
    /// The worker ends (sent when its handle is dropped).
    Stop,
}

pub enum Reply {
    Loaded(Box<State>),
    /// A change finished; `Err` with the reason.
    Done(Result<(), String>),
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
        std::thread::Builder::new()
            .name("ak33".into())
            .spawn(move || run(dev, commands, replies, ctx))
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

fn run(
    dev: DetectedDevice,
    commands: Receiver<Command>,
    replies: Sender<Reply>,
    ctx: egui::Context,
) {
    let send = |r: Reply| {
        let _ = replies.send(r);
        ctx.request_repaint();
    };
    let mut link = match Ak33Link::open(&dev) {
        Ok(l) => l,
        Err(e) => return send(Reply::Failed(e.to_string())),
    };
    let mut state = match load(&mut link) {
        Ok(s) => s,
        Err(e) => return send(Reply::Failed(e.to_string())),
    };
    send(Reply::Loaded(Box::new(state.clone())));

    while let Ok(command) = commands.recv() {
        if matches!(command, Command::Stop) {
            return;
        }
        let is_write = !matches!(command, Command::Refresh);
        match handle(&mut link, &mut state, command) {
            Ok(kept) => {
                send(Reply::Loaded(Box::new(state.clone())));
                if is_write {
                    send(Reply::Done(kept.then_some(()).ok_or_else(|| {
                        tr(
                            "la periferica non ha accettato la modifica",
                            "the device did not take the change",
                        )
                        .to_owned()
                    })));
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "ak33");
                if is_write {
                    send(Reply::Done(Err(e.to_string())));
                }
                return send(Reply::Failed(e.to_string()));
            }
        }
    }
}

fn load(link: &mut Ak33Link) -> Result<State, LinkError> {
    let profile = link.info()?.profile();
    let default_keys = link.default_keys()?;
    let keys = (0..PROFILES)
        .map(|p| link.keys(p))
        .collect::<Result<_, _>>()?;
    let configs = (0..PROFILES)
        .map(|p| link.config(p))
        .collect::<Result<_, _>>()?;
    let (macros, macro_room) = link.macros()?;
    Ok(State {
        profile,
        configs,
        keys,
        default_keys,
        colors: link.colors()?,
        macros,
        macro_room,
    })
}

/// Runs one command and leaves in `state` what the keyboard then holds.
/// `false` when that is not what was sent.
fn handle(link: &mut Ak33Link, state: &mut State, command: Command) -> Result<bool, LinkError> {
    Ok(match command {
        Command::Config(p, wanted) => {
            let before = link.config(p)?;
            link.set_config(p, &wanted, &before)?;
            let now = link.config(p)?;
            state.configs[usize::from(p)] = now;
            now == wanted
        }
        Command::Keys(p, wanted) => {
            let before = link.keys(p)?;
            link.set_keys(p, &wanted, &before)?;
            let now = link.keys(p)?;
            let kept = now.same_keys(&wanted);
            state.keys[usize::from(p)] = now;
            kept
        }
        Command::Colors(wanted) => {
            let before = link.colors()?;
            link.set_colors(&wanted, &before)?;
            let now = link.colors()?;
            let kept = now == wanted;
            state.colors = now;
            kept
        }
        Command::Macros(wanted, keys) => {
            let before = (0..PROFILES)
                .map(|p| link.keys(p))
                .collect::<Result<Vec<_>, _>>()?;
            link.set_macros(&wanted, state.macro_room, &keys, &before)?;
            let (now, room) = link.macros()?;
            state.keys = (0..PROFILES)
                .map(|p| link.keys(p))
                .collect::<Result<_, _>>()?;
            let kept = now.bytes(room) == wanted.bytes(room)
                && state.keys.iter().zip(&keys).all(|(a, b)| a.same_keys(b));
            state.macros = now;
            kept
        }
        Command::Profile(p) => {
            state.profile = link.set_profile(p)?.profile();
            state.configs[usize::from(state.profile)] = link.config(state.profile)?;
            state.profile == p
        }
        Command::Refresh => {
            state.profile = link.info()?.profile();
            state.configs[usize::from(state.profile)] = link.config(state.profile)?;
            state.colors = link.colors()?;
            true
        }
        Command::Stop => true,
    })
}
