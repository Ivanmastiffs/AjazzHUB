//! The settings of the board as the pages and the file know them: JSON in
//! the shape of GoXLR Utility's status, so that its settings can be taken
//! over as they are. Here they become a [`Mixer`], and what the user does
//! on the board comes back.

use hub_goxlr::lights::{Animation, AnimationMode, ButtonLight, Colour, FaderLight, Waterfall};
use hub_goxlr::mic::{Band, Compressor, Gate, Mic, MicKind};
use hub_goxlr::mixer::{Mixer, MuteState, MuteTarget};
use hub_goxlr::protocol::{Channel, Light, Output};
use serde_json::{Value, json};
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

const FADERS: [&str; 4] = ["A", "B", "C", "D"];
/// In the order of [`Channel::ALL`].
const CHANNELS: [&str; 11] = [
    "Mic",
    "LineIn",
    "Console",
    "System",
    "Game",
    "Chat",
    "Sample",
    "Music",
    "Headphones",
    "MicMonitor",
    "LineOut",
];
const INPUTS: [&str; Channel::INPUTS] = [
    "Microphone",
    "LineIn",
    "Console",
    "System",
    "Game",
    "Chat",
    "Samples",
    "Music",
];
const OUTPUTS: [(&str, Output); 6] = [
    ("Headphones", Output::Headphones),
    ("BroadcastMix", Output::Stream),
    ("ChatMic", Output::ChatMic),
    ("Sampler", Output::Sampler),
    ("LineOut", Output::LineOut),
    ("StreamMix2", Output::Stream2),
];
const TARGETS: [(&str, MuteTarget); 7] = [
    ("All", MuteTarget::All),
    ("ToStream", MuteTarget::Stream),
    ("ToVoiceChat", MuteTarget::VoiceChat),
    ("ToPhones", MuteTarget::Phones),
    ("ToLineOut", MuteTarget::LineOut),
    ("ToStream2", MuteTarget::Stream2),
    ("ToStreams", MuteTarget::Streams),
];
const STATES: [(&str, MuteState); 3] = [
    ("Unmuted", MuteState::Off),
    ("MutedToX", MuteState::Target),
    ("MutedToAll", MuteState::All),
];
const MICS: [(&str, MicKind); 3] = [
    ("Dynamic", MicKind::Dynamic),
    ("Condenser", MicKind::Condenser),
    ("Jack", MicKind::Jack),
];
const BANDS: [&str; 6] = ["90Hz", "250Hz", "500Hz", "1KHz", "3KHz", "8KHz"];
/// In the order of `Button::ALL`.
const BUTTONS: [&str; 6] = [
    "Fader1Mute",
    "Fader2Mute",
    "Fader3Mute",
    "Fader4Mute",
    "Bleep",
    "Cough",
];
const OFF_LIGHTS: [(&str, Light); 3] = [
    ("Dimmed", Light::DimmedColour1),
    ("Colour2", Light::Colour2),
    ("DimmedColour2", Light::DimmedColour2),
];
const ANIMATIONS: [(&str, AnimationMode); 5] = [
    ("None", AnimationMode::None),
    ("RetroRainbow", AnimationMode::RetroRainbow),
    ("RainbowDark", AnimationMode::RainbowDark),
    ("RainbowBright", AnimationMode::RainbowBright),
    ("Simple", AnimationMode::Simple),
];
const WATERFALLS: [(&str, Waterfall); 3] = [
    ("Down", Waterfall::Down),
    ("Up", Waterfall::Up),
    ("Off", Waterfall::Off),
];

