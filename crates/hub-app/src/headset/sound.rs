//! The headset among the audio devices of Windows: with the receiver
//! plugged in or linked over Bluetooth it is there with its name, and its
//! volumes are those Windows shows.

use super::{Level, Link, Side};
use std::ffi::c_void;
use std::time::Duration;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AudioSessionStateActive, DEVICE_STATE_ACTIVE,
    EDataFlow, ERole, IAudioCaptureClient, IAudioClient, IAudioRenderClient, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eCapture, eCommunications,
    eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, Result};

/// In the name of the headset, whatever the link.
pub const NAME: &str = "G435";

/// PKEY_DeviceInterface_FriendlyName: the device without the endpoint.
const DEVICE_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822),
    pid: 2,
};
/// PKEY_Device_EnumeratorName: the bus it is on.
const BUS: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 24,
};

/// Louder than this somebody hears it: a line passed on to the headset
/// always has a little noise.
const NOISE: f32 = 0.002;

/// What Windows calls the default device is three, one for each use.
const ROLES: [ERole; 3] = [eConsole, eMultimedia, eCommunications];

/// The object that sets the default devices. Windows has no documented
/// call for it: this one is what its own sound settings use, the same since
/// Windows 7.
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
/// Place of `SetDefaultEndpoint` among its functions, the three of every
/// COM object included.
const SET_DEFAULT: usize = 13;

/// Samples a second of what is recorded and played, one channel: Windows
/// converts to and from what the device wants.
pub const RATE: u32 = 48_000;

pub struct Sound(IMMDeviceEnumerator);

struct End {
    id: String,
    device: IMMDevice,
    volume: IAudioEndpointVolume,
}

/// The headset, on one link.
pub struct Found {
    pub link: Link,
    /// More than one on Bluetooth, in some versions of Windows: music and
    /// calls.
    speakers: Vec<End>,
    microphone: Vec<End>,
}

/// A default device the headset took the place of.
#[derive(Debug, Clone, PartialEq)]
pub struct Before {
    flow: EDataFlow,
    role: ERole,
    id: String,
}

fn id_of(device: &IMMDevice) -> Result<String> {
    // SAFETY: a live COM object, on the thread that made it; the text is
    // ours to free, once copied.
    unsafe {
        let text = device.GetId()?;
        let id = text.to_string();
        CoTaskMemFree(Some(text.0 as *const c_void));
        Ok(id?)
    }
}

fn set_default(id: &str, role: ERole) -> Result<()> {
    type SetDefault = unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;
    let id = HSTRING::from(id);
    // SAFETY: the object answers to the interface asked for, whose function
    // at that place takes a device id and a role. `held` keeps it alive
    // through the call and releases it.
    unsafe {
        let policy: IUnknown = CoCreateInstance(&POLICY, None, CLSCTX_ALL)?;
        let mut raw = std::ptr::null_mut();
        policy.query(&POLICY_CONFIG, &mut raw).ok()?;
        let held = IUnknown::from_raw(raw);
        let table = *held.as_raw().cast::<*const *const c_void>();
        let set = std::mem::transmute::<*const c_void, SetDefault>(*table.add(SET_DEFAULT));
        set(held.as_raw(), PCWSTR(id.as_ptr()), role).ok()
    }
}

fn link(bus: &str) -> Link {
    if bus.to_ascii_uppercase().starts_with("BTH") {
        Link::Bluetooth
    } else {
        Link::Receiver
    }
}

impl Sound {
    /// For the calling thread, which keeps it.
    pub fn new() -> Result<Self> {
        // SAFETY: plain call; the thread is the app's own and has no other COM use.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        // SAFETY: COM is initialised on this thread.
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map(Self)
    }

    fn devices(&self, flow: EDataFlow) -> Result<Vec<(Link, IMMDevice)>> {
        let mut out = Vec::new();
        // SAFETY: calls on live COM objects, on the thread that made them.
        unsafe {
            let all = self.0.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            for i in 0..all.GetCount()? {
                let device = all.Item(i)?;
                let store = device.OpenPropertyStore(STGM_READ)?;
                if store.GetValue(&DEVICE_NAME)?.to_string().contains(NAME) {
                    let bus = store.GetValue(&BUS)?.to_string();
                    out.push((link(&bus), device));
                }
            }
        }
        Ok(out)
    }

