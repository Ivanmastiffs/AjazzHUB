//! The sounds of the keys, played by Windows, and the music other programs
//! are playing: its cover, whether it plays, shuffles, repeats.

use super::model::{Alarm, Fade, PlayMode, Sound};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::Uri;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::Core::MediaSource;
use windows::Media::Devices::MediaDevice;
use windows::Media::MediaPlaybackAutoRepeatMode as RepeatMode;
use windows::Media::Playback::{MediaPlaybackState, MediaPlayer};
use windows::Storage::Streams::DataReader;
use windows::core::{HSTRING, Result};

pub const SOUNDS: [&str; 9] = [
    "mp3", "wav", "m4a", "aac", "flac", "ogg", "opus", "wma", "aiff",
];

/// The sounds playing, by the key that started them.
#[derive(Clone, Default)]
pub struct Players(Arc<Mutex<HashMap<u64, Vec<MediaPlayer>>>>);

/// The device a sound is played on, by name.
pub fn outputs() -> Result<Vec<String>> {
    let found = devices()?;
    Ok(found.into_iter().map(|(name, _)| name).collect())
}

fn devices() -> Result<Vec<(String, DeviceInformation)>> {
    let which = MediaDevice::GetAudioRenderSelector()?;
    let all = DeviceInformation::FindAllAsyncAqsFilter(&which)?.join()?;
    (all.into_iter())
        .map(|d| Ok((d.Name()?.to_string_lossy(), d)))
        .collect()
}

fn address(file: &Path) -> Result<Uri> {
    let mut out = String::from("file:///");
    for byte in file.to_string_lossy().replace('\\', "/").bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b':' | b'.' | b'-' | b'_' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    Uri::CreateUri(&HSTRING::from(out))
}

/// The file to play: `path`, or one by chance from the folder it is.
pub fn pick(path: &str) -> Option<PathBuf> {
    let path = Path::new(path.trim().trim_matches('"'));
    if !path.is_dir() {
        return path.is_file().then(|| path.to_owned());
    }
    let files: Vec<PathBuf> = (std::fs::read_dir(path).ok()?.flatten())
        .map(|f| f.path())
        .filter(|f| {
            let kind = f.extension().and_then(|e| e.to_str());
            kind.is_some_and(|k| SOUNDS.contains(&k.to_ascii_lowercase().as_str()))
        })
        .collect();
    files.get(chance(files.len())?).cloned()
}

/// One of `0..n`; `None` if there is none.
pub fn chance(n: usize) -> Option<usize> {
    use std::hash::{BuildHasher, Hasher};
    // Different at each call: enough for a game of chance.
    let random = std::collections::hash_map::RandomState::new();
    (n > 0).then(|| (random.build_hasher().finish() % n as u64) as usize)
}

pub fn alarm_file(alarm: Alarm, file: &str) -> Option<PathBuf> {
    let name = match alarm {
        Alarm::Bell => "Ring06.wav",
        Alarm::Chime => "chimes.wav",
        Alarm::Clock => "Alarm01.wav",
        Alarm::Ring => "Ring01.wav",
        Alarm::Custom => return pick(file),
        Alarm::None => return None,
    };
    let windows = std::env::var_os("SystemRoot")?;
    pick(
        &Path::new(&windows)
            .join("Media")
            .join(name)
            .to_string_lossy(),
    )
}

/// How loud (0..1) at `at` seconds of a sound of `whole`.
fn loudness(fade: Fade, len: f64, at: f64, whole: f64) -> f64 {
    if len <= 0.0 {
        return 1.0;
    }
    let rise = (at / len).clamp(0.0, 1.0);
    let fall = if whole > 0.0 {
        ((whole - at) / len).clamp(0.0, 1.0)
    } else {
        1.0
    };
    match fade {
        Fade::None => 1.0,
        Fade::In => rise,
        Fade::Out => fall,
        Fade::Both => rise.min(fall),
    }
}

