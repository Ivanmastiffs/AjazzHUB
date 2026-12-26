//! Reads the profiles of GoXLR Utility (and of the original GoXLR App,
//! whose files it shares) from this PC; it never writes them. They become
//! parts of the settings in the shape of `settings`.
//!
//! A mixer profile is a zip with a `profile.xml`, a microphone profile a
//! plain XML; everything worth reading is in the attributes. The meaning of
//! each was taken from GoXLR Utility 1.2.4.

use hub_i18n::tr;
use serde_json::{Map, Value, json};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

/// Largest `profile.xml` accepted; a real one is about 25 kB.
const XML_LIMIT: usize = 4 * 1024 * 1024;
/// Largest profile file accepted: it may hold a few small pictures.
const FILE_LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Default)]
pub struct Found {
    pub mixer: Vec<(String, Value)>,
    pub mic: Vec<(String, Value)>,
    pub active_mixer: Option<String>,
    pub active_mic: Option<String>,
}

/// The profiles of GoXLR Utility on this PC, if it was ever used.
pub fn find() -> Found {
    let Some(data) = std::env::var_os("APPDATA") else {
        return Found::default();
    };
    find_in(
        &PathBuf::from(data)
            .join("GoXLR-on-Linux")
            .join("GoXLR-Utility"),
    )
}

fn find_in(base: &Path) -> Found {
    let settings = std::fs::read(base.join("config").join("settings.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .unwrap_or_default();
    let folder = |key: &str, usual: &str| match settings[key].as_str() {
        Some(chosen) if !chosen.is_empty() => PathBuf::from(chosen),
        _ => base.join("data").join(usual),
    };
    // The key of a device is its serial number: only what is inside is read.
    let device = settings["devices"]
        .as_object()
        .and_then(|devices| devices.values().next());
    let active = |key: &str| Some(device?.get(key)?.as_str()?.to_owned());
    Found {
        mixer: read_folder(
            &folder("profile_directory", "profiles"),
            "goxlr",
            mixer_profile,
        ),
        mic: read_folder(
            &folder("mic_profile_directory", "mic-profiles"),
            "goxlrMicProfile",
            |raw| mic_profile(&String::from_utf8_lossy(raw)),
        ),
        active_mixer: active("profile"),
        active_mic: active("mic_profile"),
    }
}

/// Every profile of a folder by name; those not understood are left out.
fn read_folder(
    folder: &Path,
    extension: &str,
    understand: impl Fn(&[u8]) -> Result<Value, String>,
) -> Vec<(String, Value)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for path in entries.flatten().map(|e| e.path()) {
        let right = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension));
        let Some(name) = path.file_stem().filter(|_| right) else {
            continue;
        };
        let name = name.to_string_lossy().into_owned();
        match read_file(&path).and_then(|raw| understand(&raw)) {
            Ok(profile) => found.push((name, profile)),
            Err(e) => tracing::warn!(file = %name, error = %e, "GoXLR profile left out"),
        }
    }
    found.sort_by_key(|(name, _)| name.to_lowercase());
    found
}

pub(super) fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > FILE_LIMIT {
        return Err(too_big());
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

fn too_big() -> String {
    tr("il file è troppo grande", "the file is too big").to_owned()
}

fn damaged() -> String {
    tr("il file è rovinato", "the file is damaged").to_owned()
}

fn not_a_profile() -> String {
    tr("non è un profilo del GoXLR", "it is not a GoXLR profile").to_owned()
}

// ---- The zip ----

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    let two = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(two.try_into().ok()?).into())
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    let four = bytes.get(at..at.checked_add(4)?)?;
    usize::try_from(u32::from_le_bytes(four.try_into().ok()?)).ok()
}

/// A file of the zip as it is stored, with its compression method.
fn zip_entry<'a>(zip: &'a [u8], wanted: &str) -> Option<(usize, &'a [u8])> {
    const END: &[u8] = b"PK\x05\x06";
    const ENTRY: &[u8] = b"PK\x01\x02";
    const LOCAL: &[u8] = b"PK\x03\x04";
    // The end record is last, but for a comment of at most 65535 bytes.
    let tail = zip.len().saturating_sub(22 + 0xffff);
    let end = tail + zip[tail..].windows(4).rposition(|w| w == END)?;
    let count = u16_at(zip, end + 10)?;
    let mut at = u32_at(zip, end + 16)?;
    for _ in 0..count {
        if zip.get(at..at.checked_add(4)?)? != ENTRY {
            return None;
        }
        let name_length = u16_at(zip, at + 28)?;
        let name = zip.get(at + 46..at + 46 + name_length)?;
        if name == wanted.as_bytes() {
            let encrypted = u16_at(zip, at + 8)? & 1 == 1;
            let local = u32_at(zip, at + 42)?;
            if encrypted || zip.get(local..local.checked_add(4)?)? != LOCAL {
                return None;
            }
            let start = local + 30 + u16_at(zip, local + 26)? + u16_at(zip, local + 28)?;
            let data = zip.get(start..start.checked_add(u32_at(zip, at + 20)?)?)?;
            return Some((u16_at(zip, at + 10)?, data));
        }
        at += 46 + name_length + u16_at(zip, at + 30)? + u16_at(zip, at + 32)?;
    }
    None
}

