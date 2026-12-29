//! Packets of the GoXLR: a 16-byte header (command, body length, index of
//! the request, little-endian), then the body. No I/O.

use crate::{Error, Result};

pub const VENDOR: i32 = 0x1220;
pub const PRODUCT_MINI: i32 = 0x8fe4;

pub const HEADER: usize = 16;
/// Longest answer, header included.
pub const MAX_ANSWER: usize = 1040;

/// The commands this app sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    /// Restarts the numbering of the requests.
    ResetIndex,
    FirmwareVersion,
    /// Buttons held down and position of the faders.
    Controls,
    /// The channel a fader (0 to 3) moves.
    Fader(u8),
    Volume(Channel),
    Muted(Channel),
    ButtonLights,
    /// The colours of everything, see [`crate::lights`].
    Colours,
    FaderStyle(u8),
    Animation,
    /// Where one side of an input goes, see [`Channel::sides`].
    Routing(u8),
    Effect(Effect),
    MicSetting(MicSetting),
    /// Kind of microphone, with its power, and gain.
    MicInput,
    /// How loud the microphone is right now.
    MicLevel,
    /// Which of the two sets of volumes each output follows.
    OutputMixes,
    HeadphonesMix,
}

/// Settings of the microphone's own circuit, by their key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MicSetting {
    GateThreshold = 0x30200,
    GateAttack = 0x30400,
    GateRelease = 0x30600,
    GateAttenuation = 0x30900,
    Equaliser90HzFrequency = 0x40000,
    Equaliser90HzGain = 0x40001,
    Equaliser250HzFrequency = 0x40003,
    Equaliser250HzGain = 0x40004,
    Equaliser500HzFrequency = 0x40006,
    Equaliser500HzGain = 0x40007,
    Equaliser1KHzFrequency = 0x50000,
    Equaliser1KHzGain = 0x50001,
    Equaliser3KHzFrequency = 0x50003,
    Equaliser3KHzGain = 0x50004,
    Equaliser8KHzFrequency = 0x50006,
    Equaliser8KHzGain = 0x50007,
    CompressorThreshold = 0x60200,
    CompressorRatio = 0x60300,
    CompressorAttack = 0x60400,
    CompressorRelease = 0x60600,
    CompressorMakeUpGain = 0x60700,
    BleepLevel = 0x70100,
}

/// Settings of the voice processor, by their key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Effect {
    DeEsser = 0x000b,
    GateMode = 0x0010,
    GateThreshold = 0x0011,
    GateEnabled = 0x0014,
    GateAttenuation = 0x0015,
    GateAttack = 0x0016,
    GateRelease = 0x0017,
    BleepLevel = 0x0073,
    CompressorRatio = 0x013c,
    CompressorThreshold = 0x013d,
    CompressorAttack = 0x013e,
    CompressorRelease = 0x013f,
    CompressorMakeUpGain = 0x0140,
    MicMute = 0x0158,
}

/// The value is the board's number for the channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    Mic,
    LineIn,
    Console,
    System,
    Game,
    Chat,
    Sample,
    Music,
    Headphones,
    MicMonitor,
    LineOut,
}

impl Channel {
    pub const ALL: [Channel; 11] = [
        Channel::Mic,
        Channel::LineIn,
        Channel::Console,
        Channel::System,
        Channel::Game,
        Channel::Chat,
        Channel::Sample,
        Channel::Music,
        Channel::Headphones,
        Channel::MicMonitor,
        Channel::LineOut,
    ];
    /// The first ones of `ALL` are inputs, which can be routed.
    pub const INPUTS: usize = 8;

    /// Left and right side of an input, as [`Command::Routing`] wants them.
    pub fn sides(self) -> Option<[u8; 2]> {
        let left = match self {
            Channel::Mic => 0x02,
            Channel::LineIn => 0x04,
            Channel::Console => 0x06,
            Channel::System => 0x08,
            Channel::Game => 0x0a,
            Channel::Chat => 0x0c,
            Channel::Music => 0x0e,
            Channel::Sample => 0x10,
            Channel::Headphones | Channel::MicMonitor | Channel::LineOut => return None,
        };
        Some([left, left + 1])
    }
}

/// Where an input can go. `Stream2` needs firmware 1.3 on the Mini.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Headphones,
    Stream,
    ChatMic,
    Sampler,
    LineOut,
    Stream2,
}