    /// Nothing is heard from the headset, and nobody listens to its
    /// microphone.
    pub fn quiet(&self) -> Result<bool> {
        for (_, device) in self.devices(eRender)? {
            // SAFETY: calls on live COM objects, on the thread that made them.
            let peak = unsafe {
                device
                    .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)?
                    .GetPeakValue()?
            };
            if peak > NOISE {
                return Ok(false);
            }
        }
        for (_, device) in self.devices(eCapture)? {
            // SAFETY: as above.
            unsafe {
                let sessions = device
                    .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?
                    .GetSessionEnumerator()?;
                for i in 0..sessions.GetCount()? {
                    if sessions.GetSession(i)?.GetState()? == AudioSessionStateActive {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }

    pub fn find(&self) -> Result<Option<Found>> {
        let speakers = self.devices(eRender)?;
        // The receiver is there even with the headset off; Bluetooth only
        // while linked, and then the headset is on it.
        let Some(link) = speakers
            .iter()
            .map(|(link, _)| *link)
            .max_by_key(|link| *link == Link::Bluetooth)
        else {
            return Ok(None);
        };
        let ends = |devices: Vec<(Link, IMMDevice)>| -> Result<Vec<End>> {
            let ours = devices.into_iter().filter(|(l, _)| *l == link);
            ours.map(|(_, device)| {
                Ok(End {
                    id: id_of(&device)?,
                    // SAFETY: as above.
                    volume: unsafe { device.Activate(CLSCTX_ALL, None) }?,
                    device,
                })
            })
            .collect()
        };
        Ok(Some(Found {
            link,
            speakers: ends(speakers)?,
            microphone: ends(self.devices(eCapture)?)?,
        }))
    }

    /// `None`: there is none.
    fn default(&self, flow: EDataFlow, role: ERole) -> Option<String> {
        // SAFETY: as above.
        let device = unsafe { self.0.GetDefaultAudioEndpoint(flow, role) }.ok()?;
        id_of(&device).ok()
    }

    /// The default devices that are not the headset, and the one of the
    /// headset for each.
    fn others<'a>(&self, found: &'a Found) -> Vec<(Before, &'a str)> {
        let mut out = Vec::new();
        for (flow, ends) in [(eRender, &found.speakers), (eCapture, &found.microphone)] {
            let Some(ours) = ends.first() else { continue };
            for role in ROLES {
                let id = self.default(flow, role).unwrap_or_default();
                if !ends.iter().any(|e| e.id == id) {
                    out.push((Before { flow, role, id }, ours.id.as_str()));
                }
            }
        }
        out
    }

    /// Windows plays to the headset and listens to it, for every use.
    pub fn in_use(&self, found: &Found) -> bool {
        self.others(found).is_empty()
    }

    /// Makes it so; what was there before, to go back.
    pub fn use_headset(&self, found: &Found) -> Result<Vec<Before>> {
        let mut before = Vec::new();
        for (other, ours) in self.others(found) {
            if let Err(e) = set_default(ours, other.role) {
                // All or nothing.
                let _ = self.go_back(found, &before);
                return Err(e);
            }
            before.push(other);
        }
        Ok(before)
    }

    /// Only where the headset still is: what the user chose since stays.
    pub fn go_back(&self, found: &Found, before: &[Before]) -> Result<()> {
        let others = self.others(found);
        let mut done = Ok(());
        for b in before.iter().filter(|b| !b.id.is_empty()) {
            let changed = |o: &(Before, &str)| o.0.flow == b.flow && o.0.role == b.role;
            if !others.iter().any(changed) {
                done = done.and(set_default(&b.id, b.role));
            }
        }
        done
    }
}

fn open(device: &IMMDevice) -> Result<IAudioClient> {
    const FLOAT: u16 = 3;
    const BYTES: u16 = 4;
    /// 200 ms, in units of 100 ns.
    const BUFFER: i64 = 2_000_000;
    let format = WAVEFORMATEX {
        wFormatTag: FLOAT,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * u32::from(BYTES),
        nBlockAlign: BYTES,
        wBitsPerSample: BYTES * 8,
        cbSize: 0,
    };
    let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    // SAFETY: a live COM object, on the thread that made it; the format
    // outlives the call.
    unsafe {
        let client = device.Activate::<IAudioClient>(CLSCTX_ALL, None)?;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &format, None)?;
        Ok(client)
    }
}

const TICK: Duration = Duration::from_millis(30);

/// Records until `heard`, given the loudest sample of the last moment
/// (0..1), says to stop.
pub fn record(device: &IMMDevice, mut heard: impl FnMut(f32) -> bool) -> Result<Vec<f32>> {
    let client = open(device)?;
    let mut out = Vec::new();
    // SAFETY: calls on live COM objects, on this thread; each buffer is read
    // for the frames it was said to have, one float each, before it is given
    // back.
    unsafe {
        let capture = client.GetService::<IAudioCaptureClient>()?;
        client.Start()?;
        loop {
            std::thread::sleep(TICK);
            let from = out.len();
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if !data.is_null() {
                    let samples = std::slice::from_raw_parts(data.cast::<f32>(), frames as usize);
                    out.extend_from_slice(samples);
                }
                capture.ReleaseBuffer(frames)?;
            }
            let peak = out[from..].iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            if !heard(peak) {
                break;
            }
        }
        client.Stop()?;
    }
    Ok(out)
}