fn named<T: Copy>(table: &[(&str, T)], name: &str) -> Option<T> {
    table.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

fn name_of<T: PartialEq>(table: &[(&'static str, T)], value: &T) -> &'static str {
    table
        .iter()
        .find(|(_, v)| v == value)
        .map_or("", |(n, _)| n)
}

pub fn channel(name: &str) -> Option<Channel> {
    let place = CHANNELS.iter().position(|c| *c == name)?;
    Some(Channel::ALL[place])
}

/// For who never used GoXLR Utility: half volumes, no microphone gain and
/// no 48 V. Everything is heard but one's own voice.
pub fn default() -> Value {
    let fader =
        |channel: &str| json!({"channel": channel, "mute_type": "All", "mute_state": "Unmuted"});
    let volumes: serde_json::Map<_, _> = CHANNELS
        .iter()
        .map(|c| ((*c).to_owned(), json!(if *c == "Mic" { 255 } else { 128 })))
        .collect();
    let router: serde_json::Map<_, _> = INPUTS
        .iter()
        .map(|input| {
            let mic = *input == "Microphone";
            let to = json!({
                "Headphones": !mic, "BroadcastMix": true, "ChatMic": mic,
                "Sampler": false, "LineOut": !mic, "StreamMix2": false,
            });
            ((*input).to_owned(), to)
        })
        .collect();
    let pair = json!({"colour_one": "FFFFFF", "colour_two": "FFFFFF"});
    let button = json!({"off_style": "Dimmed", "colours": pair});
    let light = json!({"style": "Meter", "colours": pair});
    let mut gain = json!({});
    let mut frequency = json!({});
    for (band, hz) in BANDS.iter().zip([90, 250, 500, 1000, 3000, 8000]) {
        gain[format!("Equalizer{band}")] = json!(0);
        frequency[format!("Equalizer{band}")] = json!(hz);
    }
    json!({
        "fader_status": {
            "A": fader("Mic"), "B": fader("Chat"), "C": fader("Music"), "D": fader("System"),
        },
        "levels": {"output_monitor": "Headphones", "volumes": volumes, "bleep": -20, "deess": 0},
        "router": router,
        "cough_button": {"is_toggle": true, "mute_type": "All", "state": "Unmuted"},
        "mic_status": {
            "mic_type": "Dynamic",
            "mic_gains": {"Dynamic": 0, "Condenser": 0, "Jack": 0},
            "equaliser_mini": {"gain": gain, "frequency": frequency},
            "noise_gate": {
                "enabled": true, "threshold": -30, "attenuation": 100, "attack": 0, "release": 19,
            },
            "compressor": {
                "threshold": 0, "ratio": 0, "attack": 1, "release": 1, "makeup_gain": 0,
            },
        },
        "lighting": {
            "animation": {"mode": "None", "mod1": 0, "mod2": 0, "waterfall_direction": "Down"},
            "faders": {"A": light, "B": light, "C": light, "D": light},
            "buttons": {
                "Fader1Mute": button, "Fader2Mute": button, "Fader3Mute": button,
                "Fader4Mute": button, "Bleep": button, "Cough": button,
            },
            "simple": {"Accent": {"colour_one": "FFFFFF"}, "Global": {"colour_one": "FFFFFF"}},
        },
        "settings": {
            "mute_hold_duration": 500, "vc_mute_also_mute_cm": true, "vod_mode": "Routable",
        },
        // Ours: the profiles these settings belong to.
        "active_profiles": {"mixer": "", "mic": ""},
    })
}

/// The settings known here taken from `other` (a file, or GoXLR Utility's
/// status); what is missing or of another kind stays at its default, and
/// everything else (serial number, folders) is left out.
pub fn adopt(other: &Value) -> Value {
    fn take(own: &mut Value, other: &Value) {
        match (own, other) {
            (Value::Object(own), Value::Object(other)) => {
                for (key, value) in own {
                    if let Some(new) = other.get(key) {
                        take(value, new);
                    }
                }
            }
            (own @ Value::Bool(_), Value::Bool(_))
            | (own @ Value::Number(_), Value::Number(_))
            | (own @ Value::String(_), Value::String(_)) => *own = other.clone(),
            _ => {}
        }
    }
    let mut settings = default();
    take(&mut settings, other);
    settings
}

struct Reader<'a>(&'a Value);

impl Reader<'_> {
    fn text(&self, at: &str) -> &str {
        let value = self.0.pointer(at);
        value.and_then(Value::as_str).unwrap_or_default()
    }

    fn on(&self, at: &str) -> bool {
        let value = self.0.pointer(at);
        value.and_then(Value::as_bool).unwrap_or_default()
    }

    fn number(&self, at: &str) -> f64 {
        let value = self.0.pointer(at);
        value.and_then(Value::as_f64).unwrap_or_default()
    }

    /// Out of range numbers stop at the ends of the type.
    fn byte(&self, at: &str) -> u8 {
        self.number(at) as u8
    }

    fn small(&self, at: &str) -> i8 {
        self.number(at) as i8
    }

    fn colour(&self, at: &str) -> Colour {
        let rgb = u32::from_str_radix(self.text(at), 16).unwrap_or_default();
        let [_, red, green, blue] = rgb.to_be_bytes();
        Colour([red, green, blue])
    }

    fn colours(&self, at: &str) -> [Colour; 2] {
        ["one", "two"].map(|n| self.colour(&format!("{at}/colours/colour_{n}")))
    }
}

/// The mixer that does what the settings say.
pub fn mixer(settings: &Value) -> Mixer {
    let read = Reader(settings);
    let mut mixer = Mixer::new([Channel::Mic, Channel::Chat, Channel::Music, Channel::System]);
    for (i, fader) in FADERS.iter().enumerate() {
        if let Some(channel) = channel(read.text(&format!("/fader_status/{fader}/channel"))) {
            mixer.assign(i, channel);
        }
    }
    for (i, fader) in FADERS.iter().enumerate() {
        let at = format!("/fader_status/{fader}");
        if let Some(target) = named(&TARGETS, read.text(&format!("{at}/mute_type"))) {
            mixer.set_fader_mute_target(i, target);
        }
        if let Some(state) = named(&STATES, read.text(&format!("{at}/mute_state"))) {
            mixer.set_fader_mute(i, state);
        }
    }
    mixer.set_mic_switches(read.on("/cough_button/is_toggle"));
    if let Some(target) = named(&TARGETS, read.text("/cough_button/mute_type")) {
        mixer.set_mic_mute_target(target);
    }
    if let Some(state) = named(&STATES, read.text("/cough_button/state")) {
        mixer.set_mic_mute(state);
    }
    for (volume, channel) in mixer.volumes.iter_mut().zip(CHANNELS) {
        *volume = read.byte(&format!("/levels/volumes/{channel}"));
    }
    plain(&mut mixer, settings);
    mixer
}

/// The settings that only the pages change.
fn plain(mixer: &mut Mixer, settings: &Value) {
    let read = Reader(settings);
    for (routes, input) in mixer.routes.iter_mut().zip(INPUTS) {
        for (output, place) in OUTPUTS {
            routes[place as usize] = read.on(&format!("/router/{input}/{output}"));
        }
    }
    mixer.monitor =
        named(&OUTPUTS, read.text("/levels/output_monitor")).unwrap_or(Output::Headphones);
    mixer.recording_without_music = read.text("/settings/vod_mode") == "StreamNoMusic";
    mixer.chat_mute_cuts_mic = read.on("/settings/vc_mute_also_mute_cm");
    let hold = read.number("/settings/mute_hold_duration");
    mixer.long_press = Duration::from_millis((hold as u64).clamp(100, 5000));
    mixer.bleep = read.small("/levels/bleep");

    let gate = |key: &str| format!("/mic_status/noise_gate/{key}");
    let comp = |key: &str| format!("/mic_status/compressor/{key}");
    mixer.mic = Mic {
        kind: named(&MICS, read.text("/mic_status/mic_type")).unwrap_or_default(),
        gains: MICS.map(|(kind, _)| read.byte(&format!("/mic_status/mic_gains/{kind}"))),
        gate: Gate {
            on: read.on(&gate("enabled")),
            threshold: read.small(&gate("threshold")),
            attenuation: read.byte(&gate("attenuation")),
            attack: read.byte(&gate("attack")),
            release: read.byte(&gate("release")),
        },
        compressor: Compressor {
            threshold: read.small(&comp("threshold")),
            ratio: read.byte(&comp("ratio")),
            attack: read.byte(&comp("attack")),
            release: read.byte(&comp("release")),
            make_up_gain: read.small(&comp("makeup_gain")),
        },
        equaliser: BANDS.map(|band| {
            let at = "/mic_status/equaliser_mini";
            Band {
                frequency: read.number(&format!("{at}/frequency/Equalizer{band}")) as f32,
                gain: read.small(&format!("{at}/gain/Equalizer{band}")),
            }
        }),
        de_esser: read.byte("/levels/deess"),
    };

    let lights = &mut mixer.lights;
    lights.buttons = BUTTONS.map(|button| {
        let at = format!("/lighting/buttons/{button}");
        ButtonLight {
            colours: read.colours(&at),
            off: named(&OFF_LIGHTS, read.text(&format!("{at}/off_style")))
                .unwrap_or(Light::DimmedColour1),
        }
    });
    lights.faders = FADERS.map(|fader| {
        let at = format!("/lighting/faders/{fader}");
        let style = read.text(&format!("{at}/style"));
        FaderLight {
            colours: read.colours(&at),
            gradient: matches!(style, "Gradient" | "GradientMeter"),
            meter: matches!(style, "Meter" | "GradientMeter"),
        }
    });
    lights.accent = read.colour("/lighting/simple/Accent/colour_one");
    let at = "/lighting/animation";
    lights.animation = Animation {
        mode: named(&ANIMATIONS, read.text(&format!("{at}/mode"))).unwrap_or_default(),
        modifiers: [1, 2].map(|n| read.byte(&format!("{at}/mod{n}"))),
        waterfall: named(&WATERFALLS, read.text(&format!("{at}/waterfall_direction")))
            .unwrap_or_default(),
        still: false,
    };
}

/// The changes that give one colour to the whole board, as GoXLR Utility
/// does it: the faders turn black above the sound and lose their gradient,
/// the buttons are dimmed when off.
pub fn one_colour(settings: &Value, hex: &str) -> Vec<(String, Value)> {
    let mut all = Vec::new();
    for name in ["Global", "Accent"] {
        all.push((format!("/lighting/simple/{name}/colour_one"), json!(hex)));
    }
    for fader in FADERS {
        let at = format!("/lighting/faders/{fader}");
        all.push((format!("{at}/colours/colour_one"), json!("000000")));
        all.push((format!("{at}/colours/colour_two"), json!(hex)));
        let style = format!("{at}/style");
        let plain = if Reader(settings).text(&style).ends_with("Meter") {
            "Meter"
        } else {
            "TwoColour"
        };
        all.push((style, json!(plain)));
    }
    for button in BUTTONS {
        let at = format!("/lighting/buttons/{button}");
        all.push((format!("{at}/colours/colour_one"), json!(hex)));
        all.push((format!("{at}/off_style"), json!("Dimmed")));
    }
    all
}

/// A change made on a page. The settings end up as the mixer took it.
pub fn change(mixer: &mut Mixer, settings: &mut Value, at: &str, value: Value) {
    let text = value.as_str().unwrap_or_default();
    let fader = |name: &str| FADERS.iter().position(|f| *f == name);
    let parts: Vec<&str> = at.split('/').skip(1).collect();
    match parts[..] {
        ["fader_status", f, what] => {
            if let Some(f) = fader(f) {
                match what {
                    "channel" => {
                        if let Some(channel) = channel(text) {
                            mixer.assign(f, channel);
                        }
                    }
                    "mute_type" => {
                        if let Some(target) = named(&TARGETS, text) {
                            mixer.set_fader_mute_target(f, target);
                        }
                    }
                    _ => {
                        if let Some(state) = named(&STATES, text) {
                            mixer.set_fader_mute(f, state);
                        }
                    }
                }
            }
        }
        ["levels", "volumes", name] => {
            if let (Some(channel), Some(v)) = (channel(name), value.as_f64()) {
                mixer.volumes[channel as usize] = v as u8;
            }
        }
        ["cough_button", "mute_type"] => {
            if let Some(target) = named(&TARGETS, text) {
                mixer.set_mic_mute_target(target);
            }
        }
        ["cough_button", "state"] => {
            if let Some(state) = named(&STATES, text) {
                mixer.set_mic_mute(state);
            }
        }
        ["cough_button", "is_toggle"] => {
            let switches = value.as_bool().unwrap_or(true);
            mixer.set_mic_switches(switches);
            settings["cough_button"]["is_toggle"] = json!(switches);
        }
        _ => {
            if let Some(old) = settings.pointer_mut(at) {
                *old = value;
            }
            plain(mixer, settings);
        }
    }
    read_back(mixer, settings);
}

/// Writes down what the user's hands changed; `true` if anything did.
pub fn read_back(mixer: &Mixer, settings: &mut Value) -> bool {
    let mut changed = false;
    let mut put = |at: &str, value: Value| {
        if let Some(old) = settings.pointer_mut(at)
            && *old != value
        {
            *old = value;
            changed = true;
        }
    };
    for (name, volume) in CHANNELS.iter().zip(mixer.volumes) {
        put(&format!("/levels/volumes/{name}"), json!(volume));
    }
    for (name, fader) in FADERS.iter().zip(mixer.faders()) {
        let at = format!("/fader_status/{name}");
        let channel = CHANNELS[fader.channel as usize];
        put(&format!("{at}/channel"), json!(channel));
        let target = name_of(&TARGETS, &fader.mute.target);
        put(&format!("{at}/mute_type"), json!(target));
        let state = name_of(&STATES, &fader.mute.state);
        put(&format!("{at}/mute_state"), json!(state));
    }
    let mute = mixer.mic_mute();
    put(
        "/cough_button/mute_type",
        json!(name_of(&TARGETS, &mute.target)),
    );
    put("/cough_button/state", json!(name_of(&STATES, &mute.state)));
    changed
}

/// The saved settings; `None` if the board was never used from here.
pub fn load(file: &Path) -> Option<Value> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return None,
        Err(e) => {
            tracing::warn!(error = %e, "cannot read the GoXLR settings");
            return None;
        }
    };
    serde_json::from_str(&text)
        .inspect_err(|e| tracing::warn!(error = %e, "GoXLR settings not understood"))
        .ok()
        .map(|settings| adopt(&settings))
}

