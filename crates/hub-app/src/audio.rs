//! The sound the PC is playing, as 18 band levels for the music effects
//! (roadmap phase 11).
//!
//! Capture: WASAPI loopback of the default output device, shared mode, the
//! mixer's own format (what the original app's "Music" effects listen to:
//! they react to whatever is playing, with no microphone).
//!
//! Analysis [hypothesis: the capture of the original app has the bars, not
//! the sound, so this mapping is ours]: the last 2048 samples (mono, Hann
//! window) through an FFT; 18 bands spaced logarithmically from 40 Hz to
//! 16 kHz, bass on the left like the app's bars; each band's peak in dB
//! against a reference that follows the loudest band and falls back slowly,
//! so quiet and loud music both fill the keyboard.

use hub_i18n::tr;
use hub_protocol::ops::effects::BANDS;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const FFT_LEN: usize = 2048;
const LOW_HZ: f32 = 40.0;
const HIGH_HZ: f32 = 16_000.0;
/// dB shown between an empty and a full bar.
const RANGE_DB: f32 = 36.0;
/// How far below full scale the reference may fall: quieter is silence.
const FLOOR_DB: f32 = -50.0;
/// Reference fall per analysed frame (about 3 dB/s at 19 frames/s).
const REFERENCE_FALL_DB: f32 = 0.15;

/// Turns sample windows into band levels 0..=1.
pub struct Analyzer {
    reference_db: f32,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self {
            reference_db: FLOOR_DB,
        }
    }
}

impl Analyzer {
    /// `samples`: the most recent mono samples (any length, the last
    /// [`FFT_LEN`] are used; fewer are padded with silence).
    pub fn levels(&mut self, samples: &[f32], rate: u32) -> [f32; BANDS] {
        let db = band_db(samples, rate);
        let loudest = db.iter().copied().fold(f32::MIN, f32::max);
        self.reference_db = loudest
            .max(self.reference_db - REFERENCE_FALL_DB)
            .max(FLOOR_DB);
        let bottom = self.reference_db - RANGE_DB;
        db.map(|d| ((d - bottom) / RANGE_DB).clamp(0.0, 1.0))
    }
}

/// Peak amplitude of each band, in dB full scale.
fn band_db(samples: &[f32], rate: u32) -> [f32; BANDS] {
    let mut re = vec![0.0f32; FFT_LEN];
    let mut im = vec![0.0f32; FFT_LEN];
    let take = samples.len().min(FFT_LEN);
    let src = &samples[samples.len() - take..];
    let mut window_sum = 0.0;
    for (i, slot) in re.iter_mut().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (FFT_LEN - 1) as f32).cos();
        window_sum += w;
        if let Some(s) = (i + take).checked_sub(FFT_LEN).map(|j| src[j]) {
            *slot = s * w;
        }
    }
    fft(&mut re, &mut im);
    let bin_hz = rate as f32 / FFT_LEN as f32;
    let amp = |k: usize| (re[k].hypot(im[k]) * 2.0 / window_sum).max(1e-9);
    std::array::from_fn(|b| {
        let (lo, hi) = band_edges(b);
        let first = ((lo / bin_hz).ceil() as usize).max(1);
        let last = ((hi / bin_hz).ceil() as usize).min(FFT_LEN / 2);
        let peak = if first < last {
            (first..last).map(amp).fold(0.0, f32::max)
        } else {
            amp(((lo * hi).sqrt() / bin_hz)
                .round()
                .clamp(1.0, (FFT_LEN / 2) as f32) as usize)
        };
        20.0 * peak.log10()
    })
}

/// Frequency range of band `b`, logarithmic from [`LOW_HZ`] to [`HIGH_HZ`].
fn band_edges(b: usize) -> (f32, f32) {
    let at = |i: usize| LOW_HZ * (HIGH_HZ / LOW_HZ).powf(i as f32 / BANDS as f32);
    (at(b), at(b + 1))
}

/// In-place radix-2 FFT; the length must be a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (wr, wi) = (c as f32, s as f32);
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// What the capture thread hands over.
#[derive(Default)]
pub(crate) struct Captured {
    /// The most recent mono samples, at most [`FFT_LEN`].
    samples: VecDeque<f32>,
    /// Packets with sound received so far.
    sound: u64,
}

/// Live capture of what the PC plays. Stops when dropped.
pub struct Loopback {
    shared: Arc<Mutex<Captured>>,
    /// [`Captured::sound`] at the last [`Loopback::playing`] call.
    heard: u64,
    rate: u32,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    analyzer: Analyzer,
}