pub(super) fn unzip(zip: &[u8], wanted: &str, limit: usize) -> Result<Vec<u8>, String> {
    use miniz_oxide::inflate::{TINFLStatus, decompress_to_vec_with_limit};
    let (method, data) = zip_entry(zip, wanted).ok_or_else(not_a_profile)?;
    match method {
        0 if data.len() > limit => Err(too_big()),
        0 => Ok(data.to_vec()),
        8 => decompress_to_vec_with_limit(data, limit).map_err(|e| match e.status {
            TINFLStatus::HasMoreOutput => too_big(),
            _ => damaged(),
        }),
        _ => Err(tr!(
            "compressione {method} non prevista",
            "compression {method} not supported"
        )),
    }
}

// ---- The XML ----

struct Element {
    name: String,
    attributes: Vec<(String, String)>,
}

impl Element {
    fn get(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The whole part of a number written as such or with decimals.
    fn number(&self, name: &str) -> Option<i64> {
        let number: f64 = self.get(name)?.trim().parse().ok()?;
        number.is_finite().then_some(number as i64)
    }

    fn within(&self, name: &str, range: RangeInclusive<i64>) -> Option<Value> {
        self.number(name)
            .filter(|n| range.contains(n))
            .map(|n| json!(n))
    }

    fn on(&self, name: &str) -> Option<bool> {
        self.number(name).map(|n| n != 0)
    }

    /// `AARRGGBB` as `RRGGBB`. A colour never chosen is `0` or empty.
    fn colour(&self, name: &str) -> Option<Value> {
        let text = self.get(name)?.trim();
        if text.is_empty() || text == "0" {
            return Some(json!("000000"));
        }
        let hex = text.len() == 8 && text.bytes().all(|b| b.is_ascii_hexdigit());
        hex.then(|| json!(text[2..].to_ascii_uppercase()))
    }
}

/// Every element with its attributes, in order and without the nesting,
/// which these files do not need. Texts between the tags are ignored.
fn elements(xml: &str) -> Result<Vec<Element>, String> {
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let closed_by = if rest.starts_with("<!--") {
            "-->"
        } else if rest.starts_with("<![CDATA[") {
            "]]>"
        } else if rest.starts_with("<?") {
            "?>"
        } else if rest.starts_with("</") || rest.starts_with("<!") {
            ">"
        } else {
            let (element, after) = element(&rest[1..]).ok_or_else(damaged)?;
            found.push(element);
            rest = after;
            continue;
        };
        let end = rest.find(closed_by).ok_or_else(damaged)?;
        rest = &rest[end + closed_by.len()..];
    }
    Ok(found)
}

/// The element that begins here, after its `<`, and what follows its tag.
fn element(text: &str) -> Option<(Element, &str)> {
    let ends_name = |c: char| c.is_whitespace() || matches!(c, '=' | '/' | '>' | '<');
    let (name, mut rest) = text.split_at(text.find(ends_name)?);
    if name.is_empty() {
        return None;
    }
    let mut attributes = Vec::new();
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("/>").or_else(|| rest.strip_prefix('>')) {
            let name = name.to_owned();
            return Some((Element { name, attributes }, after));
        }
        let (key, after) = rest.split_at(rest.find(ends_name)?);
        if key.is_empty() {
            return None;
        }
        let value = after.trim_start().strip_prefix('=')?.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, after) = value[1..].split_once(quote)?;
        attributes.push((key.to_owned(), without_entities(value)));
        rest = after;
    }
}

/// The `;` of what may be an entity: none is longer.
fn entity_end(text: &str) -> Option<usize> {
    text.bytes().take(12).position(|b| b == b';')
}

/// `&amp;` and the like as the letters they stand for; unknown ones stay.
fn without_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let known = entity_end(rest).and_then(|end| {
            let letter = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                code => {
                    let code = code.strip_prefix('#')?;
                    let number = match code.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => code.parse(),
                    };
                    char::from_u32(number.ok()?)?
                }
            };
            Some((letter, end + 1))
        });
        let (letter, length) = known.unwrap_or(('&', 1));
        out.push(letter);
        rest = &rest[length..];
    }
    out + rest
}