pub fn save(file: &Path, settings: &Value) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("json.tmp");
    std::fs::write(&new, format!("{settings:#}"))?;
    std::fs::rename(&new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_settings_are_all_understood() {
        let mut settings = default();
        let m = mixer(&settings);
        assert!(!read_back(&m, &mut settings), "nothing to correct");
        assert_eq!(m.mic, Mic::default());
        assert_eq!(m.lights, hub_goxlr::lights::Lights::default());
        assert_eq!(m.volumes[Channel::Mic as usize], 255);
        assert_eq!(m.faders()[1].channel, Channel::Chat);
        assert!(m.routes[Channel::Mic as usize][Output::ChatMic as usize]);
        assert!(!m.routes[Channel::Mic as usize][Output::Headphones as usize]);
    }

    #[test]
    fn only_the_known_settings_are_taken_over() {
        let taken = adopt(&json!({
            "hardware": {"serial_number": "S1"},
            "levels": {"bleep": -18, "volumes": {"Music": 68, "Chat": "loud"}},
            "mic_status": {"mic_type": "Jack", "mic_gains": {"Jack": 30}},
        }));
        assert!(taken.get("hardware").is_none());
        let m = mixer(&taken);
        assert_eq!(m.bleep, -18);
        assert_eq!(m.volumes[Channel::Music as usize], 68);
        assert_eq!(m.volumes[Channel::Chat as usize], 128);
        assert_eq!((m.mic.kind, m.mic.gain()), (MicKind::Jack, 30));
        assert_eq!(adopt(&json!(3)), default());
    }

    #[test]
    fn mutes_come_back_as_they_were() {
        let mut settings = default();
        settings["fader_status"]["B"]["mute_type"] = json!("ToStream");
        settings["fader_status"]["B"]["mute_state"] = json!("MutedToX");
        settings["cough_button"]["state"] = json!("MutedToAll");
        let m = mixer(&settings);
        assert_eq!(m.faders()[1].mute.target, MuteTarget::Stream);
        assert_eq!(m.faders()[1].mute.state, MuteState::Target);
        assert_eq!(m.mic_mute().state, MuteState::All);
        assert!(!read_back(&m, &mut settings));
    }

    #[test]
    fn a_channel_already_on_a_fader_is_swapped() {
        let mut settings = default();
        let mut m = mixer(&settings);
        change(
            &mut m,
            &mut settings,
            "/fader_status/A/channel",
            json!("Music"),
        );
        assert_eq!(settings["fader_status"]["A"]["channel"], "Music");
        assert_eq!(settings["fader_status"]["C"]["channel"], "Mic");
    }

    #[test]
    fn every_change_reaches_the_mixer() {
        let mut settings = default();
        let mut m = mixer(&settings);
        for (at, value) in [
            ("/levels/volumes/Game", json!(7)),
            ("/fader_status/D/mute_state", json!("MutedToX")),
            ("/router/Game/Sampler", json!(true)),
            ("/mic_status/noise_gate/threshold", json!(-42)),
            ("/lighting/faders/A/colours/colour_two", json!("FF00F6")),
            ("/lighting/faders/A/style", json!("Gradient")),
            ("/lighting/animation/mode", json!("RainbowDark")),
            ("/cough_button/is_toggle", json!(false)),
        ] {
            change(&mut m, &mut settings, at, value.clone());
            assert_eq!(settings.pointer(at), Some(&value), "{at}");
        }
        assert_eq!(m.volumes[Channel::Game as usize], 7);
        assert_eq!(m.faders()[3].mute.state, MuteState::Target);
        assert!(m.routes[Channel::Game as usize][Output::Sampler as usize]);
        assert_eq!(m.mic.gate.threshold, -42);
        let light = m.lights.faders[0];
        assert_eq!(light.colours[1], Colour([0xff, 0, 0xf6]));
        assert!(light.gradient && !light.meter);
        assert_eq!(m.lights.animation.mode, AnimationMode::RainbowDark);
        // The file gives the same mixer again.
        let again = mixer(&settings);
        assert_eq!((again.mic, again.lights), (m.mic, m.lights));
        assert_eq!((again.volumes, again.routes), (m.volumes, m.routes));
        assert_eq!(again.faders(), m.faders());
    }

    #[test]
    fn one_colour_reaches_every_light() {
        let mut settings = default();
        for (fader, style) in [
            ("A", "Gradient"),
            ("B", "GradientMeter"),
            ("C", "TwoColour"),
        ] {
            settings["lighting"]["faders"][fader]["style"] = json!(style);
        }
        let mut m = mixer(&settings);
        for (at, value) in one_colour(&settings, "00FF20") {
            assert!(settings.pointer(&at).is_some(), "{at}");
            change(&mut m, &mut settings, &at, value);
        }
        let green = Colour([0, 0xff, 0x20]);
        assert_eq!(m.lights.accent, green);
        assert!(m.lights.buttons.iter().all(|b| b.colours[0] == green));
        let black = Colour([0; 3]);
        assert!(m.lights.faders.iter().all(|f| f.colours == [black, green]));
        // A gradient to black is lost, the sound is not.
        let styles = ["A", "B", "C", "D"].map(|f| &settings["lighting"]["faders"][f]["style"]);
        assert_eq!(styles, ["TwoColour", "Meter", "TwoColour", "Meter"]);
    }

    #[test]
    fn the_drawn_cough_button_mutes() {
        const STATE: &str = "/cough_button/state";
        let mut settings = default();
        let mut m = mixer(&settings);
        for (name, state) in STATES.into_iter().rev() {
            change(&mut m, &mut settings, STATE, json!(name));
            assert_eq!(m.mic_mute().state, state);
            assert_eq!(settings.pointer(STATE), Some(&json!(name)));
        }
        // Held, only the finger decides.
        change(
            &mut m,
            &mut settings,
            "/cough_button/is_toggle",
            json!(false),
        );
        change(&mut m, &mut settings, STATE, json!("MutedToX"));
        assert_eq!(settings.pointer(STATE), Some(&json!("Unmuted")));
    }

    #[test]
    fn unknown_places_and_names_change_nothing() {
        let mut settings = default();
        let mut m = mixer(&settings);
        change(&mut m, &mut settings, "/nothing/here", json!(1));
        change(
            &mut m,
            &mut settings,
            "/fader_status/A/channel",
            json!("Radio"),
        );
        change(
            &mut m,
            &mut settings,
            "/fader_status/Z/channel",
            json!("Mic"),
        );
        assert_eq!(settings, default());
    }

    #[test]
    fn the_file_is_read_back() {
        let folder = std::env::temp_dir().join(format!("goxlr-settings-{}", std::process::id()));
        let file = folder.join("goxlr.json");
        assert_eq!(load(&file), None);
        let mut settings = default();
        settings["levels"]["bleep"] = json!(-9);
        save(&file, &settings).unwrap();
        save(&file, &settings).unwrap();
        assert_eq!(load(&file), Some(settings));
        std::fs::write(&file, "{").unwrap();
        assert_eq!(load(&file), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// To be filmed beside GoXLR Utility doing the same: the steps in the
    /// JSON file `GOXLR_SCRIPT`, each `{"name", "seconds", "ours": [[place,
    /// value]]}`, where the place "one_colour" stands for the whole board,
    /// made as the pages make them over the settings in `GOXLR_FILE`, which
    /// is not written.
    #[test]
    #[ignore = "needs a GoXLR Mini, with every other program for it closed"]
    fn real_device_follows_a_script() {
        use std::time::{Duration, SystemTime, UNIX_EPOCH};

        let file = std::env::var("GOXLR_FILE").unwrap();
        let mut settings = load(Path::new(&file)).unwrap();
        let script = std::fs::read_to_string(std::env::var("GOXLR_SCRIPT").unwrap()).unwrap();
        let script: Vec<Value> = serde_json::from_str(&script).unwrap();
        let mut m = mixer(&settings);
        let mut session = hub_goxlr::Session::open().unwrap();
        for step in script {
            for pair in step["ours"].as_array().unwrap() {
                let (at, value) = (pair[0].as_str().unwrap(), pair[1].clone());
                let changes = if at == "one_colour" {
                    one_colour(&settings, value.as_str().unwrap())
                } else {
                    assert!(settings.pointer(at).is_some(), "{at}");
                    vec![(at.to_owned(), value)]
                };
                for (at, value) in changes {
                    change(&mut m, &mut settings, &at, value);
                    session.apply(&mut m).unwrap();
                }
            }
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            println!(
                "STEP {} {}",
                now.as_millis(),
                step["name"].as_str().unwrap()
            );
            let time = Duration::from_secs_f64(step["seconds"].as_f64().unwrap());
            std::thread::sleep(time);
        }
    }

    /// Only to be looked at (and filmed): the animations in `GOXLR_STEPS`,
    /// each "seconds mode mod1 mod2 waterfall style", then if wanted the
    /// state of the third fader, divided by commas, over
    /// the settings in the file `GOXLR_FILE`, which is not written. When each
    /// starts is printed.
    #[test]
    #[ignore = "needs a GoXLR Mini, with every other program for it closed"]
    fn real_device_shows_its_animations() {
        use std::time::{Duration, SystemTime, UNIX_EPOCH};

        let file = std::env::var("GOXLR_FILE").unwrap();
        let mut settings = load(Path::new(&file)).unwrap();
        let mut put = |at: String, value: Value| *settings.pointer_mut(&at).unwrap() = value;
        for fader in ["A", "B", "C", "D"] {
            let colours = format!("/lighting/faders/{fader}/colours");
            put(format!("{colours}/colour_one"), "FF0000".into());
            put(format!("{colours}/colour_two"), "0000FF".into());
        }
        for button in 1..=4 {
            let colours = format!("/lighting/buttons/Fader{button}Mute/colours");
            put(format!("{colours}/colour_one"), "FFFF00".into());
            put(format!("{colours}/colour_two"), "00FF00".into());
        }
        put("/lighting/simple/Accent/colour_one".into(), "FF00FF".into());

        let mut session = hub_goxlr::Session::open().unwrap();
        for step in std::env::var("GOXLR_STEPS").unwrap().split(',') {
            let parts: Vec<&str> = step.split_whitespace().collect();
            let [seconds, mode, mod1, mod2, waterfall, style, ref third @ ..] = parts[..] else {
                panic!("{step}");
            };
            let mut put = |at: &str, value: Value| *settings.pointer_mut(at).unwrap() = value;
            put("/lighting/animation/mode", mode.into());
            put(
                "/lighting/animation/mod1",
                mod1.parse::<u8>().unwrap().into(),
            );
            put(
                "/lighting/animation/mod2",
                mod2.parse::<u8>().unwrap().into(),
            );
            put("/lighting/animation/waterfall_direction", waterfall.into());
            for fader in ["A", "B", "C", "D"] {
                put(&format!("/lighting/faders/{fader}/style"), style.into());
            }
            let state = third.first().copied().unwrap_or("Unmuted");
            put("/fader_status/C/mute_state", state.into());
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            session.apply(&mut mixer(&settings)).unwrap();
            println!("STEP {} {step}", now.as_millis());
            std::thread::sleep(Duration::from_secs_f64(seconds.parse().unwrap()));
        }
    }
}
