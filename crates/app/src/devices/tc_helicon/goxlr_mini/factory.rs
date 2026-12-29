//! The profiles that come with the original GoXLR App, as it gives them.
//! The files are TC-Helicon's own, see `assets/tc-helicon/goxlr-mini/profiles`.

use super::import::{self, Found};
use super::profiles::Kind;
use serde_json::Value;

macro_rules! file {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../assets/tc-helicon/goxlr-mini/profiles/",
            $name
        ))
    };
}

const MIXER: [(&str, &[u8]); 5] = [
    ("Default", file!("Default.goxlr")),
    ("Default - Red", file!("Default - Red.goxlr")),
    ("Default - Teal Blue", file!("Default - Teal Blue.goxlr")),
    ("Default - Vaporwave", file!("Default - Vaporwave.goxlr")),
    ("Sleep", file!("Sleep.goxlr")),
];
const MIC: [(&str, &[u8]); 1] = [("DEFAULT", file!("DEFAULT.goxlrMicProfile"))];

fn files(kind: Kind) -> &'static [(&'static str, &'static [u8])] {
    match kind {
        Kind::Mixer => &MIXER,
        Kind::Mic => &MIC,
    }
}

/// The one to start from.
pub fn first(kind: Kind) -> &'static str {
    files(kind)[0].0
}

pub fn has(kind: Kind, name: &str) -> bool {
    files(kind)
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case(name))
}

/// The part of the settings that the profile holds.
pub fn profile(kind: Kind, name: &str) -> Option<Value> {
    let (_, raw) = files(kind)
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))?;
    let read = match kind {
        Kind::Mixer => import::mixer_profile(raw),
        Kind::Mic => import::mic_profile(&String::from_utf8_lossy(raw)),
    };
    read.inspect_err(|e| tracing::warn!(error = %e, "GoXLR factory profile unusable"))
        .ok()
}

pub fn all() -> Found {
    let read = |kind| {
        let names = files(kind).iter();
        names
            .filter_map(|(n, _)| Some(((*n).to_owned(), profile(kind, n)?)))
            .collect()
    };
    Found {
        mixer: read(Kind::Mixer),
        mic: read(Kind::Mic),
        ..Found::default()
    }
}

#[cfg(test)]
mod tests {
    use super::super::settings;
    use super::*;

    #[test]
    fn they_say_what_the_original_files_say() {
        let found = all();
        assert_eq!((found.mixer.len(), found.mic.len()), (MIXER.len(), 1));
        let of = |kind, name| settings::adopt(&profile(kind, name).unwrap());
        let get = |s: &Value, at: &str| s.pointer(at).unwrap().clone();

        let default = of(Kind::Mixer, "default");
        for (at, volume) in [("Mic", 202), ("Chat", 124), ("Music", 123), ("System", 126)] {
            assert_eq!(get(&default, &format!("/levels/volumes/{at}")), volume);
        }
        for (fader, channel) in [("A", "Mic"), ("B", "Music"), ("C", "Chat"), ("D", "System")] {
            let at = format!("/fader_status/{fader}/channel");
            assert_eq!(get(&default, &at), channel);
        }
        assert_eq!(get(&default, "/router/Chat/BroadcastMix"), false);
        assert_eq!(get(&default, "/router/Game/BroadcastMix"), true);

        let light = "/lighting/faders/A/colours";
        for (name, top, bottom) in [
            ("Default", "000000", "00FFFF"),
            ("Default - Red", "000000", "FF0000"),
            ("Default - Teal Blue", "000000", "00FFFF"),
            ("Default - Vaporwave", "00FFFF", "FF00C8"),
            ("Sleep", "000000", "000000"),
        ] {
            let s = of(Kind::Mixer, name);
            assert_eq!(get(&s, &format!("{light}/colour_one")), top, "{name}");
            assert_eq!(get(&s, &format!("{light}/colour_two")), bottom, "{name}");
        }

        let mic = of(Kind::Mic, "DEFAULT");
        assert_eq!(get(&mic, "/mic_status/mic_type"), "Dynamic", "no 48 V");
        assert_eq!(get(&mic, "/mic_status/mic_gains/Dynamic"), 30);
        assert_eq!(get(&mic, "/mic_status/noise_gate/threshold"), -59);
        assert_eq!(get(&mic, "/mic_status/compressor/ratio"), 9);
        assert_eq!(get(&mic, "/levels/bleep"), -10);
    }
}
