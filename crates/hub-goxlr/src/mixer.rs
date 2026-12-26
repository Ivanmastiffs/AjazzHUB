//! What the board should be doing, and what its buttons and faders change.
//! No I/O. The rules of the buttons are those of GoXLR Utility.
//!
//! The board does not mute by itself: it says which button is down, and the
//! program answers. So nothing here is sent step by step: [`Mixer::pending`]
//! compares the whole wanted state with what the board already has.

use crate::lights::{Hold, Lights};
use crate::mic::Mic;
use crate::protocol::{
    Button, Channel, Command, Controls, Effect, Firmware, Light, MicSetting, Output, Write,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// What a short press of a mute button silences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MuteTarget {
    #[default]
    All,
    Stream,
    VoiceChat,
    Phones,
    LineOut,
    Stream2,
    Streams,
}

impl MuteTarget {
    fn outputs(self) -> &'static [Output] {
        match self {
            MuteTarget::All => &[],
            MuteTarget::Stream => &[Output::Stream],
            MuteTarget::VoiceChat => &[Output::ChatMic],
            MuteTarget::Phones => &[Output::Headphones],
            MuteTarget::LineOut => &[Output::LineOut],
            MuteTarget::Stream2 => &[Output::Stream2],
            MuteTarget::Streams => &[Output::Stream, Output::Stream2],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MuteState {
    #[default]
    Off,
    /// Short press: silent towards the chosen target.
    Target,
    /// Long press: silent everywhere, and the button flashes.
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mute {
    pub target: MuteTarget,
    pub state: MuteState,
}

impl Mute {
    fn everywhere(self) -> bool {
        match self.state {
            MuteState::Off => false,
            MuteState::Target => self.target == MuteTarget::All,
            MuteState::All => true,
        }
    }

    fn short_press(&mut self) {
        self.state = match self.state {
            MuteState::Off => MuteState::Target,
            _ => MuteState::Off,
        };
    }

    /// Takes away the outputs this mute silences.
    fn cut(self, channel: Channel, to: &mut [bool; 6], recording: Option<Output>) {
        if self.everywhere() {
            // The other channels are muted as a whole.
            if channel == Channel::Mic {
                *to = [false; 6];
            }
        } else if self.state == MuteState::Target {
            for output in self.target.outputs() {
                to[*output as usize] = false;
            }
            if let Some(recording) = recording
                && self.target == MuteTarget::Stream
            {
                to[recording as usize] = false;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fader {
    pub channel: Channel,
    pub mute: Mute,
}

#[derive(Debug, Clone, Copy)]
struct Press {
    since: Instant,
    /// The long press has been served, or the button was already down when
    /// the program started: letting go does nothing.
    served: bool,
}

#[derive(Debug, Clone)]
pub struct Mixer {
    /// In the order of [`Channel`].
    pub volumes: [u8; 11],
    /// Rows in the order of [`Channel`], columns in that of [`Output`].
    pub routes: [[bool; 6]; Channel::INPUTS],
    /// The headphones hear what goes to this output.
    pub monitor: Output,
    /// The recording (second stream mix, or the sampler where the firmware
    /// has none) gets what the stream gets, without the music.
    pub recording_without_music: bool,
    pub mic: Mic,
    /// Loudness of the bleep in decibels, -36 to 0.
    pub bleep: i8,
    pub lights: Lights,
    pub hold: Hold,
    /// Silencing the voice chat also silences the microphone in it.
    pub chat_mute_cuts_mic: bool,
    pub long_press: Duration,
    /// Set by the session.
    pub firmware: Firmware,

    faders: [Fader; 4],
    mic_mute: Mute,
    /// The microphone button switches; otherwise it mutes while held.
    mic_switches: bool,

    /// Buttons down, in the order of [`Button::ALL`].
    presses: [Option<Press>; 6],
    /// Last position read of each fader.
    positions: Option<[u8; 4]>,
    sent: HashMap<Command, Vec<u8>>,
}

impl Mixer {
    pub fn new(channels: [Channel; 4]) -> Self {
        Self {
            volumes: [0; 11],
            routes: [[false; 6]; Channel::INPUTS],
            monitor: Output::Headphones,
            recording_without_music: false,
            mic: Mic::default(),
            bleep: -20,
            lights: Lights::default(),
            hold: Hold::No,
            chat_mute_cuts_mic: true,
            long_press: Duration::from_millis(500),
            firmware: Firmware::default(),
            faders: channels.map(|channel| Fader {
                channel,
                mute: Mute::default(),
            }),
            mic_mute: Mute::default(),
            mic_switches: true,
            presses: [None; 6],
            positions: None,
            sent: HashMap::new(),
        }
    }

    /// Everything as in `new`, on the same board: only what differs is
    /// sent, and a button being held stays so.
    pub fn become_like(&mut self, new: Mixer) {
        let old = std::mem::replace(self, new);
        self.firmware = old.firmware;
        self.hold = old.hold;
        self.presses = old.presses;
        self.positions = old.positions;
        self.sent = old.sent;
        // The board may change a volume when its fader changes: all are
        // sent again, those not going up before anything is opened.
        for (command, body) in &mut self.sent {
            if matches!(command, Command::Volume(_)) {
                body.push(0);
            }
        }
        // Held, the microphone button goes on muting.
        let held = Button::ALL.iter().position(|b| *b == Button::MicMute);
        if !self.mic_switches && held.is_some_and(|i| self.presses[i].is_some()) {
            self.mic_mute.state = MuteState::Target;
        }
    }

    pub fn faders(&self) -> [Fader; 4] {
        self.faders
    }

    pub fn mic_mute(&self) -> Mute {
        self.mic_mute
    }

    pub fn is_bleeping(&self) -> bool {
        self.presses[4].is_some()
    }

    /// The controls have to be read even if nothing moves: a button is down,
    /// or they were never read.
    pub fn needs_controls(&self) -> bool {
        self.positions.is_none() || self.presses.iter().any(Option::is_some)
    }

    /// Gives a fader another channel. If another fader has it, the two are
    /// swapped with their mutes.
    pub fn assign(&mut self, fader: usize, channel: Channel) {
        let old = self.faders[fader].channel;
        if old == channel {
            return;
        }
        if let Some(other) = self.faders.iter().position(|f| f.channel == channel) {
            self.faders.swap(fader, other);
        } else {
            // Nothing would be left to unmute the old channel with.
            self.faders[fader].mute.state = MuteState::Off;
            self.faders[fader].channel = channel;
        }
        // The board may have changed these volumes on its own.
        self.sent.remove(&Command::Volume(old));
        self.sent.remove(&Command::Volume(channel));
    }

    pub fn set_fader_mute(&mut self, fader: usize, state: MuteState) {
        self.faders[fader].mute.state = state;
    }

    pub fn set_fader_mute_target(&mut self, fader: usize, target: MuteTarget) {
        change_target(&mut self.faders[fader].mute, target);
    }

    /// Only for a button that switches: otherwise the finger decides.
    pub fn set_mic_mute(&mut self, state: MuteState) {
        if self.mic_switches {
            self.mic_mute.state = state;
        }
    }

    pub fn set_mic_mute_target(&mut self, target: MuteTarget) {
        change_target(&mut self.mic_mute, target);
    }

    pub fn set_mic_switches(&mut self, switches: bool) {
        if self.mic_switches != switches {
            self.mic_switches = switches;
            self.mic_mute.state = MuteState::Off;
        }
    }

    /// Follows the user's hands. While a button is down it has to be called
    /// often, moved or not, to notice a long press.
    pub fn follow(&mut self, controls: &Controls, now: Instant) {
        let first = self.positions.is_none();
        for (i, button) in Button::ALL.into_iter().enumerate() {
            match (controls.is_held(button), self.presses[i]) {
                (true, None) => {
                    self.presses[i] = Some(Press {
                        since: now,
                        served: first,
                    });
                    if button == Button::MicMute && !self.mic_switches {
                        self.mic_mute.state = MuteState::Target;
                    }
                }
                (true, Some(press)) => {
                    if !press.served && now.duration_since(press.since) > self.long_press {
                        self.presses[i] = Some(Press {
                            served: true,
                            ..press
                        });
                        if let Some(mute) = self.switch(button) {
                            mute.state = MuteState::All;
                        }
                    }
                }
                (false, Some(press)) => {
                    self.presses[i] = None;
                    if button == Button::MicMute && !self.mic_switches {
                        self.mic_mute.state = MuteState::Off;
                    } else if !press.served
                        && let Some(mute) = self.switch(button)
                    {
                        mute.short_press();
                    }
                }
                (false, None) => {}
            }
        }

        // The first reading is where the faders were left, not a movement.
        let old = self.positions.replace(controls.faders);
        for (i, position) in controls.faders.into_iter().enumerate() {
            if old.is_some_and(|old| old[i] != position) {
                let channel = self.faders[i].channel;
                self.volumes[channel as usize] = position;
                // The board has already changed it.
                self.sent.insert(Command::Volume(channel), vec![position]);
            }
        }
    }

    /// The mute a button switches, if it does.
    fn switch(&mut self, button: Button) -> Option<&mut Mute> {
        match button {
            Button::Fader1Mute => Some(&mut self.faders[0].mute),
            Button::Fader2Mute => Some(&mut self.faders[1].mute),
            Button::Fader3Mute => Some(&mut self.faders[2].mute),
            Button::Fader4Mute => Some(&mut self.faders[3].mute),
            Button::MicMute if self.mic_switches => Some(&mut self.mic_mute),
            Button::MicMute | Button::Bleep => None,
        }
    }

    fn fader_mute(&self, channel: Channel) -> Mute {
        self.faders
            .iter()
            .find(|f| f.channel == channel)
            .map_or_else(Mute::default, |f| f.mute)
    }

    fn is_muted(&self, channel: Channel) -> bool {
        self.fader_mute(channel).everywhere()
            || (channel == Channel::Mic && self.mic_mute.everywhere())
    }

    /// The routes of an input after the mutes.
    fn open_routes(&self, input: Channel) -> [bool; 6] {
        let mut to = self.routes[input as usize];
        let recording = self.recording_without_music.then(|| {
            if self.firmware.has_stream2() {
                Output::Stream2
            } else {
                Output::Sampler
            }
        });
        if let Some(recording) = recording {
            to[recording as usize] = input != Channel::Music && to[Output::Stream as usize];
        }
        self.fader_mute(input).cut(input, &mut to, recording);
        if input == Channel::Mic {
            self.mic_mute.cut(input, &mut to, recording);
            if self.chat_mute_cuts_mic && self.is_muted(Channel::Chat) {
                to[Output::ChatMic as usize] = false;
            }
        }
        to[Output::Headphones as usize] = to[self.monitor as usize];
        to
    }

    fn button_lights(&self) -> [u8; 24] {
        // The other places are buttons of the full-size GoXLR.
        let mut lights = [Light::DimmedColour1 as u8; 24];
        for (i, button) in Button::ALL.into_iter().enumerate() {
            let mute = match button {
                Button::Bleep if self.is_bleeping() => MuteState::Target,
                Button::Bleep => MuteState::Off,
                Button::MicMute => self.mic_mute.state,
                _ => self.faders[i].mute.state,
            };
            lights[button as usize] = match mute {
                MuteState::Off => self.lights.buttons[i].off,
                MuteState::Target => Light::Colour1,
                MuteState::All => Light::Flashing,
            } as u8;
        }
        lights
    }

    fn wanted(&self) -> Vec<Write> {
        let mut all = Vec::new();
        for (i, fader) in (0u8..).zip(&self.faders) {
            all.push(Write::new(
                Command::Fader(i),
                [fader.channel as u8, 0, 0, 0],
            ));
        }
        for channel in Channel::ALL {
            let muted = self.is_muted(channel);
            all.push(Write::new(Command::Muted(channel), [u8::from(muted)]));
            let volume = self.volumes[channel as usize];
            all.push(Write::new(Command::Volume(channel), [volume]));
        }
        for input in &Channel::ALL[..Channel::INPUTS] {
            all.extend(Write::routing(
                *input,
                self.open_routes(*input),
                self.firmware.has_stream2(),
            ));
        }
        let mic_muted = i32::from(self.is_muted(Channel::Mic));
        all.push(Write::effect(Effect::MicMute, mic_muted));
        let bleep = self.bleep.clamp(-36, 0);
        all.push(Write::effect(Effect::BleepLevel, bleep.into()));
        all.push(Write::mic_setting(
            MicSetting::BleepLevel,
            f32::from(bleep) * 65536.0,
        ));
        all.extend(self.mic.writes());
        if self.firmware.has_mixes() {
            all.extend(Write::one_mix(self.firmware.has_stream2()));
        }
        let dark = self.faders.map(|f| f.mute.everywhere());
        all.extend(self.lights.held(self.hold).writes(dark, self.firmware));
        all.push(Write::new(Command::ButtonLights, self.button_lights()));
        all
    }

    /// What the board does not have yet, in the order to send it: silence
    /// first and sound last, so that a change never makes a loud moment.
    pub fn pending(&self) -> Vec<Write> {
        let mut writes = self.wanted();
        let has = |w: &Write| self.sent.get(&w.command) == Some(&w.body);
        let recolour = self.lights.held(self.hold).colours_follow_animation()
            && writes
                .iter()
                .any(|w| w.command == Command::Animation && !has(w));
        writes.retain(|w| !has(w) || (recolour && w.command == Command::Colours));
        writes.sort_by_key(|w| match w.command {
            // The board may touch a volume when its fader changes.
            Command::Fader(_) => 0,
            Command::Muted(_) if w.body == [1] => 1,
            Command::Volume(_) if self.sent.get(&w.command).is_some_and(|old| w.body < *old) => 2,
            Command::Volume(_) => 4,
            Command::Muted(_) => 5,
            _ => 3,
        });
        writes
    }

    /// The board has taken this.
    pub fn sent(&mut self, write: Write) {
        self.sent.insert(write.command, write.body);
    }

    /// For a board just opened: it may have anything in it.
    pub fn forget_board(&mut self) {
        self.sent.clear();
        self.positions = None;
        self.presses = [None; 6];
        if !self.mic_switches {
            self.mic_mute.state = MuteState::Off;
        }
    }
}

/// A mute in force ends, or it would change under the user's ears.
fn change_target(mute: &mut Mute, target: MuteTarget) {
    if mute.target != target {
        *mute = Mute {
            target,
            state: MuteState::Off,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_animation_stops_and_goes_on() {
        use crate::lights::AnimationMode;

        let mut mixer = Mixer::new([Channel::Mic, Channel::Chat, Channel::Music, Channel::System]);
        mixer.firmware = Firmware([1, 2, 1, 49]);
        for mode in [AnimationMode::RainbowDark, AnimationMode::Simple] {
            mixer.lights.animation.mode = mode;
            let mut step = |hold| {
                mixer.hold = hold;
                let writes = mixer.pending();
                for write in &writes {
                    mixer.sent(write.clone());
                }
                writes
            };
            step(Hold::No);
            let ready = step(Hold::Ready);
            assert!(
                ready
                    .iter()
                    .all(|w| matches!(w.command, Command::FaderStyle(_)))
            );
            // The colours, sent again, would cover what it has stopped at.
            let [still] = &step(Hold::Still)[..] else {
                panic!("only the animation changes");
            };
            assert_eq!(still.command, Command::Animation);
            assert_eq!(still.body[..2], [0, mode as u8]);
            let on = step(Hold::No);
            let on = on.iter().find(|w| w.command == Command::Animation);
            assert_eq!(on.unwrap().body[..2], [1, mode as u8]);
        }
    }

    /// A mixer whose board is up to date, and its hands.
    struct Desk {
        mixer: Mixer,
        now: Instant,
        faders: [u8; 4],
    }

    impl Desk {
        fn new() -> Self {
            Self::with(|_| {})
        }

        fn with(set: impl FnOnce(&mut Mixer)) -> Self {
            let mut mixer =
                Mixer::new([Channel::Mic, Channel::Chat, Channel::Music, Channel::System]);
            mixer.volumes = [100; 11];
            mixer.routes = [[true; 6]; 8];
            set(&mut mixer);
            let mut desk = Self {
                mixer,
                now: Instant::now(),
                faders: [100; 4],
            };
            desk.hands(&[], 0);
            desk
        }

        /// Sets the buttons down and lets `ms` go by; returns what is sent.
        fn hands(&mut self, down: &[Button], ms: u64) -> Vec<Write> {
            let held = down.iter().fold(0u32, |all, b| all | 1 << *b as u32);
            let mut body = held.to_le_bytes().to_vec();
            body.extend([0; 4]);
            body.extend(self.faders);
            let controls = Controls::parse(&body).unwrap();
            self.mixer.follow(&controls, self.now);
            self.now += Duration::from_millis(ms);
            self.mixer.follow(&controls, self.now);
            self.flush()
        }

        fn flush(&mut self) -> Vec<Write> {
            let writes = self.mixer.pending();
            for w in &writes {
                self.mixer.sent(w.clone());
            }
            assert!(self.mixer.pending().is_empty());
            writes
        }

        fn press(&mut self, button: Button, ms: u64) -> Vec<Write> {
            let mut writes = self.hands(&[button], ms);
            writes.extend(self.hands(&[], 0));
            writes
        }

        fn light(&self, button: Button) -> u8 {
            self.mixer.button_lights()[button as usize]
        }
    }

    fn commands(writes: &[Write]) -> Vec<Command> {
        writes.iter().map(|w| w.command).collect()
    }

    #[test]
    fn another_mixer_sends_only_what_differs() {
        let mut desk = Desk::new();
        let mut other = desk.mixer.clone();
        other.forget_board();
        other.bleep = -10;
        desk.mixer.become_like(other);
        let sent = commands(&desk.flush());
        assert!(!sent.contains(&Command::ButtonLights));
        let volume = |c: &&Command| matches!(c, Command::Volume(_));
        assert_eq!(sent.iter().filter(volume).count(), 11);
        assert_eq!(sent.len(), 11 + 2, "the bleep is written twice");
        // The next movement is one, not where the faders were left.
        desk.faders[0] = 40;
        desk.hands(&[], 0);
        assert_eq!(desk.mixer.volumes[Channel::Mic as usize], 40);
    }

    #[test]
    fn another_mixer_is_never_louder_on_the_way() {
        let mut desk = Desk::with(|m| m.routes = [[false; 6]; 8]);
        let mut other = desk.mixer.clone();
        other.routes = [[true; 6]; 8];
        other.volumes = [200; 11];
        other.volumes[Channel::Music as usize] = 5;
        desk.mixer.become_like(other);
        let sent = commands(&desk.flush());
        let at = |c: Command| sent.iter().position(|s| *s == c).unwrap();
        let opened = |c: &Command| matches!(c, Command::Routing(_));
        let first = sent.iter().position(opened).unwrap();
        let last = sent.iter().rposition(opened).unwrap();
        assert!(at(Command::Volume(Channel::Music)) < first);
        assert!(at(Command::Volume(Channel::Chat)) > last);
    }

    #[test]
    fn a_held_microphone_button_mutes_in_another_mixer_too() {
        let mut desk = Desk::with(|m| m.set_mic_switches(false));
        desk.hands(&[Button::MicMute], 50);
        let mut other = desk.mixer.clone();
        other.mic_mute.state = MuteState::Off;
        desk.mixer.become_like(other);
        assert_eq!(desk.mixer.mic_mute().state, MuteState::Target);
        desk.hands(&[], 0);
        assert_eq!(desk.mixer.mic_mute().state, MuteState::Off);
    }

    #[test]
    fn a_new_board_gets_everything_once() {
        let mut desk = Desk::new();
        desk.mixer.forget_board();
        let all = desk.flush();
        // 4 faders, 11 volumes, 11 mutes, 16 routes, 3 levels, the lights,
        // the microphone, the colours and the styles of the faders.
        assert_eq!(all.len(), 46 + 34 + 5);
        desk.mixer.firmware = Firmware([1, 2, 1, 49]);
        assert_eq!(
            commands(&desk.flush()),
            [
                Command::HeadphonesMix,
                Command::OutputMixes,
                Command::Animation,
                Command::Colours
            ]
        );
        assert!(desk.hands(&[], 1000).is_empty());
    }

    #[test]
    fn a_short_press_mutes_and_the_next_one_unmutes() {
        let mut desk = Desk::new();
        let on = desk.press(Button::Fader3Mute, 100);
        assert_eq!(
            on,
            [
                Write::new(Command::Muted(Channel::Music), [1]),
                // Its fader goes dark.
                desk.mixer
                    .lights
                    .writes([false, false, true, false], Firmware::default())[0]
                    .clone(),
                Write::new(Command::ButtonLights, desk.mixer.button_lights()),
            ]
        );
        assert_eq!(desk.light(Button::Fader3Mute), Light::Colour1 as u8);
        let off = desk.press(Button::Fader3Mute, 100);
        assert_eq!(
            off.last().unwrap(),
            &Write::new(Command::Muted(Channel::Music), [0])
        );
        assert_eq!(desk.light(Button::Fader3Mute), Light::DimmedColour1 as u8);
    }

    #[test]
    fn a_long_press_mutes_everywhere_and_flashes() {
        let mut desk = Desk::with(|m| m.set_fader_mute_target(2, MuteTarget::Stream));
        // Short: only the way to the stream closes, the channel stays on.
        let short = desk.press(Button::Fader3Mute, 100);
        assert_eq!(
            commands(&short),
            [
                Command::Routing(0x0e),
                Command::Routing(0x0f),
                Command::ButtonLights
            ]
        );
        assert_eq!(
            desk.mixer.open_routes(Channel::Music),
            [true, false, true, true, true, true]
        );
        // Long, from there: the whole channel, before letting go.
        let long = desk.hands(&[Button::Fader3Mute], 600);
        assert_eq!(long[0], Write::new(Command::Muted(Channel::Music), [1]));
        assert_eq!(desk.light(Button::Fader3Mute), Light::Flashing as u8);
        assert!(desk.hands(&[], 0).is_empty());
        // One press ends it all.
        desk.press(Button::Fader3Mute, 100);
        assert_eq!(desk.mixer.faders()[2].mute.state, MuteState::Off);
        assert_eq!(desk.mixer.open_routes(Channel::Music), [true; 6]);
    }

    #[test]
    fn the_microphone_stays_muted_until_both_its_buttons_agree() {
        let mut desk = Desk::new();
        desk.press(Button::Fader1Mute, 100);
        desk.press(Button::MicMute, 100);
        assert_eq!(desk.mixer.open_routes(Channel::Mic), [false; 6]);
        let one = desk.press(Button::Fader1Mute, 100);
        assert_eq!(commands(&one), [Command::Colours, Command::ButtonLights]);
        assert!(desk.mixer.is_muted(Channel::Mic));
        let both = desk.press(Button::MicMute, 100);
        assert!(both.contains(&Write::new(Command::Muted(Channel::Mic), [0])));
        assert!(both.contains(&Write::effect(Effect::MicMute, 0)));
        assert_eq!(desk.mixer.open_routes(Channel::Mic), [true; 6]);
    }

    #[test]
    fn the_microphone_button_can_mute_while_held() {
        let mut desk = Desk::with(|m| m.set_mic_switches(false));
        desk.hands(&[Button::MicMute], 2000);
        assert_eq!(desk.mixer.mic_mute().state, MuteState::Target);
        assert!(desk.mixer.is_muted(Channel::Mic));
        desk.hands(&[], 0);
        assert!(!desk.mixer.is_muted(Channel::Mic));
    }

    #[test]
    fn muting_the_chat_cuts_the_microphone_in_it() {
        let mut desk = Desk::new();
        desk.press(Button::Fader2Mute, 100);
        assert!(!desk.mixer.open_routes(Channel::Mic)[Output::ChatMic as usize]);
        assert!(!desk.mixer.is_muted(Channel::Mic));
        desk.mixer.chat_mute_cuts_mic = false;
        assert_eq!(desk.mixer.open_routes(Channel::Mic), [true; 6]);
    }

    #[test]
    fn a_changed_route_is_the_only_thing_sent() {
        let mut desk = Desk::new();
        desk.mixer.routes[Channel::Game as usize][Output::Stream as usize] = false;
        assert_eq!(
            commands(&desk.flush()),
            [Command::Routing(0x0a), Command::Routing(0x0b)]
        );
        desk.mixer.mic.gains = [30, 40, 50];
        assert_eq!(desk.flush(), [Write::mic_input(1, 30)]);
    }

    #[test]
    fn the_colours_are_sent_again_when_an_animation_ends() {
        use crate::lights::AnimationMode;

        let mut desk = Desk::new();
        desk.mixer.firmware = Firmware([1, 2, 1, 49]);
        desk.flush();
        desk.mixer.lights.animation.mode = AnimationMode::RetroRainbow;
        assert_eq!(commands(&desk.flush()), [Command::Animation]);
        desk.mixer.lights.animation.mode = AnimationMode::None;
        assert_eq!(
            commands(&desk.flush()),
            [Command::Animation, Command::Colours]
        );
        desk.mixer.lights.faders[2].meter = false;
        assert_eq!(commands(&desk.flush()), [Command::FaderStyle(2)]);
    }

    #[test]
    fn the_headphones_can_hear_another_output() {
        let mut desk = Desk::new();
        desk.mixer.routes[Channel::Game as usize][Output::LineOut as usize] = false;
        desk.mixer.monitor = Output::LineOut;
        assert!(!desk.mixer.open_routes(Channel::Game)[0]);
        assert!(desk.mixer.open_routes(Channel::Chat)[0]);
    }

    #[test]
    fn the_recording_follows_the_stream_without_the_music() {
        let mut desk = Desk::with(|m| {
            m.recording_without_music = true;
            m.routes[Channel::Game as usize][Output::Stream as usize] = false;
            m.set_fader_mute_target(1, MuteTarget::Stream);
        });
        let sampler = Output::Sampler as usize;
        assert!(!desk.mixer.open_routes(Channel::Music)[sampler]);
        assert!(!desk.mixer.open_routes(Channel::Game)[sampler]);
        assert!(desk.mixer.open_routes(Channel::Chat)[sampler]);
        desk.press(Button::Fader2Mute, 100);
        assert!(!desk.mixer.open_routes(Channel::Chat)[sampler]);
        // With a second stream mix the sampler is left alone.
        desk.mixer.firmware = Firmware([1, 3, 0, 0]);
        let music = desk.mixer.open_routes(Channel::Music);
        assert!(music[sampler] && !music[Output::Stream2 as usize]);
    }

    #[test]
    fn the_bleep_button_lights_while_held() {
        let mut desk = Desk::new();
        let down = desk.hands(&[Button::Bleep], 900);
        assert_eq!(commands(&down), [Command::ButtonLights]);
        assert_eq!(desk.light(Button::Bleep), Light::Colour1 as u8);
        desk.hands(&[], 0);
        assert_eq!(desk.light(Button::Bleep), Light::DimmedColour1 as u8);
    }

    #[test]
    fn a_moved_fader_changes_the_volume_without_sending_it_back() {
        let mut desk = Desk::new();
        desk.faders[3] = 42;
        assert!(desk.hands(&[], 0).is_empty());
        assert_eq!(desk.mixer.volumes[Channel::System as usize], 42);
        // A volume set by the program holds until the fader moves again.
        desk.mixer.volumes[Channel::System as usize] = 90;
        assert_eq!(
            desk.hands(&[], 0),
            [Write::new(Command::Volume(Channel::System), [90])]
        );
        assert_eq!(desk.mixer.volumes[Channel::System as usize], 90);
    }

    #[test]
    fn what_was_there_at_the_start_changes_nothing() {
        let mut desk = Desk::new();
        desk.mixer.forget_board();
        desk.faders = [7; 4];
        desk.hands(&[Button::Fader1Mute], 900);
        desk.hands(&[], 0);
        assert_eq!(desk.mixer.volumes, [100; 11]);
        assert_eq!(desk.mixer.faders()[0].mute.state, MuteState::Off);
    }

    #[test]
    fn faders_swap_or_change_channel() {
        let mut desk = Desk::new();
        desk.press(Button::Fader3Mute, 100);
        desk.mixer.assign(0, Channel::Music);
        assert_eq!(desk.mixer.faders()[2].channel, Channel::Mic);
        assert!(desk.mixer.is_muted(Channel::Music));
        // Off the faders, a channel can be heard again.
        desk.mixer.assign(0, Channel::Game);
        assert!(!desk.mixer.is_muted(Channel::Music));
        assert!(!desk.mixer.is_muted(Channel::Game));
        let sent = commands(&desk.flush());
        assert_eq!(sent[0], Command::Fader(0));
        assert!(sent.contains(&Command::Volume(Channel::Game)));
    }

    #[test]
    fn silence_goes_first_and_sound_last() {
        let mut desk = Desk::new();
        desk.press(Button::Fader4Mute, 100);
        desk.mixer.volumes[Channel::Mic as usize] = 200;
        desk.mixer.volumes[Channel::Headphones as usize] = 10;
        desk.mixer.set_fader_mute(3, MuteState::Off);
        desk.mixer.set_fader_mute(2, MuteState::All);
        assert_eq!(
            commands(&desk.flush()),
            [
                Command::Muted(Channel::Music),
                Command::Volume(Channel::Headphones),
                Command::Colours,
                Command::ButtonLights,
                Command::Volume(Channel::Mic),
                Command::Muted(Channel::System),
            ]
        );
    }
}