// ---- What the attributes mean ----

/// Name in the settings, name in the profile, number on a fader.
const CHANNELS: [(&str, &str, Option<i64>); 11] = [
    ("Mic", "mic", Some(0)),
    ("Chat", "chat", Some(1)),
    ("Music", "music", Some(2)),
    ("Game", "game", Some(3)),
    ("Console", "console", Some(4)),
    ("LineIn", "lineIn", Some(5)),
    ("System", "system", Some(6)),
    ("Sample", "sample", Some(7)),
    ("Headphones", "headphone", Some(8)),
    ("LineOut", "lineOut", Some(9)),
    ("MicMonitor", "mic2headphoneSub", None),
];
const INPUTS: [(&str, &str); 8] = [
    ("Microphone", "mic"),
    ("Chat", "chat"),
    ("Music", "music"),
    ("Game", "game"),
    ("Console", "console"),
    ("LineIn", "lineIn"),
    ("System", "system"),
    ("Samples", "sample"),
];
/// In the order of the numbers of `monitoredOutput`.
const OUTPUTS: [(&str, &str); 6] = [
    ("Headphones", "HP"),
    ("BroadcastMix", "Stream"),
    ("LineOut", "LineOut"),
    ("ChatMic", "Chat"),
    ("Sampler", "Sampler"),
    ("StreamMix2", "VOD"),
];
/// What goes to the second stream in profiles older than it. Like the full
/// volume of the line out and the cough button to be held, this is what
/// GoXLR Utility takes when the file does not say.
const STREAM_2: [&str; 4] = ["mic", "game", "console", "sample"];
/// In the order of the numbers of `coughButtonMuteSourceSelection`.
const MUTES: [&str; 7] = [
    "All",
    "ToStream",
    "ToVoiceChat",
    "ToPhones",
    "ToLineOut",
    "ToStream2",
    "ToStreams",
];
/// In the order of the numbers of `animationMode`. The fifth, a ripple, is
/// only on the full-size GoXLR.
const ANIMATIONS: [&str; 6] = [
    "RetroRainbow",
    "RainbowDark",
    "RainbowBright",
    "Simple",
    "None",
    "None",
];
const WATERFALLS: [&str; 3] = ["Down", "Up", "Off"];
const MICS: [&str; 3] = ["Dynamic", "Condenser", "Jack"];

fn nth(names: &[&str], n: Option<i64>) -> Option<Value> {
    let name = names.get(usize::try_from(n?).ok()?)?;
    Some(json!(name))
}

/// Puts the value there, if there is one, making the objects on the way.
fn put(settings: &mut Value, at: &str, value: Option<Value>) {
    let Some(value) = value else { return };
    let mut place = settings;
    for key in at.split('/').skip(1) {
        if !place.is_object() {
            *place = Value::Object(Map::new());
        }
        place = &mut place[key];
    }
    *place = value;
}

fn put_colours(settings: &mut Value, at: &str, element: &Element, prefix: &str) {
    for (n, number) in ["one", "two"].iter().enumerate() {
        let colour = element.colour(&format!("{prefix}colour{n}"));
        put(settings, &format!("{at}/colours/colour_{number}"), colour);
    }
}

fn put_button(settings: &mut Value, button: &str, element: &Element, prefix: &str) {
    let at = format!("/lighting/buttons/{button}");
    put_colours(settings, &at, element, prefix);
    let off = match element.get(&format!("{prefix}offStyle")) {
        Some("DIMMED" | "") => Some(json!("Dimmed")),
        Some("COLOUR2") => Some(json!("Colour2")),
        Some("DIMMEDCOLOUR2") => Some(json!("DimmedColour2")),
        _ => None,
    };
    put(settings, &format!("{at}/off_style"), off);
}

/// Muted everywhere wins over muted where chosen.
fn mute_state(target: Option<bool>, all: Option<bool>) -> Option<Value> {
    if target.is_none() && all.is_none() {
        return None;
    }
    Some(json!(if all == Some(true) {
        "MutedToAll"
    } else if target == Some(true) {
        "MutedToX"
    } else {
        "Unmuted"
    }))
}

