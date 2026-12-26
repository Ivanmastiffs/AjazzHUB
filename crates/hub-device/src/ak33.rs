//! The AK33 RGB keyboard on the cable: the only path from
//! [`hub_protocol::ak33`] frames to it.
//!
//! [`Ak33Link::open`] requires a recognised AK33 RGB with its command
//! collection and the original app closed. Every frame waits for its answer,
//! with the original's timing (1 s, 3 tries, 10 ms apart).

use crate::registry::{AK33_USAGE, AK33_USAGE_PAGE};
use crate::write::Refusal;
use crate::{DetectedDevice, ProtocolFamily, Support};
use hub_hid::{ReportChannel, ReportError};
use hub_i18n::tr;
use hub_protocol::ak33::{
    self as proto, Colors, Config, FRAME_LEN, Frame, Info, KeyMap, Macros, PAUSE, ReplyError,
    TIMEOUT, TRIES,
};
use std::time::Instant;

/// An I/O error after the channel was opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct LinkError(pub String);

pub struct Ak33Link {
    channel: ReportChannel,
}

/// True when `dev` is a keyboard this module can talk to.
pub fn is_ak33(dev: &DetectedDevice) -> bool {
    dev.recognition.as_ref().is_some_and(|r| {
        r.support
            == Support::Configurable {
                family: ProtocolFamily::SonixReport04,
            }
    })
}

fn io(e: impl std::fmt::Display) -> LinkError {
    LinkError(e.to_string())
}

fn unexpected() -> LinkError {
    LinkError(
        tr(
            "risposta inattesa dalla periferica",
            "unexpected reply from the device",
        )
        .into(),
    )
}

impl Ak33Link {
    /// Checks the device and opens its command collection. Nothing is sent.
    pub fn open(dev: &DetectedDevice) -> Result<Self, Refusal> {
        if !is_ak33(dev) {
            return Err(Refusal::Device(
                tr("periferica non configurabile", "device not configurable").into(),
            ));
        }
        if !hub_hid::find_processes(crate::telemetry::AJAZZ_AK33_APP_EXECUTABLES).is_empty() {
            return Err(Refusal::Device(
                tr(
                    "l'app AJAZZ AK33 Driver è in esecuzione: chiudila prima di configurare la periferica",
                    "the AJAZZ AK33 Driver app is running: close it before configuring the device",
                )
                .into(),
            ));
        }
        let iface = dev
            .device
            .interfaces
            .iter()
            .find(|i| {
                i.usage_page == AK33_USAGE_PAGE
                    && i.usage == AK33_USAGE
                    && usize::from(i.output_len) == FRAME_LEN
                    && usize::from(i.input_len) == FRAME_LEN
            })
            .ok_or_else(|| {
                Refusal::Device(
                    tr("canale comandi non trovato", "command channel not found").into(),
                )
            })?;
        let channel = ReportChannel::open(iface).map_err(|e| {
            Refusal::Device(tr!(
                "apertura del canale comandi: {e}",
                "opening the command channel: {e}"
            ))
        })?;
        Ok(Self { channel })
    }

    /// Sends one frame and returns the data of its answer.
    fn exchange(&mut self, request: &Frame) -> Result<Vec<u8>, LinkError> {
        let mut last =
            LinkError(tr("la periferica non risponde", "the device does not answer").into());
        for attempt in 0..TRIES {
            if attempt > 0 {
                std::thread::sleep(PAUSE);
            }
            tracing::debug!("ak33 → {}", hex(request));
            self.channel.write_numbered(request, TIMEOUT).map_err(io)?;
            let until = Instant::now() + TIMEOUT;
            while let Some(left) = until.checked_duration_since(Instant::now()) {
                let answer = match self.channel.read_numbered(left) {
                    Ok(a) => a,
                    Err(ReportError::Timeout) => break,
                    Err(e) => return Err(io(e)),
                };
                tracing::debug!("ak33 ← {}", hex(&answer));
                match proto::reply(request, &answer) {
                    Ok(data) => return Ok(data.to_vec()),
                    Err(ReplyError::Other) => {}
                    Err(e @ ReplyError::Refused) => {
                        last = io(e);
                        break;
                    }
                }
            }
        }
        Err(last)
    }