impl Players {
    fn list(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Vec<MediaPlayer>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn stop(&self, id: u64) -> bool {
        let playing = self.list().remove(&id).unwrap_or_default();
        for player in &playing {
            let _ = player.Pause();
            let _ = player.Close();
        }
        !playing.is_empty()
    }

    pub fn stop_all(&self) {
        let all: Vec<u64> = self.list().keys().copied().collect();
        for id in all {
            self.stop(id);
        }
    }

    #[cfg(test)]
    fn is_playing(&self, id: u64) -> bool {
        self.list().contains_key(&id)
    }

    /// Plays a file until it ends, on this thread.
    pub fn play_file(&self, id: u64, file: &Path, volume: u8) -> Result<()> {
        let sound = Sound {
            volume: Some(volume),
            mode: PlayMode::Overlap,
            ..Sound::default()
        };
        self.run(id, &sound, file)
    }

    /// A press of the key `id`, whose sound it is. Returns once it is over.
    pub fn press(&self, id: u64, sound: &Sound) -> Result<()> {
        match sound.mode {
            PlayMode::Overlap => {}
            PlayMode::Restart => {
                self.stop(id);
            }
            PlayMode::StartStop | PlayMode::Loop => {
                if self.stop(id) {
                    return Ok(());
                }
            }
        }
        match pick(&sound.path) {
            Some(file) => self.run(id, sound, &file),
            None => Ok(()),
        }
    }

    fn run(&self, id: u64, sound: &Sound, file: &Path) -> Result<()> {
        let player = MediaPlayer::new()?;
        // Not on the panel of Windows with the music.
        player.CommandManager()?.SetIsEnabled(false)?;
        if !sound.device.is_empty() {
            let found = devices()?.into_iter().find(|(n, _)| *n == sound.device);
            if let Some((_, device)) = found {
                player.SetAudioDevice(&device)?;
            }
        }
        let full = f64::from(sound.volume.unwrap_or(50).min(100)) / 100.0;
        let len = f64::from(sound.fade_len);
        let whole = |p: &MediaPlayer| -> f64 {
            let length = p.PlaybackSession().and_then(|s| s.NaturalDuration());
            length.map_or(0.0, |t| t.Duration as f64 / 1e7)
        };
        let at = |p: &MediaPlayer| -> f64 {
            let position = p.PlaybackSession().and_then(|s| s.Position());
            position.map_or(0.0, |t| t.Duration as f64 / 1e7)
        };
        player.SetVolume(full * loudness(sound.fade, len, 0.0, 0.0))?;
        player.SetIsLoopingEnabled(sound.mode == PlayMode::Loop)?;
        player.SetSource(&MediaSource::CreateFromUri(&address(file)?)?)?;
        player.Play()?;
        self.list().entry(id).or_default().push(player.clone());
        let (mut started, mut waited) = (false, 0);
        loop {
            std::thread::sleep(Duration::from_millis(40));
            let mine = |list: &HashMap<u64, Vec<MediaPlayer>>| {
                list.get(&id).is_some_and(|l| l.contains(&player))
            };
            if !mine(&self.list()) {
                return Ok(());
            }
            let state = player.PlaybackSession()?.PlaybackState()?;
            started |= state == MediaPlaybackState::Playing;
            waited += 1;
            let over = started && state == MediaPlaybackState::Paused;
            // Ten seconds without a sound: Windows cannot play it.
            if over || (!started && waited > 250) {
                break;
            }
            if sound.fade != Fade::None {
                let level = loudness(sound.fade, len, at(&player), whole(&player));
                player.SetVolume(full * level)?;
            }
        }
        let mut list = self.list();
        if let Some(of_key) = list.get_mut(&id) {
            of_key.retain(|p| *p != player);
            if of_key.is_empty() {
                list.remove(&id);
            }
        }
        drop(list);
        player.Close()
    }
}

/// The music some program is playing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Music {
    pub playing: bool,
    pub shuffle: bool,
    pub repeat: bool,
    pub title: String,
}

fn session() -> Option<Session> {
    Sessions::RequestAsync()
        .ok()?
        .join()
        .ok()?
        .GetCurrentSession()
        .ok()
}

pub fn music() -> Option<Music> {
    let session = session()?;
    let info = session.GetPlaybackInfo().ok()?;
    let about = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let shuffle = info.IsShuffleActive().and_then(|v| v.Value());
    let repeat = info.AutoRepeatMode().and_then(|v| v.Value());
    let text = |t: Result<HSTRING>| t.map(|t| t.to_string_lossy()).unwrap_or_default();
    Some(Music {
        playing: info.PlaybackStatus() == Ok(Status::Playing),
        shuffle: shuffle.unwrap_or(false),
        repeat: repeat.is_ok_and(|r| r != RepeatMode::None),
        title: format!("{} – {}", text(about.Artist()), text(about.Title())),
    })
}

/// The picture of the album, as a file.
pub fn cover() -> Option<Vec<u8>> {
    const LIMIT: u64 = 8 << 20;
    let about = session()?.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let stream = about.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?.min(LIMIT) as u32;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let read = reader.LoadAsync(size).ok()?.join().ok()?;
    let mut bytes = vec![0; read as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    (!bytes.is_empty()).then_some(bytes)
}

pub fn toggle_shuffle() -> Option<()> {
    let session = session()?;
    let info = session.GetPlaybackInfo().ok()?;
    let on = info.IsShuffleActive().ok()?.Value().ok()?;
    session.TryChangeShuffleActiveAsync(!on).ok()?.join().ok()?;
    Some(())
}

pub fn toggle_repeat() -> Option<()> {
    let session = session()?;
    let info = session.GetPlaybackInfo().ok()?;
    let next = match info.AutoRepeatMode().ok()?.Value().ok()? {
        RepeatMode::None => RepeatMode::List,
        _ => RepeatMode::None,
    };
    session
        .TryChangeAutoRepeatModeAsync(next)
        .ok()?
        .join()
        .ok()?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_fade_at_their_ends() {
        assert_eq!(loudness(Fade::None, 2.0, 0.0, 9.0), 1.0);
        assert_eq!(loudness(Fade::In, 2.0, 1.0, 9.0), 0.5);
        assert_eq!(loudness(Fade::Out, 2.0, 1.0, 9.0), 1.0);
        assert_eq!(loudness(Fade::Out, 2.0, 8.0, 9.0), 0.5);
        assert_eq!(loudness(Fade::Both, 2.0, 0.0, 9.0), 0.0);
        // Not known yet how long it is.
        assert_eq!(loudness(Fade::Out, 2.0, 0.0, 0.0), 1.0);
        assert_eq!(loudness(Fade::Both, 0.0, 0.0, 9.0), 1.0);
    }

    #[test]
    fn chance_stays_inside() {
        assert_eq!(chance(0), None);
        assert!((0..100).all(|_| chance(3).unwrap() < 3));
    }

    #[test]
    #[ignore = "plays on the default device"]
    fn a_silent_sound_plays_to_its_end() {
        let file = std::env::temp_dir().join(format!("cygnus è {}.wav", std::process::id()));
        let data = 8000u32;
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + data).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&16000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data.to_le_bytes());
        wav.resize(wav.len() + data as usize, 0);
        std::fs::write(&file, wav).unwrap();
        let path = file.clone();
        std::thread::spawn(move || {
            super::super::pc::start_thread();
            let players = Players::default();
            players.play_file(1, &path, 0).unwrap();
            assert!(!players.is_playing(1));
        })
        .join()
        .unwrap();
        let _ = std::fs::remove_file(file);
    }
}