/// The colours of a button are set apart; this says which one it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Colour2 = 0,
    Colour1 = 1,
    DimmedColour1 = 2,
    Flashing = 3,
    DimmedColour2 = 4,
}

/// A setting to send to the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub command: Command,
    pub body: Vec<u8>,
}

impl Write {
    pub fn new(command: Command, body: impl Into<Vec<u8>>) -> Self {
        Self {
            command,
            body: body.into(),
        }
    }

    pub fn effect(effect: Effect, value: i32) -> Self {
        let mut body = (effect as u32).to_le_bytes().to_vec();
        body.extend(value.to_le_bytes());
        Self::new(Command::Effect(effect), body)
    }

    pub fn mic_setting(setting: MicSetting, value: f32) -> Self {
        let mut body = (setting as u32).to_le_bytes().to_vec();
        body.extend(value.to_le_bytes());
        Self::new(Command::MicSetting(setting), body)
    }

    /// The input the gain is for: 1 XLR, 2 XLR with 48 V, 3 jack.
    pub fn mic_input(input: u8, gain: u8) -> Self {
        let mut body = vec![0; 4];
        body.extend([u8::from(input == 2), 0, 0, 0]);
        body.extend([input, 0, 0, 0]);
        body.extend([0, 0, gain, 0]);
        Self::new(Command::MicInput, body)
    }

    /// All outputs on the first set of volumes.
    pub fn one_mix(stream2: bool) -> [Self; 2] {
        let outputs = if stream2 { 5 } else { 4 };
        // Outputs after the headphones, twice their number; 0xff is none.
        let mut mixes: Vec<u8> = (1..=outputs).map(|output| output * 2).collect();
        mixes.extend((0..outputs).map(|_| 0xff));
        [
            Self::new(Command::HeadphonesMix, [0]),
            Self::new(Command::OutputMixes, mixes),
        ]
    }

    /// One [`Command::Routing`] per side. `to` follows the order of
    /// [`Output`]; `stream2` tells whether the firmware knows it.
    pub fn routing(input: Channel, to: [bool; 6], stream2: bool) -> Vec<Self> {
        let outputs = if stream2 { 6 } else { 5 };
        input
            .sides()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(side, id)| {
                // The last two bytes are for an effect of the full GoXLR.
                let mut body = vec![0; outputs * 4 + 2];
                for (output, _) in to[..outputs].iter().enumerate().filter(|(_, on)| **on) {
                    body[output * 4 + side * 2 + 1] = 0x20;
                }
                Self::new(Command::Routing(id), body)
            })
            .collect()
    }
}

impl Command {
    pub fn id(self) -> u32 {
        match self {
            Command::ResetIndex => 0,
            Command::FirmwareVersion => 0x80f << 12,
            Command::Controls => 0x800 << 12,
            Command::Effect(_) => 0x801 << 12,
            Command::Colours => 0x803 << 12,
            Command::Routing(side) => 0x804 << 12 | u32::from(side),
            Command::Fader(fader) => 0x805 << 12 | u32::from(fader),
            Command::Volume(channel) => 0x806 << 12 | channel as u32,
            Command::ButtonLights => 0x808 << 12,
            Command::Muted(channel) => 0x809 << 12 | channel as u32,
            Command::MicSetting(_) | Command::MicInput => 0x80b << 12,
            Command::MicLevel => 0x80c << 12,
            Command::FaderStyle(fader) => 0x814 << 12 | u32::from(fader),
            Command::Animation => 0x816 << 12,
            Command::OutputMixes => 0x817 << 12,
            Command::HeadphonesMix => 0x818 << 12,
        }
    }
}

