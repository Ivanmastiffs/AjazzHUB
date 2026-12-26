//! One open GoXLR Mini. Everything happens on the caller's thread: a request
//! waits for its answer, and what the user moves meanwhile is remembered.
//!
//! After an error the session is over: drop it and open another.

use crate::driver::{Driver, Handle};
use crate::mixer::Mixer;
use crate::protocol::{self, Command, Controls, Firmware, MAX_ANSWER};
use crate::{Error, Result};
use std::ptr::null;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

/// The driver's requests: start, reset, send a command, read its answer.
const START: u8 = 0;
const RESET: u8 = 1;
const SEND: u8 = 2;
const ANSWER: u8 = 3;

const TIMEOUT: Duration = Duration::from_secs(1);
/// How often a button held down is looked at.
const HELD: Duration = Duration::from_millis(20);

struct Event(HANDLE);

impl Event {
    fn new() -> Result<Self> {
        // SAFETY: no name and no security attributes: an ordinary event.
        let event = unsafe { CreateEventW(null(), 0, 0, null()) };
        if event.is_null() {
            return Err(Error::Driver(std::io::Error::last_os_error().to_string()));
        }
        Ok(Self(event))
    }

    fn wait(&self, time: Duration) {
        let ms = u32::try_from(time.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the event is open as long as `self`.
        unsafe { WaitForSingleObject(self.0, ms) };
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: created in `new`, closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Notice {
    /// The answer to a request can be read.
    Answer,
    /// A button or a fader moved.
    Input,
}

fn notice(data: &[u8]) -> Option<Notice> {
    match data {
        [1, 1, 1, _, _, _] => Some(Notice::Answer),
        [1, 1, 0, _, _, _] => Some(Notice::Input),
        // Audio starting and stopping, and others not known.
        _ => None,
    }
}

pub struct Session {
    // Dropped in this order: the handles before the event they signal.
    board: Handle,
    /// Notifications come on a handle of their own, as in GoXLR Utility.
    notices: Handle,
    event: Event,
    firmware: Firmware,
    index: u16,
    answer_ready: bool,
    input: bool,
}

impl Session {
    /// Opens the first GoXLR Mini and restarts its dialogue, which also
    /// starts its audio. GoXLR Utility must not be running: two programs
    /// would read each other's answers.
    pub fn open() -> Result<Self> {
        let driver = Driver::get()?;
        let event = Event::new()?;
        let (board, notices) = driver.open_mini()?;
        notices.notify(event.0)?;
        let mut session = Self {
            board,
            notices,
            event,
            firmware: Firmware::default(),
            index: 0,
            answer_ready: false,
            input: false,
        };
        session.board.read(START, 24)?;
        session.board.write(RESET, &[])?;
        session.wait_answer()?;
        session.board.read(ANSWER, MAX_ANSWER as u16)?;
        let version = session.request(Command::FirmwareVersion, &[])?;
        session.firmware = protocol::firmware_version(&version)?;
        Ok(session)
    }

    pub fn firmware(&self) -> Firmware {
        self.firmware
    }

    /// How loud the microphone is right now, in decibels.
    pub fn mic_level(&mut self) -> Result<f32> {
        protocol::mic_level(&self.request(Command::MicLevel, &[])?)
    }

    pub fn controls(&mut self) -> Result<Controls> {
        Controls::parse(&self.request(Command::Controls, &[])?)
    }

    /// Waits until a button or a fader moves, at most `time`.
    pub fn wait_input(&mut self, time: Duration) -> Result<bool> {
        self.read_notices()?;
        if !self.input {
            self.event.wait(time);
            self.read_notices()?;
        }
        Ok(std::mem::take(&mut self.input))
    }

    /// Sends what the board does not have yet.
    pub fn apply(&mut self, mixer: &mut Mixer) -> Result<()> {
        mixer.firmware = self.firmware;
        for write in mixer.pending() {
            self.request(write.command, &write.body)?;
            mixer.sent(write);
        }
        Ok(())
    }

    /// Waits at most `time` for the user's hands, then does what they ask.
    /// To be called over and over: without it the buttons do nothing.
    pub fn follow(&mut self, mixer: &mut Mixer, time: Duration) -> Result<()> {
        let look = mixer.needs_controls();
        let time = if look { time.min(HELD) } else { time };
        if self.wait_input(time)? || look {
            let controls = self.controls()?;
            mixer.follow(&controls, Instant::now());
        }
        self.apply(mixer)
    }

    fn request(&mut self, command: Command, body: &[u8]) -> Result<Vec<u8>> {
        if self.index == u16::MAX {
            self.restart_index()?;
        }
        if let Some(body) = self.exchange(command, body)? {
            return Ok(body);
        }
        // An answer to something else: number again from zero, once.
        tracing::debug!(?command, "GoXLR answers out of step");
        self.restart_index()?;
        self.exchange(command, body)?
            .ok_or(Error::BadAnswer("out of step"))
    }

    fn restart_index(&mut self) -> Result<()> {
        self.send(Command::ResetIndex, 0, &[])?;
        self.index = 0;
        Ok(())
    }

    /// `None` when the answer is not for this request.
    fn exchange(&mut self, command: Command, body: &[u8]) -> Result<Option<Vec<u8>>> {
        self.index += 1;
        let (index, body) = self.send(command, self.index, body)?;
        Ok((index == self.index).then_some(body))
    }

    fn send(&mut self, command: Command, index: u16, body: &[u8]) -> Result<(u16, Vec<u8>)> {
        // An old notice must not pass for the one of this request.
        self.read_notices()?;
        self.answer_ready = false;
        self.board
            .write(SEND, &protocol::request(command, index, body))?;
        self.wait_answer()?;
        let packet = self.board.read(ANSWER, MAX_ANSWER as u16)?;
        let (index, body) = protocol::answer(&packet)?;
        Ok((index, body.to_vec()))
    }

    fn wait_answer(&mut self) -> Result<()> {
        let end = Instant::now() + TIMEOUT;
        loop {
            self.read_notices()?;
            if std::mem::take(&mut self.answer_ready) {
                return Ok(());
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            self.event.wait(left);
        }
    }

    fn read_notices(&mut self) -> Result<()> {
        while let Some(data) = self.notices.notification()? {
            match notice(&data) {
                Some(Notice::Answer) => self.answer_ready = true,
                Some(Notice::Input) => self.input = true,
                None => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_are_told_apart() {
        assert_eq!(notice(&[1, 1, 1, 0, 0, 0]), Some(Notice::Answer));
        assert_eq!(notice(&[1, 1, 0, 0, 0, 0]), Some(Notice::Input));
        assert_eq!(notice(&[1, 0, 1, 0, 0, 0]), None);
        assert_eq!(notice(&[1, 1, 1]), None);
        assert_eq!(notice(&[]), None);
    }

    /// Sends nothing to the board: fine with GoXLR Utility running.
    #[test]
    #[ignore = "needs a GoXLR Mini"]
    fn real_device_is_found() {
        let found = crate::find().unwrap();
        println!("driver {:?}, GoXLR Mini: {}", found.driver, found.minis);
        assert_eq!(found.minis, 1);
    }

    /// The settings in the file `GOXLR_STATE`: numbers in the order read
    /// below.
    fn users_settings() -> Mixer {
        use crate::lights::{Animation, AnimationMode, Colour, Waterfall};
        use crate::mic::{Band, Compressor, Gate, Mic, MicKind};
        use crate::protocol::{Channel, Light};

        let file = std::env::var("GOXLR_STATE").unwrap();
        let text = std::fs::read_to_string(file).unwrap();
        let numbers: Vec<i32> = text
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        // 4 channels, 11 volumes, bleep, microphone button switches,
        // 6 lights, 8 rows of 6 routes, 27 of the microphone,
        // 33 of the colours.
        assert_eq!(numbers.len(), 131);
        let mut next = numbers.into_iter();
        let mut next = || next.next().unwrap();

        let mut mixer = Mixer::new([(); 4].map(|()| Channel::ALL[next() as usize]));
        for volume in &mut mixer.volumes {
            *volume = u8::try_from(next()).unwrap();
        }
        mixer.bleep = i8::try_from(next()).unwrap();
        mixer.set_mic_switches(next() == 1);
        for button in &mut mixer.lights.buttons {
            button.off = match next() {
                0 => Light::Colour2,
                2 => Light::DimmedColour1,
                4 => Light::DimmedColour2,
                other => panic!("light {other}"),
            };
        }
        for route in mixer.routes.as_flattened_mut() {
            *route = next() == 1;
        }
        let mut byte = || u8::try_from(next()).unwrap();
        let kind = [MicKind::Dynamic, MicKind::Condenser, MicKind::Jack][usize::from(byte())];
        let gains = [byte(), byte(), byte()];
        let mut small = || i8::try_from(next()).unwrap();
        mixer.mic = Mic {
            kind,
            gains,
            gate: Gate {
                on: small() == 1,
                threshold: small(),
                attenuation: small() as u8,
                attack: small() as u8,
                release: small() as u8,
            },
            compressor: Compressor {
                threshold: small(),
                ratio: small() as u8,
                attack: small() as u8,
                release: small() as u8,
                make_up_gain: small(),
            },
            de_esser: small() as u8,
            equaliser: [(); 6].map(|()| Band {
                frequency: next() as f32,
                gain: next() as i8,
            }),
        };

        let mut colour = || {
            let [_, red, green, blue] = next().to_be_bytes();
            Colour([red, green, blue])
        };
        for button in &mut mixer.lights.buttons {
            button.colours = [colour(), colour()];
        }
        for fader in &mut mixer.lights.faders {
            fader.colours = [colour(), colour()];
        }
        mixer.lights.accent = colour();
        for fader in &mut mixer.lights.faders {
            fader.gradient = next() == 1;
            fader.meter = next() == 1;
        }
        mixer.lights.animation = Animation {
            mode: match next() {
                0 => AnimationMode::RetroRainbow,
                1 => AnimationMode::RainbowDark,
                2 => AnimationMode::RainbowBright,
                3 => AnimationMode::Simple,
                _ => AnimationMode::None,
            },
            modifiers: [next() as u8, next() as u8],
            waterfall: [Waterfall::Down, Waterfall::Up, Waterfall::Off][next() as usize],
            still: false,
        };
        mixer
    }

    /// Only to be looked at: three colours, a muted fader, a rainbow, then
    /// the user's own lights.
    #[test]
    #[ignore = "needs a GoXLR Mini, with GoXLR Utility closed"]
    fn real_device_changes_its_lights() {
        use crate::lights::{AnimationMode, Colour};
        use crate::mixer::MuteState;

        let mut mixer = users_settings();
        let own = mixer.lights;
        let mut s = Session::open().unwrap();
        let mut show = |mixer: &mut Mixer, what: &str, seconds| {
            s.apply(mixer).unwrap();
            println!("{what}");
            std::thread::sleep(Duration::from_secs(seconds));
        };
        show(&mut mixer, "own", 6);
        for (name, rgb) in [
            ("red", [255, 0, 0]),
            ("green", [0, 255, 0]),
            ("blue", [0, 0, 255]),
        ] {
            let lights = &mut mixer.lights;
            lights.animation.mode = AnimationMode::None;
            for button in &mut lights.buttons {
                button.colours = [Colour(rgb); 2];
            }
            for fader in &mut lights.faders {
                fader.colours = [Colour(rgb); 2];
                fader.meter = false;
            }
            lights.accent = Colour(rgb);
            show(&mut mixer, name, 6);
        }
        mixer.set_fader_mute(0, MuteState::All);
        show(
            &mut mixer,
            "first fader muted: dark, its button flashing",
            7,
        );
        mixer.set_fader_mute(0, MuteState::Off);
        mixer.lights.animation.mode = AnimationMode::RetroRainbow;
        mixer.lights.animation.modifiers = [50, 50];
        show(&mut mixer, "rainbow", 9);
        mixer.lights = own;
        show(&mut mixer, "as before", 6);
    }

    /// Takes the place of GoXLR Utility for a minute.
    #[test]
    #[ignore = "needs a GoXLR Mini, with GoXLR Utility closed"]
    fn real_device_is_driven() {
        use crate::mixer::MuteState;
        use crate::protocol::{Light, Output};

        let mut mixer = users_settings();
        let mut s = Session::open().unwrap();
        println!("{} settings to send", mixer.pending().len());
        s.apply(&mut mixer).unwrap();
        println!("all taken");

        // Less gain, then the user's own: the level read has to follow.
        let level = |s: &mut Session| {
            let mut sum = 0.0;
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(50));
                sum += s.mic_level().unwrap();
            }
            sum / 40.0
        };
        std::thread::sleep(Duration::from_secs(1));
        println!("microphone {:.1} dB", level(&mut s));
        let own = mixer.mic;
        mixer.mic.gains = own.gains.map(|gain| gain / 4);
        s.apply(&mut mixer).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        println!("with a quarter of the gain {:.1} dB", level(&mut s));
        mixer.mic = own;
        s.apply(&mut mixer).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        println!("as before {:.1} dB", level(&mut s));

        // Nothing to the line out for a while: silence.
        let routes = mixer.routes;
        for to in &mut mixer.routes {
            to[Output::LineOut as usize] = false;
        }
        s.apply(&mut mixer).unwrap();
        println!("line out cut");
        std::thread::sleep(Duration::from_secs(3));
        mixer.routes = routes;
        s.apply(&mut mixer).unwrap();
        println!("line out back");
        let start = mixer.clone();
        let look = |m: &Mixer| {
            (
                m.volumes,
                m.faders().map(|f| f.mute.state),
                m.mic_mute().state,
                m.is_bleeping(),
            )
        };
        // The buttons flash until the first touch: the user can start.
        let mut last = look(&mixer);
        for button in &mut mixer.lights.buttons {
            button.off = Light::Flashing;
        }
        let mut mic_seen = false;
        let mut raw = s.controls().unwrap();
        println!("ready, at rest {raw:?}");
        let end = Instant::now() + Duration::from_secs(45);
        while Instant::now() < end {
            s.follow(&mut mixer, Duration::from_millis(100)).unwrap();
            // Read apart from the notices, to tell a lost one.
            let controls = s.controls().unwrap();
            if controls != raw {
                println!("raw {controls:?}");
                raw = controls;
                mixer.lights = start.lights;
            }
            let now = look(&mixer);
            if now != last {
                println!("{now:?}");
                last = now;
            }
            // The other buttons have already been tried.
            let muted = mixer.mic_mute().state != MuteState::Off;
            mic_seen |= muted;
            if mic_seen && !muted && !mixer.needs_controls() {
                break;
            }
        }
        println!("microphone button: {mic_seen}");
        mixer.lights = start.lights;
        mixer.volumes = start.volumes;
        for (i, fader) in start.faders().into_iter().enumerate() {
            mixer.set_fader_mute(i, fader.mute.state);
        }
        mixer.set_mic_mute(start.mic_mute().state);
        s.apply(&mut mixer).unwrap();
        println!("as before");
    }

    /// Changes no setting, but restarts the dialogue with the board.
    #[test]
    #[ignore = "needs a GoXLR Mini, with GoXLR Utility closed"]
    fn real_device_controls_are_read() {
        let mut s = Session::open().unwrap();
        println!("firmware {}", s.firmware());
        let mut last = s.controls().unwrap();
        println!("{last:?}");
        let end = Instant::now() + Duration::from_secs(45);
        while Instant::now() < end {
            if s.wait_input(Duration::from_millis(250)).unwrap() {
                let now = s.controls().unwrap();
                if now != last {
                    let held: Vec<_> = protocol::Button::ALL
                        .into_iter()
                        .filter(|b| now.is_held(*b))
                        .collect();
                    println!("faders {:?} held {held:?}", now.faders);
                    last = now;
                }
            }
        }
    }
}