impl Loopback {
    pub fn start() -> Result<Self, String> {
        let shared = Arc::new(Mutex::new(Captured::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = {
            let (shared, stop) = (shared.clone(), stop.clone());
            std::thread::Builder::new()
                .name("audio-loopback".into())
                .spawn(move || wasapi::run(&shared, &stop, &tx))
                .map_err(|e| e.to_string())?
        };
        let rate = rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| tr("l'audio non risponde", "audio is not responding").to_owned())??;
        tracing::info!(rate, "audio loopback started");
        Ok(Self {
            shared,
            heard: 0,
            rate,
            stop,
            thread: Some(thread),
            analyzer: Analyzer::default(),
        })
    }

    /// Band levels of the sound of the last ~43 ms.
    pub fn levels(&mut self) -> [f32; BANDS] {
        let samples: Vec<f32> = self
            .shared
            .lock()
            .map(|q| q.samples.iter().copied().collect())
            .unwrap_or_default();
        self.analyzer.levels(&samples, self.rate)
    }

    /// Whether sound came in since the last call. With nothing playing,
    /// Windows delivers no packets (or silent ones) and the samples above
    /// would stay those of the last sound.
    pub fn playing(&mut self) -> bool {
        let sound = self.shared.lock().map_or(self.heard, |q| q.sound);
        let heard = sound != self.heard;
        self.heard = sound;
        heard
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The few WASAPI interfaces needed, called through their vtables
/// (`windows-sys` has the functions and constants, not the COM interfaces).
#[allow(non_snake_case, clippy::upper_case_acronyms)]
mod wasapi {
    use super::*;
    use windows_sys::Win32::Media::Audio::{
        AUDCLNT_STREAMFLAGS_LOOPBACK, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
    };
    use windows_sys::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize,
    };
    use windows_sys::core::GUID;

    type HR = i32;
    type This = *mut c_void;

    const IID_IMMDEVICEENUMERATOR: GUID = GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
    const IID_IAUDIOCLIENT: GUID = GUID::from_u128(0x1cb9ad4c_dbfa_4c32_b178_c2f568a703b2);
    const IID_IAUDIOCAPTURECLIENT: GUID = GUID::from_u128(0xc8adbd64_e71e_48a0_a4de_185c395cd317);
    const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 2;
    const SHARED: i32 = 0;
    /// One second of buffer, in 100 ns units.
    const BUFFER_100NS: i64 = 10_000_000;

    #[repr(C)]
    struct Unknown {
        _query_interface: usize,
        _add_ref: usize,
        Release: unsafe extern "system" fn(This) -> u32,
    }
    #[repr(C)]
    struct EnumeratorVtbl {
        base: Unknown,
        _enum_audio_endpoints: usize,
        GetDefaultAudioEndpoint: unsafe extern "system" fn(This, i32, i32, *mut This) -> HR,
    }
    #[repr(C)]
    struct DeviceVtbl {
        base: Unknown,
        Activate: unsafe extern "system" fn(This, *const GUID, u32, *const c_void, *mut This) -> HR,
    }
    #[repr(C)]
    struct ClientVtbl {
        base: Unknown,
        Initialize: unsafe extern "system" fn(
            This,
            i32,
            u32,
            i64,
            i64,
            *const WAVEFORMATEX,
            *const GUID,
        ) -> HR,
        _get_buffer_size: usize,
        _get_stream_latency: usize,
        _get_current_padding: usize,
        _is_format_supported: usize,
        GetMixFormat: unsafe extern "system" fn(This, *mut *mut WAVEFORMATEX) -> HR,
        _get_device_period: usize,
        Start: unsafe extern "system" fn(This) -> HR,
        Stop: unsafe extern "system" fn(This) -> HR,
        _reset: usize,
        _set_event_handle: usize,
        GetService: unsafe extern "system" fn(This, *const GUID, *mut This) -> HR,
    }
    #[repr(C)]
    struct CaptureVtbl {
        base: Unknown,
        GetBuffer: unsafe extern "system" fn(
            This,
            *mut *mut u8,
            *mut u32,
            *mut u32,
            *mut u64,
            *mut u64,
        ) -> HR,
        ReleaseBuffer: unsafe extern "system" fn(This, u32) -> HR,
        GetNextPacketSize: unsafe extern "system" fn(This, *mut u32) -> HR,
    }

    /// An owned COM pointer, released on drop.
    struct Com(This);
    impl Com {
        /// # Safety
        /// `V` must be the vtable layout of the interface behind the pointer.
        unsafe fn vtbl<V>(&self) -> &V {
            unsafe { &**(self.0 as *const *const V) }
        }
    }
    impl Drop for Com {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { (self.vtbl::<Unknown>().Release)(self.0) };
            }
        }
    }