pub fn request(command: Command, index: u16, body: &[u8]) -> Vec<u8> {
    let length = u16::try_from(body.len()).expect("a body is at most 1 KiB");
    let mut out = vec![0; HEADER];
    out[0..4].copy_from_slice(&command.id().to_le_bytes());
    out[4..6].copy_from_slice(&length.to_le_bytes());
    out[6..8].copy_from_slice(&index.to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// An answer: the index of the request it is for, and its body.
pub fn answer(packet: &[u8]) -> Result<(u16, &[u8])> {
    let (header, body) = packet
        .split_at_checked(HEADER)
        .ok_or(Error::BadAnswer("too short"))?;
    let length = usize::from(u16::from_le_bytes([header[4], header[5]]));
    let index = u16::from_le_bytes([header[6], header[7]]);
    let body = body.get(..length).ok_or(Error::BadAnswer("cut short"))?;
    Ok((index, body))
}

/// The buttons of the Mini; the value is their bit in the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Fader1Mute = 4,
    Fader2Mute = 9,
    Fader3Mute = 14,
    Fader4Mute = 19,
    Bleep = 22,
    MicMute = 23,
}

impl Button {
    pub const ALL: [Button; 6] = [
        Button::Fader1Mute,
        Button::Fader2Mute,
        Button::Fader3Mute,
        Button::Fader4Mute,
        Button::Bleep,
        Button::MicMute,
    ];
}

/// What the user's hands are doing on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Controls {
    held: u32,
    /// Position of the faders, 0 (down) to 255 (up).
    pub faders: [u8; 4],
}

impl Controls {
    pub fn parse(body: &[u8]) -> Result<Self> {
        let body: &[u8; 12] = body
            .first_chunk()
            .ok_or(Error::BadAnswer("controls too short"))?;
        Ok(Self {
            held: u32::from_le_bytes([body[0], body[1], body[2], body[3]]),
            // Bytes 4 to 7 are the knobs of the full-size GoXLR.
            faders: [body[8], body[9], body[10], body[11]],
        })
    }

    pub fn is_held(&self, button: Button) -> bool {
        self.held & (1 << button as u32) != 0
    }
}

/// Loudness in decibels, 0 at most, from the answer to [`Command::MicLevel`].
pub fn mic_level(body: &[u8]) -> Result<f32> {
    let level: &[u8; 2] = body
        .first_chunk()
        .ok_or(Error::BadAnswer("level too short"))?;
    let level = f32::from(u16::from_le_bytes(*level));
    Ok((level.log10() * 20.0 - 72.2).clamp(-72.2, 0.0))
}

/// Default: older than any other, with the fewest functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Firmware(pub [u32; 4]);

impl Firmware {
    /// For the Mini, like the next ones. With them came a new map of the
    /// colours.
    pub fn has_animations(self) -> bool {
        self >= Self([1, 1, 8, 0])
    }

    /// Two sets of volumes.
    pub fn has_mixes(self) -> bool {
        self >= Self([1, 2, 0, 46])
    }

    pub fn has_stream2(self) -> bool {
        self >= Self([1, 3, 0, 0])
    }
}

impl std::fmt::Display for Firmware {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [major, minor, patch, build] = self.0;
        write!(f, "{major}.{minor}.{patch}.{build}")
    }
}