    fn read(&mut self, requests: &[Frame]) -> Result<Vec<u8>, LinkError> {
        let mut out = Vec::new();
        for r in requests {
            out.extend(self.exchange(r)?);
        }
        Ok(out)
    }

    /// Runs `frames` between the begin and end commands. The end is sent
    /// even when a frame fails, so the keyboard is never left waiting.
    fn session(&mut self, frames: &[Frame]) -> Result<Vec<u8>, LinkError> {
        self.exchange(&proto::begin())?;
        let result = self.read(frames);
        std::thread::sleep(PAUSE);
        let end = self.exchange(&proto::end());
        let data = result?;
        end?;
        Ok(data)
    }

    fn write(&mut self, frames: &[Frame]) -> Result<(), LinkError> {
        if frames.is_empty() {
            return Ok(());
        }
        self.session(frames).map(|_| ())
    }

    pub fn info(&mut self) -> Result<Info, LinkError> {
        let data = self.read(&Info::read())?;
        Info::from_bytes(&data).ok_or_else(unexpected)
    }

    /// Makes `profile` the active one.
    pub fn set_profile(&mut self, profile: u8) -> Result<Info, LinkError> {
        let info = self.info()?.with_profile(profile);
        self.read(&info.write())?;
        self.info()
    }

    pub fn config(&mut self, profile: u8) -> Result<Config, LinkError> {
        let data = self.session(&Config::read(profile))?;
        Config::from_bytes(&data).ok_or_else(unexpected)
    }

    /// Writes what differs from `before`.
    pub fn set_config(
        &mut self,
        profile: u8,
        config: &Config,
        before: &Config,
    ) -> Result<(), LinkError> {
        self.write(&config.changes(before, profile))
    }

    pub fn default_keys(&mut self) -> Result<KeyMap, LinkError> {
        let data = self.read(&KeyMap::read_default())?;
        KeyMap::from_bytes(&data).ok_or_else(unexpected)
    }

    pub fn keys(&mut self, profile: u8) -> Result<KeyMap, LinkError> {
        let data = self.read(&KeyMap::read(profile))?;
        KeyMap::from_bytes(&data).ok_or_else(unexpected)
    }

    /// Writes what differs from `before`.
    pub fn set_keys(
        &mut self,
        profile: u8,
        map: &KeyMap,
        before: &KeyMap,
    ) -> Result<(), LinkError> {
        self.write(&map.changes(before, profile))
    }

    /// The macros and the room for them. An area that was never written, or
    /// that makes no sense, holds none.
    pub fn macros(&mut self) -> Result<(Macros, usize), LinkError> {
        let room = self.info()?.macro_room();
        let head = self.read(&Macros::read_head())?;
        let Some(size) = Macros::size(&head, room) else {
            return Ok((Macros::default(), room));
        };
        let data = self.read(&Macros::read(size))?;
        let macros = Macros::from_bytes(&data).unwrap_or_else(|| {
            tracing::warn!("ak33: damaged macro area");
            Macros::default()
        });
        Ok((macros, room))
    }

    /// Writes the macros, then what differs from `before` in every profile's
    /// keys, in one go as the original: keys name macros by position.
    pub fn set_macros(
        &mut self,
        macros: &Macros,
        room: usize,
        keys: &[KeyMap],
        before: &[KeyMap],
    ) -> Result<(), LinkError> {
        let mut frames = macros.write(room).map_err(io)?;
        for (p, (now, was)) in (0u8..).zip(keys.iter().zip(before)) {
            frames.extend(now.changes(was, p));
        }
        self.write(&frames)
    }

    pub fn colors(&mut self) -> Result<Colors, LinkError> {
        let data = self.session(&Colors::read())?;
        Colors::from_bytes(&data).ok_or_else(unexpected)
    }

    /// Writes what differs from `before`.
    pub fn set_colors(&mut self, colors: &Colors, before: &Colors) -> Result<(), LinkError> {
        self.write(&colors.changes(before))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}