/// The part of the settings that a `.goxlr` file holds. What the file does
/// not say is not there, unless GoXLR Utility gives it a value other than
/// our default.
pub fn mixer_profile(bytes: &[u8]) -> Result<Value, String> {
    let xml = unzip(bytes, "profile.xml", XML_LIMIT)?;
    let elements = elements(&String::from_utf8_lossy(&xml))?;
    let find = |name: &str| elements.iter().find(|e| e.name == name);
    if find("ValueTreeRoot").is_none() {
        return Err(not_a_profile());
    }
    let mut settings = json!({});
    let s = &mut settings;

    if let Some(mixer) = find("mixerTree") {
        for (channel, name, _) in CHANNELS {
            let name = format!("{name}Level");
            let volume = match mixer.get(&name) {
                None if channel == "LineOut" => Some(json!(255)),
                _ => mixer.within(&name, 0..=255),
            };
            put(s, &format!("/levels/volumes/{channel}"), volume);
        }
        for (input, from) in INPUTS {
            for (output, to) in OUTPUTS {
                let name = format!("{from}To{to}");
                let on = match mixer.get(&name) {
                    None if to == "VOD" => Some(STREAM_2.contains(&from)),
                    _ => mixer.on(&name),
                };
                put(s, &format!("/router/{input}/{output}"), on.map(Value::Bool));
            }
        }
    }
    if let Some(monitor) = find("monitorTree") {
        let output = monitor.number("monitoredOutput");
        put(
            s,
            "/levels/output_monitor",
            nth(&OUTPUTS.map(|(o, _)| o), output),
        );
        // While something else is listened to, the row of the headphones
        // is a copy of that one, and their own is kept here.
        if output.is_some_and(|n| n != 0) {
            for (input, from) in INPUTS {
                let on = monitor.on(&format!("{from}ToHP"));
                put(
                    s,
                    &format!("/router/{input}/Headphones"),
                    on.map(Value::Bool),
                );
            }
        }
    }

    for (n, fader) in ["A", "B", "C", "D"].iter().enumerate() {
        let prefix = format!("FaderMeter{n}");
        if let Some(meter) = find(&prefix) {
            let number = meter.number(&format!("{prefix}listIndex"));
            let channel = CHANNELS
                .iter()
                .find(|(_, _, n)| n.is_some() && *n == number)
                .map(|(channel, ..)| json!(channel));
            put(s, &format!("/fader_status/{fader}/channel"), channel);
            let at = format!("/lighting/faders/{fader}");
            put_colours(s, &at, meter, &prefix);
            let style = match meter.get(&format!("{prefix}Display")) {
                Some("GRADIENT") => Some("Gradient"),
                Some("METER") => Some("Meter"),
                Some("GRADIENT_METER") => Some("GradientMeter"),
                // Old profiles do not say it, and mean this.
                Some("TWO COLOR") | None => Some("TwoColour"),
                Some(_) => None,
            };
            put(s, &format!("{at}/style"), style.map(|s| json!(s)));
        }
        let prefix = format!("mute{}", n + 1);
        if let Some(mute) = find(&prefix) {
            let target = match mute.get(&format!("{prefix}Function")) {
                Some("All" | "Mute All") => Some("All"),
                Some("Mute to Stream" | "Mute to Stream 1") => Some("ToStream"),
                Some("Mute to Voice Chat" | "Mute to Chat Mic") => Some("ToVoiceChat"),
                Some("Mute to Phones") => Some("ToPhones"),
                Some("Mute to Line Out") => Some("ToLineOut"),
                Some("Mute to Stream 2") => Some("ToStream2"),
                Some("Mute to Streams 1 + 2") => Some("ToStreams"),
                _ => None,
            };
            let at = format!("/fader_status/{fader}");
            put(s, &format!("{at}/mute_type"), target.map(|t| json!(t)));
            let state = mute_state(
                mute.on(&format!("{prefix}state")),
                mute.on(&format!("{prefix}blink")),
            );
            put(s, &format!("{at}/mute_state"), state);
            put_button(s, &format!("Fader{}Mute", n + 1), mute, &prefix);
        }
    }
    if let Some(cough) = find("muteChat") {
        let toggle = cough.on("coughButtonToggleSetting").unwrap_or(false);
        put(s, "/cough_button/is_toggle", Some(json!(toggle)));
        let target = nth(&MUTES, cough.number("coughButtonMuteSourceSelection"));
        put(s, "/cough_button/mute_type", target);
        let state = mute_state(cough.on("coughButtonIsOn"), cough.on("blink"));
        put(s, "/cough_button/state", state);
        put_button(s, "Cough", cough, "muteChat");
    }
    if let Some(bleep) = find("swear") {
        put_button(s, "Bleep", bleep, "swear");
    }
    for (light, name) in [("Accent", "logoX"), ("Global", "globalColour")] {
        if let Some(element) = find(name) {
            let colour = element.colour(&format!("{name}colour0"));
            put(s, &format!("/lighting/simple/{light}/colour_one"), colour);
        }
    }
    if let Some(animation) = find("animationTree") {
        let at = "/lighting/animation";
        let mode = nth(&ANIMATIONS, animation.number("animationMode"));
        put(s, &format!("{at}/mode"), mode);
        for name in ["mod1", "mod2"] {
            let value = animation.within(name, 0..=255);
            put(s, &format!("{at}/{name}"), value);
        }
        let waterfall = nth(&WATERFALLS, animation.number("mod3"));
        put(s, &format!("{at}/waterfall_direction"), waterfall);
    }
    Ok(settings)
}