    fn ok(hr: HR, what: &str) -> Result<(), String> {
        if hr < 0 {
            Err(tr!(
                "{what}: errore 0x{:08X}",
                "{what}: error 0x{:08X}",
                hr as u32
            ))
        } else {
            Ok(())
        }
    }

    #[derive(Clone, Copy)]
    enum Sample {
        F32,
        I16,
        I32,
    }

    pub(super) fn run(
        shared: &Mutex<Captured>,
        stop: &AtomicBool,
        ready: &std::sync::mpsc::Sender<Result<u32, String>>,
    ) {
        let init = unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
        let result = (|| -> Result<(), String> {
            ok(init, tr("inizializzazione COM", "COM initialisation"))?;
            let (client, capture, format, channels) = unsafe { open()? };
            let _ = ready.send(Ok(format.0));
            unsafe {
                ok(
                    (client.vtbl::<ClientVtbl>().Start)(client.0),
                    tr("avvio cattura", "capture start"),
                )?
            };
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                unsafe { drain(&capture, format.1, channels, shared)? };
            }
            unsafe { (client.vtbl::<ClientVtbl>().Stop)(client.0) };
            Ok(())
        })();
        if let Err(e) = result {
            tracing::warn!(error = %e, "audio loopback");
            let _ = ready.send(Err(e));
        }
        if init >= 0 {
            unsafe { CoUninitialize() };
        }
    }

    /// Opens the loopback of the default output: client, capture service,
    /// (rate, sample type), channels.
    unsafe fn open() -> Result<(Com, Com, (u32, Sample), usize), String> {
        unsafe {
            let mut p: This = std::ptr::null_mut();
            ok(
                CoCreateInstance(
                    &MMDeviceEnumerator,
                    std::ptr::null_mut(),
                    CLSCTX_ALL,
                    &IID_IMMDEVICEENUMERATOR,
                    &mut p,
                ),
                tr("elenco dispositivi audio", "audio device list"),
            )?;
            let enumerator = Com(p);
            let mut p: This = std::ptr::null_mut();
            ok(
                (enumerator.vtbl::<EnumeratorVtbl>().GetDefaultAudioEndpoint)(
                    enumerator.0,
                    eRender,
                    eConsole,
                    &mut p,
                ),
                tr(
                    "nessuna uscita audio predefinita",
                    "no default audio output",
                ),
            )?;
            let device = Com(p);
            let mut p: This = std::ptr::null_mut();
            ok(
                (device.vtbl::<DeviceVtbl>().Activate)(
                    device.0,
                    &IID_IAUDIOCLIENT,
                    CLSCTX_ALL,
                    std::ptr::null(),
                    &mut p,
                ),
                tr("attivazione client audio", "audio client activation"),
            )?;
            let client = Com(p);
            let mut fmt: *mut WAVEFORMATEX = std::ptr::null_mut();
            ok(
                (client.vtbl::<ClientVtbl>().GetMixFormat)(client.0, &mut fmt),
                tr("formato audio", "audio format"),
            )?;
            let parsed = parse_format(fmt);
            let init = (client.vtbl::<ClientVtbl>().Initialize)(
                client.0,
                SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                BUFFER_100NS,
                0,
                fmt,
                std::ptr::null(),
            );
            CoTaskMemFree(fmt as *const c_void);
            let (rate, sample, channels) = parsed?;
            ok(init, tr("apertura loopback", "loopback opening"))?;
            let mut p: This = std::ptr::null_mut();
            ok(
                (client.vtbl::<ClientVtbl>().GetService)(
                    client.0,
                    &IID_IAUDIOCAPTURECLIENT,
                    &mut p,
                ),
                tr("servizio di cattura", "capture service"),
            )?;
            Ok((client, Com(p), (rate, sample), channels))
        }
    }

    unsafe fn parse_format(fmt: *const WAVEFORMATEX) -> Result<(u32, Sample, usize), String> {
        let f = unsafe { std::ptr::read_unaligned(fmt) };
        let (tag, bits) = (f.wFormatTag, f.wBitsPerSample);
        // WAVE_FORMAT_EXTENSIBLE: the real type is the first field of SubFormat.
        let kind = if tag == 0xFFFE {
            unsafe { std::ptr::read_unaligned((fmt as *const u8).add(24) as *const u32) }
        } else {
            u32::from(tag)
        };
        let sample = match (kind, bits) {
            (3, 32) => Sample::F32,
            (1, 16) => Sample::I16,
            (1, 32) => Sample::I32,
            _ => {
                return Err(tr!(
                    "formato audio non gestito ({kind}, {bits} bit)",
                    "unsupported audio format ({kind}, {bits} bit)"
                ));
            }
        };
        Ok((f.nSamplesPerSec, sample, usize::from(f.nChannels.max(1))))
    }

    /// Moves every captured packet into `shared`, as mono samples.
    unsafe fn drain(
        capture: &Com,
        sample: Sample,
        channels: usize,
        shared: &Mutex<Captured>,
    ) -> Result<(), String> {
        unsafe {
            let v = capture.vtbl::<CaptureVtbl>();
            loop {
                let mut next = 0u32;
                ok(
                    (v.GetNextPacketSize)(capture.0, &mut next),
                    tr("lettura audio", "audio read"),
                )?;
                if next == 0 {
                    return Ok(());
                }
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                ok(
                    (v.GetBuffer)(
                        capture.0,
                        &mut data,
                        &mut frames,
                        &mut flags,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    ),
                    tr("lettura audio", "audio read"),
                )?;
                let n = frames as usize;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT != 0 || data.is_null();
                if let Ok(mut q) = shared.lock() {
                    if !silent && n > 0 {
                        q.sound += 1;
                    }
                    for i in 0..n {
                        let mono = if silent {
                            0.0
                        } else {
                            (0..channels)
                                .map(|c| read(data, i * channels + c, sample))
                                .sum::<f32>()
                                / channels as f32
                        };
                        if q.samples.len() == FFT_LEN {
                            q.samples.pop_front();
                        }
                        q.samples.push_back(mono);
                    }
                }
                ok(
                    (v.ReleaseBuffer)(capture.0, frames),
                    tr("lettura audio", "audio read"),
                )?;
            }
        }
    }

    unsafe fn read(data: *const u8, index: usize, sample: Sample) -> f32 {
        unsafe {
            match sample {
                Sample::F32 => std::ptr::read_unaligned((data as *const f32).add(index)),
                Sample::I16 => {
                    f32::from(std::ptr::read_unaligned((data as *const i16).add(index))) / 32768.0
                }
                Sample::I32 => {
                    std::ptr::read_unaligned((data as *const i32).add(index)) as f32
                        / 2_147_483_648.0
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn sine(hz: f32, amp: f32) -> Vec<f32> {
        (0..FFT_LEN)
            .map(|i| amp * (2.0 * std::f32::consts::PI * hz * i as f32 / RATE as f32).sin())
            .collect()
    }

    #[test]
    fn fft_finds_a_tone_in_its_bin() {
        let n = 64;
        let mut re: Vec<f32> = (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * 5.0 * i as f32 / n as f32).cos())
            .collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        let mag: Vec<f32> = (0..n).map(|k| re[k].hypot(im[k])).collect();
        assert!((mag[5] - 32.0).abs() < 1e-3);
        assert!(
            mag.iter()
                .enumerate()
                .all(|(k, m)| k == 5 || k == 59 || *m < 1e-3)
        );
    }

    #[test]
    fn bands_cover_40_hz_to_16_khz_bass_first() {
        assert!((band_edges(0).0 - 40.0).abs() < 1e-3);
        assert!((band_edges(BANDS - 1).1 - 16_000.0).abs() < 1.0);
        assert!((1..BANDS).all(|b| band_edges(b).0 > band_edges(b - 1).0));
    }

    #[test]
    fn a_full_scale_tone_reads_about_0_db() {
        let db = band_db(&sine(1000.0, 1.0), RATE);
        let band = (0..BANDS)
            .find(|&b| (band_edges(b).0..band_edges(b).1).contains(&1000.0))
            .unwrap();
        assert!(db[band] > -2.0 && db[band] < 1.0, "{}", db[band]);
    }

    #[test]
    fn a_tone_fills_its_band_and_silence_shows_nothing() {
        let mut a = Analyzer::default();
        let levels = a.levels(&sine(100.0, 0.5), RATE);
        let band = (0..BANDS)
            .find(|&b| (band_edges(b).0..band_edges(b).1).contains(&100.0))
            .unwrap();
        assert_eq!(levels[band], 1.0);
        assert!(levels[BANDS - 1] < 0.2, "treble stays low");
        let mut quiet = Analyzer::default();
        assert!(
            quiet
                .levels(&[0.0; FFT_LEN], RATE)
                .iter()
                .all(|l| *l == 0.0)
        );
    }
}

#[cfg(test)]
mod live_tests {
    /// Opens the real loopback of the default output for half a second
    /// (reads only; run with `--ignored`).
    #[test]
    #[ignore = "uses the PC's audio device"]
    fn loopback_opens_and_reads() {
        let mut l = super::Loopback::start().expect("loopback");
        std::thread::sleep(std::time::Duration::from_millis(500));
        let levels = l.levels();
        eprintln!("rate {} levels {levels:?}", l.rate);
    }
}