/// Plays it all, unless `going`, given how much is done (0..1), says to
/// stop.
pub fn play(device: &IMMDevice, sound: &[f32], mut going: impl FnMut(f32) -> bool) -> Result<()> {
    let client = open(device)?;
    // SAFETY: as above; never more frames are written than were asked for.
    unsafe {
        let render = client.GetService::<IAudioRenderClient>()?;
        let size = client.GetBufferSize()?;
        let (mut next, mut started) = (0, false);
        loop {
            let waiting = client.GetCurrentPadding()?;
            let left = sound.len() - next;
            let frames = left.min(size.saturating_sub(waiting) as usize);
            if frames > 0 {
                let data = render.GetBuffer(frames as u32)?.cast::<f32>();
                std::ptr::copy_nonoverlapping(sound[next..].as_ptr(), data, frames);
                render.ReleaseBuffer(frames as u32, 0)?;
                next += frames;
            }
            if !started {
                client.Start()?;
                started = true;
            }
            let heard = next.saturating_sub(waiting as usize);
            let over = left == 0 && waiting == 0;
            if over || !going(heard as f32 / sound.len().max(1) as f32) {
                break;
            }
            std::thread::sleep(TICK);
        }
        client.Stop()
    }
}

impl Found {
    pub fn device(&self, side: Side) -> Option<&IMMDevice> {
        Some(&self.side(side).first()?.device)
    }

    fn side(&self, side: Side) -> &[End] {
        match side {
            Side::Speakers => &self.speakers,
            Side::Microphone => &self.microphone,
        }
    }

    /// `None` when the link has no such side.
    pub fn level(&self, side: Side) -> Option<Level> {
        let volume = &self.side(side).first()?.volume;
        // SAFETY: calls on a live COM object, on the thread that made it.
        let (level, muted) = unsafe {
            (
                volume.GetMasterVolumeLevelScalar().ok()?,
                volume.GetMute().ok()?.as_bool(),
            )
        };
        Some(Level {
            percent: (level * 100.0).round().clamp(0.0, 100.0) as u8,
            muted,
        })
    }

    /// Changes only what is different, so the volume is not touched to mute.
    pub fn set(&self, side: Side, level: Level) -> Result<()> {
        let now = self.level(side);
        for End { volume, .. } in self.side(side) {
            // SAFETY: as above; no event context is given.
            unsafe {
                if now.is_none_or(|n| n.percent != level.percent) {
                    let scalar = f32::from(level.percent.min(100)) / 100.0;
                    volume.SetMasterVolumeLevelScalar(scalar, std::ptr::null())?;
                }
                if now.is_none_or(|n| n.muted != level.muted) {
                    volume.SetMute(level.muted, std::ptr::null())?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bus_tells_the_link() {
        assert_eq!(link("USB"), Link::Receiver);
        for bus in ["BTHENUM", "BthHFEnum", "BTHLEDevice"] {
            assert_eq!(link(bus), Link::Bluetooth);
        }
    }

    /// Sets every default device to what it already is: nothing changes,
    /// and Windows must accept it.
    #[test]
    #[ignore = "needs a G435; sets the default devices to themselves"]
    fn real_defaults_accepted() {
        let sound = Sound::new().unwrap();
        let found = sound.find().unwrap().expect("no G435");
        let now = || [eRender, eCapture].map(|flow| ROLES.map(|role| sound.default(flow, role)));
        let before = now();
        println!("in use: {}", sound.in_use(&found));
        for ids in &before {
            for (id, role) in ids.iter().zip(ROLES) {
                set_default(id.as_ref().expect("no default"), role).unwrap();
            }
        }
        assert_eq!(now(), before);
        assert!(set_default("nothing like this", eConsole).is_err());
        assert_eq!(now(), before);
    }

    /// A second of the microphone, of which only the loudness is told, and a
    /// tenth of a second of silence played.
    #[test]
    #[ignore = "needs a G435; listens to its microphone for a second"]
    fn real_microphone() {
        let sound = Sound::new().unwrap();
        let found = sound.find().unwrap().expect("no G435");
        let (mut ticks, mut loudest) = (0, 0.0_f32);
        let voice = record(found.device(Side::Microphone).unwrap(), |peak| {
            ticks += 1;
            loudest = loudest.max(peak);
            ticks < 34
        })
        .unwrap();
        println!("{} samples, loudest {loudest}", voice.len());
        assert!(voice.len() > RATE as usize / 2);
        let mut last = 0.0;
        let quiet = vec![0.0; RATE as usize / 10];
        play(found.device(Side::Speakers).unwrap(), &quiet, |done| {
            last = done;
            true
        })
        .unwrap();
        assert!(last > 0.0);
    }

    /// Moves the microphone's volume by two steps and back.
    #[test]
    #[ignore = "needs a G435; moves its microphone volume by 2 % and back"]
    fn real_device_volumes() {
        let sound = Sound::new().unwrap();
        let found = sound.find().unwrap().expect("no G435");
        println!("{:?} quiet: {:?}", found.link, sound.quiet());
        for side in [Side::Speakers, Side::Microphone] {
            println!("{side:?} {:?}", found.level(side));
        }
        let before = found.level(Side::Microphone).expect("no microphone");
        let percent = if before.percent >= 2 {
            before.percent - 2
        } else {
            before.percent + 2
        };
        let other = Level { percent, ..before };
        found.set(Side::Microphone, other).unwrap();
        let moved = sound.find().unwrap().unwrap().level(Side::Microphone);
        found.set(Side::Microphone, before).unwrap();
        println!("moved to {moved:?}");
        assert_eq!(moved, Some(other));
        assert_eq!(found.level(Side::Microphone), Some(before));
    }
}