/// The part of the settings that a `.goxlrMicProfile` file holds. What the
/// file does not say, or says out of the board's range, is not there.
pub fn mic_profile(xml: &str) -> Result<Value, String> {
    if xml.len() > XML_LIMIT {
        return Err(too_big());
    }
    let elements = elements(xml)?;
    let find = |name: &str| elements.iter().find(|e| e.name == name);
    if find("MicProfileTree").is_none() {
        return Err(not_a_profile());
    }
    let mut settings = json!({});
    let s = &mut settings;

    if let Some(dsp) = find("dspTreeMicProfile") {
        for (at, name, range) in [
            ("/levels/deess", "MIC_DEESS_AMOUNT", 0..=100),
            ("/levels/bleep", "BLEEP_LEVEL", -36..=0),
            // Misspelt in the files too.
            (
                "/mic_status/noise_gate/threshold",
                "MIC_GATE_THRESOLD",
                -59..=0,
            ),
            (
                "/mic_status/noise_gate/attenuation",
                "MIC_GATE_ATTEN",
                0..=100,
            ),
            ("/mic_status/noise_gate/attack", "MIC_GATE_ATTACK", 0..=45),
            ("/mic_status/noise_gate/release", "MIC_GATE_RELEASE", 0..=45),
            (
                "/mic_status/compressor/threshold",
                "MIC_COMP_THRESHOLD",
                -40..=0,
            ),
            ("/mic_status/compressor/ratio", "MIC_COMP_RATIO", 0..=14),
            ("/mic_status/compressor/attack", "MIC_COMP_ATTACK", 0..=19),
            ("/mic_status/compressor/release", "MIC_COMP_RELEASE", 0..=19),
            (
                "/mic_status/compressor/makeup_gain",
                "MIC_COMP_MAKEUPGAIN",
                -6..=24,
            ),
        ] {
            put(s, at, dsp.within(name, range));
        }
        let on = dsp.on("MIC_GATE_ENABLE").map(Value::Bool);
        put(s, "/mic_status/noise_gate/enabled", on);
        for (band, name, range) in [
            ("90Hz", "90HZ", 30.0..=90.0),
            ("250Hz", "250HZ", 100.0..=300.0),
            ("500Hz", "500HZ", 310.0..=800.0),
            ("1KHz", "1KHZ", 800.0..=2500.0),
            ("3KHz", "3KHZ", 2600.0..=5000.0),
            ("8KHz", "8KHZ", 5100.0..=18000.0),
        ] {
            let at = "/mic_status/equaliser_mini";
            let gain = dsp.within(&format!("MIC_MINI_EQ_{name}_GAIN"), -9..=9);
            put(s, &format!("{at}/gain/Equalizer{band}"), gain);
            let hertz = dsp
                .get(&format!("MIC_MINI_EQ_{name}_F"))
                .and_then(|f| f.trim().parse::<f64>().ok())
                .filter(|f| range.contains(f));
            let hertz = hertz.map(|f| json!(f));
            put(s, &format!("{at}/frequency/Equalizer{band}"), hertz);
        }
    }
    if let Some(setup) = find("setupTreeMicProfile") {
        let kind = nth(&MICS, setup.number("MIC_TYPE"));
        put(s, "/mic_status/mic_type", kind);
        for (kind, name) in MICS.iter().zip(["DYNAMIC", "CONDENSER", "TRS"]) {
            // Decibels in the upper half of the number.
            let gain = setup
                .number(&format!("{name}_MIC_GAIN"))
                .map(|n| n / 65536)
                .filter(|db| (0..=72).contains(db));
            let gain = gain.map(|db| json!(db));
            put(s, &format!("/mic_status/mic_gains/{kind}"), gain);
        }
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::super::settings;
    use super::*;

    const MIXER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- a <mixerTree micLevel="1"/> in a comment -->
<ValueTreeRoot version="2">
    <animationTree animationMode="1" mod1="12" mod2="40" mod3="2"/>
    <monitorTree monitoredOutput="3" gameToHP="8192" chatToHP="0"/>
    <mixerTree micLevel="200" mic2headphoneSubLevel="33" lineOutLevel="7" musicLevel="999"
        gameToHP="0" chatToHP="8192"
        gameToVOD='8192' sampleToChat="1" micToStream="0" mixerTreeoffStyle="DIMMED"/>
    <FaderMeter0 FaderMeter0listIndex="7" FaderMeter0colour0="ff0a0b0c" FaderMeter0colour1="0"
        FaderMeter0Display="GRADIENT_METER"/>
    <FaderMeter1 FaderMeter1listIndex="9" FaderMeter1colour0="blue"/>
    <mute1 mute1Function="Mute to Chat Mic" mute1state="1" mute1blink="0" mute1offStyle="COLOUR2"
        mute1colour0="FFFF0300"/>
    <mute2 mute2Function="All" mute2state="1" mute2blink="1" mute2offStyle=""/>
    <muteChat coughButtonToggleSetting="0" coughButtonMuteSourceSelection="5" coughButtonIsOn="1"
        blink="0" muteChatblink="1" muteChatcolour0="FF112233"/>
    <swear swearcolour1="FF445566" swearoffStyle="DIMMEDCOLOUR2"/>
    <logoX logoXcolour0="FFABCDEF"/><globalColour globalColourcolour0=""/>
</ValueTreeRoot>"#;

    /// A zip with a picture before the profile and a comment at the end.
    fn zip(xml: &[u8], deflate: bool) -> Vec<u8> {
        let packed = if deflate {
            miniz_oxide::deflate::compress_to_vec(xml, 6)
        } else {
            xml.to_vec()
        };
        let method = if deflate { 8u16 } else { 0 };
        let files = [
            ("scribble1.png", 0u16, b"PNG".to_vec(), 3),
            ("profile.xml", method, packed, xml.len()),
        ];
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (name, method, data, size) in &files {
            let offset = out.len() as u32;
            let mut sizes = vec![0; 8];
            sizes.extend((data.len() as u32).to_le_bytes());
            sizes.extend((*size as u32).to_le_bytes());
            sizes.extend((name.len() as u16).to_le_bytes());
            out.extend(b"PK\x03\x04\x14\0\0\0");
            out.extend(method.to_le_bytes());
            // The local header leaves the sizes for later, as writers do.
            out.extend([0; 16]);
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(2u16.to_le_bytes());
            out.extend(name.as_bytes());
            out.extend(b"xx");
            out.extend(data);
            list.extend(b"PK\x01\x02\x14\0\x14\0\0\0");
            list.extend(method.to_le_bytes());
            list.extend(&sizes);
            list.extend([0; 12]);
            list.extend(offset.to_le_bytes());
            list.extend(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend(&list);
        out.extend(b"PK\x05\x06\0\0\0\0\x02\0\x02\0");
        out.extend((list.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend(b"\x05\0hello");
        out
    }

    #[test]
    fn a_mixer_profile_becomes_settings() {
        let profile = mixer_profile(&zip(MIXER.as_bytes(), true)).unwrap();
        assert_eq!(
            profile,
            json!({
                "levels": {
                    "volumes": {"Mic": 200, "MicMonitor": 33, "LineOut": 7},
                    "output_monitor": "ChatMic",
                },
                "router": {
                    "Game": {"Headphones": true, "StreamMix2": true},
                    "Chat": {"Headphones": false, "StreamMix2": false},
                    "Samples": {"ChatMic": true, "StreamMix2": true},
                    "Microphone": {"BroadcastMix": false, "StreamMix2": true},
                    "Console": {"StreamMix2": true},
                    "Music": {"StreamMix2": false},
                    "LineIn": {"StreamMix2": false},
                    "System": {"StreamMix2": false},
                },
                "fader_status": {
                    "A": {
                        "channel": "Sample", "mute_type": "ToVoiceChat", "mute_state": "MutedToX",
                    },
                    "B": {"channel": "LineOut", "mute_type": "All", "mute_state": "MutedToAll"},
                },
                "cough_button": {
                    "is_toggle": false, "mute_type": "ToStream2", "state": "MutedToX",
                },
                "lighting": {
                    "animation": {
                        "mode": "RainbowDark", "mod1": 12, "mod2": 40,
                        "waterfall_direction": "Off",
                    },
                    "faders": {
                        "A": {
                            "style": "GradientMeter",
                            "colours": {"colour_one": "0A0B0C", "colour_two": "000000"},
                        },
                        "B": {"style": "TwoColour"},
                    },
                    "buttons": {
                        "Fader1Mute": {
                            "off_style": "Colour2", "colours": {"colour_one": "FF0300"},
                        },
                        "Fader2Mute": {"off_style": "Dimmed"},
                        "Cough": {"colours": {"colour_one": "112233"}},
                        "Bleep": {
                            "off_style": "DimmedColour2", "colours": {"colour_two": "445566"},
                        },
                    },
                    "simple": {
                        "Accent": {"colour_one": "ABCDEF"}, "Global": {"colour_one": "000000"},
                    },
                },
            })
        );
        assert_eq!(
            mixer_profile(&zip(MIXER.as_bytes(), false)),
            Ok(profile),
            "stored without compression"
        );
    }

    /// Every value goes where the settings have a place of the same kind.
    fn all_known(part: &Value, whole: &Value, at: &str) {
        match (part, whole) {
            (Value::Object(part), Value::Object(whole)) => {
                for (key, value) in part {
                    let at = format!("{at}/{key}");
                    let place = whole
                        .get(key)
                        .unwrap_or_else(|| panic!("{at} is not a setting"));
                    all_known(value, place, &at);
                }
            }
            _ => assert_eq!(
                std::mem::discriminant(part),
                std::mem::discriminant(whole),
                "{at}"
            ),
        }
    }

    #[test]
    fn the_profiles_fit_the_settings() {
        let mixer = mixer_profile(&zip(MIXER.as_bytes(), true)).unwrap();
        all_known(&mixer, &settings::default(), "");
        all_known(&mic_profile(MIC).unwrap(), &settings::default(), "");
    }

    #[test]
    fn a_ripple_is_no_animation_and_headphones_keep_their_row() {
        let xml = r#"<ValueTreeRoot><animationTree animationMode="4"/>
            <monitorTree monitoredOutput="0" gameToHP="0"/><mixerTree gameToHP="1"/></ValueTreeRoot>"#;
        let profile = mixer_profile(&zip(xml.as_bytes(), true)).unwrap();
        assert_eq!(profile["lighting"]["animation"]["mode"], "None");
        assert_eq!(profile["levels"]["output_monitor"], "Headphones");
        assert_eq!(profile["router"]["Game"]["Headphones"], true);
    }

    #[test]
    fn old_profiles_mean_what_the_utility_takes() {
        let xml =
            r#"<ValueTreeRoot><mixerTree micLevel="9"/><muteChat/><FaderMeter2/></ValueTreeRoot>"#;
        let profile = mixer_profile(&zip(xml.as_bytes(), true)).unwrap();
        assert_eq!(
            profile["levels"]["volumes"],
            json!({"Mic": 9, "LineOut": 255})
        );
        assert_eq!(profile["cough_button"], json!({"is_toggle": false}));
        assert_eq!(profile["lighting"]["faders"]["C"]["style"], "TwoColour");
        assert_eq!(profile["router"]["Console"]["StreamMix2"], true);
        assert_eq!(profile["router"]["Music"]["StreamMix2"], false);
    }

    const MIC: &str = "\u{feff}<?xml version=\"1.0\"?><MicProfileTree>
        <dspTreeMicProfile MIC_DEESS_AMOUNT=\"12.7\" BLEEP_LEVEL=\"-18.5\" MIC_EQ_31.5HZ_F=\"31.5\"
            MIC_MINI_EQ_90HZ_F=\"62.5\" MIC_MINI_EQ_90HZ_GAIN=\"-3\" MIC_MINI_EQ_8KHZ_F=\"99999\"
            MIC_GATE_THRESOLD=\"-42\" MIC_GATE_ENABLE=\"1\" MIC_GATE_ATTACK=\"200\"
            MIC_COMP_RATIO=\"8\" MIC_COMP_MAKEUPGAIN=\"nan\"/>
        <setupTreeMicProfile MIC_TYPE=\"2\" DYNAMIC_MIC_GAIN=\"3801088\" TRS_MIC_GAIN=\"1966080\"/>
        </MicProfileTree>";

    #[test]
    fn a_microphone_profile_becomes_settings() {
        assert_eq!(
            mic_profile(MIC).unwrap(),
            json!({
                "levels": {"deess": 12, "bleep": -18},
                "mic_status": {
                    "mic_type": "Jack",
                    "mic_gains": {"Dynamic": 58, "Jack": 30},
                    "equaliser_mini": {
                        "gain": {"Equalizer90Hz": -3}, "frequency": {"Equalizer90Hz": 62.5},
                    },
                    "noise_gate": {"enabled": true, "threshold": -42},
                    "compressor": {"ratio": 8},
                },
            })
        );
    }

    #[test]
    fn attributes_are_read_as_xml_wants() {
        let read = elements("<a x = '1 > 0'\r\n\ty=\"&lt;&#65;&#x42;&amp;amp; & &no;\"><b/>t</a>");
        let read = read.unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].get("x"), Some("1 > 0"));
        assert_eq!(read[0].get("y"), Some("<AB&amp; & &no;"));
        assert_eq!(read[1].name, "b");
        for wrong in [
            "<",
            "<a",
            "<a x",
            "<a x=1/>",
            "<a x=\"1/>",
            "<!-- a",
            "< a/>",
        ] {
            assert!(elements(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn damaged_files_are_refused_without_a_crash() {
        assert!(mic_profile("<Other/>").is_err());
        assert!(mixer_profile(b"").is_err());
        assert!(mixer_profile(b"not a zip at all, but long enough").is_err());
        assert!(mixer_profile(&zip(b"<Other/>", true)).is_err());
        let whole = zip(MIXER.as_bytes(), true);
        for end in 0..whole.len() {
            let _ = mixer_profile(&whole[..end]);
        }
        for at in 0..whole.len() {
            let mut wrong = whole.clone();
            wrong[at] ^= 0xff;
            let _ = mixer_profile(&wrong);
        }
        let bomb = zip(&vec![b' '; XML_LIMIT + 1], true);
        assert_eq!(mixer_profile(&bomb), Err(too_big()));
    }

    #[test]
    fn the_folders_and_the_active_profiles_are_found() {
        let base = std::env::temp_dir().join(format!("goxlr-import-{}", std::process::id()));
        assert!(find_in(&base).mixer.is_empty(), "never used");
        let profiles = base.join("data").join("profiles");
        let elsewhere = base.join("elsewhere");
        for folder in [&profiles, &elsewhere, &base.join("config")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let good = zip(MIXER.as_bytes(), true);
        std::fs::write(profiles.join("second.goxlr"), &good).unwrap();
        std::fs::write(profiles.join("First.goxlr"), &good).unwrap();
        std::fs::write(profiles.join("broken.goxlr"), b"PK").unwrap();
        std::fs::write(profiles.join("notes.txt"), b"x").unwrap();
        std::fs::write(elsewhere.join("Desk.goxlrMicProfile"), MIC).unwrap();
        let settings = json!({
            "profile_directory": null, "mic_profile_directory": elsewhere,
            "devices": {"S0": {"profile": "second", "mic_profile": "Desk"}},
        });
        std::fs::write(
            base.join("config").join("settings.json"),
            settings.to_string(),
        )
        .unwrap();
        let found = find_in(&base);
        std::fs::remove_dir_all(&base).unwrap();
        let names = |list: &[(String, Value)]| -> Vec<String> {
            list.iter().map(|(name, _)| name.clone()).collect()
        };
        assert_eq!(names(&found.mixer), ["First", "second"]);
        assert_eq!(names(&found.mic), ["Desk"]);
        assert_eq!(found.active_mixer.as_deref(), Some("second"));
        assert_eq!(found.active_mic.as_deref(), Some("Desk"));
    }

    fn differences(a: &Value, b: &Value, at: &str) {
        match (a, b) {
            (Value::Object(a), Value::Object(b)) => {
                for (key, value) in a {
                    differences(value, &b[key], &format!("{at}/{key}"));
                }
            }
            _ if a == b || (a.is_number() && a.as_f64() == b.as_f64()) => {}
            _ => println!("  {at}: {a} -> {b}"),
        }
    }

    /// Copies of real profiles, in the folder `GOXLR_PROFILES`; optionally
    /// what two of them give against the settings in `GOXLR_COMPARE`
    /// (`mixer|mic|file`).
    #[test]
    #[ignore = "needs copies of real profiles"]
    fn real_profiles_are_read() {
        let base = PathBuf::from(std::env::var_os("GOXLR_PROFILES").unwrap());
        let count = |folder: &str| std::fs::read_dir(base.join(folder)).unwrap().count();
        let mixer = read_folder(&base.join("profiles"), "goxlr", mixer_profile);
        let mic = read_folder(&base.join("mic-profiles"), "goxlrMicProfile", |raw| {
            mic_profile(&String::from_utf8_lossy(raw))
        });
        for (name, profile) in mixer.iter().chain(&mic) {
            println!("{name}: {profile}");
            all_known(profile, &settings::default(), "");
            println!(" left at the default:");
            missing(&settings::default(), profile, "");
        }
        assert_eq!(mixer.len(), count("profiles"));
        assert_eq!(mic.len(), count("mic-profiles"));
        let Ok(compare) = std::env::var("GOXLR_COMPARE") else {
            return;
        };
        let mut parts = compare.splitn(3, '|');
        let mut next = || parts.next().unwrap();
        for list in [&mixer, &mic] {
            let wanted = next();
            let (name, profile) = list.iter().find(|(name, _)| name == wanted).unwrap();
            println!("{name} against the file:");
            let file = compare.rsplit('|').next().unwrap();
            let own = settings::load(Path::new(file)).unwrap();
            differences(profile, &own, "");
        }
    }

    fn missing(whole: &Value, part: &Value, at: &str) {
        let Value::Object(whole) = whole else { return };
        for (key, value) in whole {
            match part.get(key) {
                Some(p) => missing(value, p, &format!("{at}/{key}")),
                None => println!("  {at}/{key}"),
            }
        }
    }
}