/// From the answer to [`Command::FirmwareVersion`].
pub fn firmware_version(body: &[u8]) -> Result<Firmware> {
    let body: &[u8; 8] = body
        .first_chunk()
        .ok_or(Error::BadAnswer("version too short"))?;
    let packed = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);
    let build = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
    Ok(Firmware([
        packed >> 12,
        (packed >> 8) & 0xF,
        packed & 0xFF,
        build,
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_has_the_documented_header() {
        let packet = request(Command::Controls, 0x0102, &[9, 8]);
        assert_eq!(packet.len(), HEADER + 2);
        assert_eq!(packet[..8], [0x00, 0x00, 0x80, 0x00, 2, 0, 0x02, 0x01]);
        assert_eq!(packet[8..16], [0; 8]);
        assert_eq!(packet[16..], [9, 8]);
    }

    #[test]
    fn an_answer_gives_its_index_and_body() {
        let mut packet = request(Command::Controls, 7, &[1, 2, 3]);
        assert_eq!(answer(&packet).unwrap(), (7, &[1, 2, 3][..]));
        packet.pop();
        assert!(answer(&packet).is_err());
        assert!(answer(&packet[..10]).is_err());
    }

    #[test]
    fn controls_are_read_from_their_bytes() {
        let held: u32 = (1 << 9) | (1 << 23);
        let mut body = held.to_le_bytes().to_vec();
        body.extend([0, 0, 0, 0, 10, 20, 30, 255]);
        let c = Controls::parse(&body).unwrap();
        assert_eq!(c.faders, [10, 20, 30, 255]);
        let down: Vec<_> = Button::ALL.into_iter().filter(|b| c.is_held(*b)).collect();
        assert_eq!(down, [Button::Fader2Mute, Button::MicMute]);
        assert!(Controls::parse(&body[..11]).is_err());
    }

    #[test]
    fn settings_have_the_documented_bytes() {
        assert_eq!(Command::Volume(Channel::Music).id(), 0x806007);
        assert_eq!(Command::Muted(Channel::LineOut).id(), 0x80900a);
        assert_eq!(Command::Fader(3).id(), 0x805003);
        assert_eq!(
            Write::effect(Effect::BleepLevel, -18).body,
            [0x73, 0, 0, 0, 0xee, 0xff, 0xff, 0xff]
        );
        // -18 * 65536 as a 32-bit float.
        assert_eq!(
            Write::mic_setting(MicSetting::BleepLevel, -18.0 * 65536.0).body,
            [0, 1, 7, 0, 0, 0, 0x90, 0xc9]
        );
        // The gain is in the third byte of its value.
        assert_eq!(
            Write::mic_input(2, 30).body,
            [0, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 30, 0]
        );
        assert_eq!(Write::mic_input(1, 58).body[4], 0);
        assert_eq!(
            Write::one_mix(false)[1].body,
            [2, 4, 6, 8, 0xff, 0xff, 0xff, 0xff]
        );
        assert_eq!(Write::one_mix(true)[1].body.len(), 10);
    }

    #[test]
    fn the_microphone_level_is_in_decibels() {
        assert_eq!(mic_level(&[0, 0]).unwrap(), -72.2);
        assert_eq!(mic_level(&[0xff, 0xff]).unwrap(), 0.0);
        assert!((mic_level(&[100, 0]).unwrap() + 32.2).abs() < 0.01);
        assert!(mic_level(&[1]).is_err());
    }

    #[test]
    fn a_route_is_marked_on_both_sides() {
        // Headphones, line out and second stream mix.
        let to = [true, false, false, false, true, true];
        let on = |w: &Write| -> Vec<usize> {
            assert!(w.body.iter().all(|b| [0, 0x20].contains(b)));
            (0..w.body.len()).filter(|i| w.body[*i] != 0).collect()
        };
        let old = Write::routing(Channel::Chat, to, false);
        assert_eq!(old[0].command.id(), 0x80400c);
        assert_eq!(old[1].command.id(), 0x80400d);
        assert_eq!((old[0].body.len(), on(&old[0])), (22, vec![1, 17]));
        assert_eq!((old[1].body.len(), on(&old[1])), (22, vec![3, 19]));
        let new = Write::routing(Channel::Chat, to, true);
        assert_eq!((new[1].body.len(), on(&new[1])), (26, vec![3, 19, 23]));
        assert!(Write::routing(Channel::Headphones, to, true).is_empty());
    }

    /// 0x810 and 0x004 rewrite the firmware.
    #[test]
    fn no_command_touches_the_firmware() {
        let mut all = vec![
            Command::ResetIndex,
            Command::FirmwareVersion,
            Command::Controls,
            Command::ButtonLights,
            Command::Colours,
            Command::Animation,
            Command::Effect(Effect::MicMute),
            Command::MicSetting(MicSetting::BleepLevel),
            Command::MicInput,
            Command::MicLevel,
            Command::OutputMixes,
            Command::HeadphonesMix,
        ];
        all.extend((0..4).map(Command::Fader));
        all.extend((0..4).map(Command::FaderStyle));
        for c in Channel::ALL {
            all.extend([Command::Volume(c), Command::Muted(c)]);
            all.extend(c.sides().into_iter().flatten().map(Command::Routing));
        }
        assert!(
            all.iter()
                .all(|c| ![0x810, 0x004].contains(&(c.id() >> 12)))
        );
    }

    #[test]
    fn the_firmware_version_is_unpacked() {
        let mut body = 0x1201u32.to_le_bytes().to_vec();
        body.extend(49u32.to_le_bytes());
        let version = firmware_version(&body).unwrap();
        assert_eq!(version.to_string(), "1.2.1.49");
        assert!(version.has_mixes() && !version.has_stream2());
        assert!(!Firmware([1, 2, 0, 45]).has_mixes());
        assert!(Firmware([1, 3, 0, 1]).has_stream2());
    }
}
