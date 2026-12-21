//! Hardware writes (roadmap phases 6–8): the only path from an [`Operation`] to a keyboard.
//!
//! Before anything is opened for writing, [`check`] requires:
//! 1. an AK820 Pro on the USB cable with the family B command channel
//!    (`0xFF13`, 65-byte feature reports), or through the 2.4 GHz receiver
//!    (`0xFF60`, 33-byte reports) for on-board lighting and clock only
//!    (phase 12); never a blocked device;
//! 2. the original AJAZZ app not running (two programs writing at once could
//!    interleave transactions);
//! 3. every command of the operation enabled in this phase ([`ENABLED_COMMANDS`]);
//! 4. commands that are not verified on hardware with consistent sources
//!    ([`catalog::Verification::sendable_by_default`]) explicitly opted in by the user;
//! 5. for the TFT display, the image collection (`0xFF68`, 4097-byte output reports).
//!
//! [`send`] then runs the transaction over [`HidTransport`] and returns the
//! transcript of every report exchanged.

use crate::registry::{Connection, DetectedDevice, Support};
use hub_hid::{FeatureChannel, FeatureError, HidInterface, ReportChannel, ReportError};
use hub_i18n::tr;
use hub_protocol::frame::PAYLOAD_LEN;
use hub_protocol::{Operation, Packet, ProtocolError, Timing, Transport, TransportError, TxRecord};
use hub_protocol::{catalog, dongle};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Usage page of the family B command collection.
pub const COMMAND_USAGE_PAGE: u16 = 0xFF13;
/// Feature report length of that collection, report ID included.
pub const COMMAND_REPORT_LEN: u16 = 65;
/// Usage page of the TFT image collection.
pub const TFT_USAGE_PAGE: u16 = 0xFF68;
/// Output report length of that collection (report ID + 4096-byte chunk).
pub const TFT_OUTPUT_LEN: u16 = 4097;
/// Longest wait for one 4 KiB chunk to be accepted by the USB stack.
const TFT_WRITE_TIMEOUT: Duration = Duration::from_secs(2);
/// Usage page of the 2.4 GHz receiver's command collection.
pub const DONGLE_USAGE_PAGE: u16 = 0xFF60;
/// Input and output report length of that collection, report ID included.
pub const DONGLE_REPORT_LEN: u16 = 33;
/// Longest wait for a frame to be accepted by the receiver.
const DONGLE_WRITE_TIMEOUT: Duration = Duration::from_millis(500);
/// Longest wait for the receiver's acknowledgement: 7–172 ms in the captures
/// of the original app, up to 610 ms for a key (2026-12-10).
const DONGLE_ACK_TIMEOUT: Duration = Duration::from_secs(2);

/// Catalogue ids enabled for hardware writes: phase 6 (clock, on-board
/// lighting, sleep timer), phase 7 (per-key colours) and phase 8 (TFT display).
/// Everything else is refused until its phase.
pub const ENABLED_COMMANDS: &[&str] = &[
    catalog::SESSION.id,
    catalog::CLOCK.id,
    catalog::LIGHTING.id,
    catalog::SLEEP.id,
    catalog::CUSTOM_MODE.id,
    catalog::RGB_BANK.id,
    catalog::KEYMAP.id,
    catalog::MACROS.id,
    catalog::TFT.id,
    catalog::RGB_STREAM.id,
    catalog::DONGLE.id,
];

/// Why a write was not attempted. Nothing has been sent when this is returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Device(String),
    AjazzAppRunning,
    NotEnabled {
        name: &'static str,
    },
    NeedsOptIn {
        id: &'static str,
        name: &'static str,
        level: &'static str,
    },
    Never {
        name: &'static str,
        level: &'static str,
    },
    Invalid(String),
}

/// In the interface language (the texts reach the user as they are).
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Refusal::Device(m) => m.clone(),
            Refusal::AjazzAppRunning => tr(
                "l'app AJAZZ (DeviceDriver.exe) è in esecuzione: chiudila prima di scrivere sulla tastiera",
                "the AJAZZ app (DeviceDriver.exe) is running: close it before writing to the device",
            )
            .to_owned(),
            Refusal::NotEnabled { name } => tr!(
                "comando «{name}» non ancora abilitato (abilitati: orologio, luci, sospensione, display)",
                "command “{name}” not enabled yet (enabled: clock, lighting, sleep, display)"
            ),
            Refusal::NeedsOptIn { id, name, level } => tr!(
                "comando «{name}» ({level}): serve il consenso esplicito (--allow {id})",
                "command “{name}” ({level}): needs explicit consent (--allow {id})"
            ),
            Refusal::Never { name, level } => tr!(
                "comando «{name}» ({level}): non può essere inviato",
                "command “{name}” ({level}): cannot be sent"
            ),
            Refusal::Invalid(m) => tr!("dati non validi: {m}", "invalid data: {m}"),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for Refusal {}

/// Result of a write that was attempted.
#[derive(Debug)]
pub struct WriteReport {
    /// Every report exchanged, in order (sent, received, pauses).
    pub transcript: Vec<TxRecord>,
    pub result: Result<(), ProtocolError>,
}

/// Checks everything that can be checked without touching the device.
/// Returns the command collection to open.
pub fn check<'a>(
    dev: &'a DetectedDevice,
    operation: &Operation,
    opted_in: &[String],
    ajazz_app_running: bool,
) -> Result<&'a HidInterface, Refusal> {
    let rec = dev.recognition.as_ref().ok_or_else(|| {
        Refusal::Device(tr("dispositivo non riconosciuto", "device not recognised").into())
    })?;
    if !matches!(rec.support, Support::Configurable { .. }) {
        return Err(Refusal::Device(rec.support.explanation().to_owned()));
    }
    // The mouse has its own module and commands.
    if !rec.support.configures_keyboard() {
        return Err(Refusal::Device(
            tr(
                "funzione non disponibile per questa periferica",
                "not available for this device",
            )
            .into(),
        ));
    }
    let (channel, commands) = match rec.connection {
        Connection::UsbCable => {
            let channel = dev
                .device
                .interfaces
                .iter()
                .find(|i| i.usage_page == COMMAND_USAGE_PAGE && i.feature_len == COMMAND_REPORT_LEN)
                .ok_or_else(|| {
                    Refusal::Device(
                        tr(
                            "canale comandi 0xFF13 non trovato",
                            "command channel 0xFF13 not found",
                        )
                        .into(),
                    )
                })?;
            if matches!(operation, Operation::SetKeys { .. }) {
                return Err(Refusal::Device(
                    tr(
                        "via cavo USB si scrive tutto il livello",
                        "over the USB cable the whole layer is written",
                    )
                    .into(),
                ));
            }
            if needs_tft(operation) && tft_interface(dev).is_none() {
                return Err(Refusal::Device(
                    tr(
                        "canale immagini 0xFF68 (output 4097 B) non trovato",
                        "image channel 0xFF68 (output 4097 B) not found",
                    )
                    .into(),
                ));
            }
            (channel, operation.commands())
        }
        Connection::Receiver24G => {
            if !dongle::supports(operation) {
                return Err(Refusal::Device(dongle_limit().into()));
            }
            let channel = dongle_interface(dev).ok_or_else(|| {
                Refusal::Device(
                    tr(
                        "canale comandi 2.4G 0xFF60 (33 B) non trovato",
                        "2.4G command channel 0xFF60 (33 B) not found",
                    )
                    .into(),
                )
            })?;
            (channel, vec![&catalog::DONGLE])
        }
        other => {
            return Err(Refusal::Device(tr!(
                "collegata via {other}: nessun canale di configurazione",
                "connected via {other}: no configuration channel"
            )));
        }
    };
    if ajazz_app_running {
        return Err(Refusal::AjazzAppRunning);
    }
    for spec in commands {
        if !ENABLED_COMMANDS.contains(&spec.id) {
            return Err(Refusal::NotEnabled { name: spec.name });
        }
        let v = spec.verification;
        if v.sendable_by_default() {
            continue;
        }
        if !v.may_be_opted_in() {
            return Err(Refusal::Never {
                name: spec.name,
                level: v.label(),
            });
        }
        if !opted_in.iter().any(|id| id == spec.id) {
            return Err(Refusal::NeedsOptIn {
                id: spec.id,
                name: spec.name,
                level: v.label(),
            });
        }
    }
    operation
        .validate()
        .map_err(|e| Refusal::Invalid(e.to_string()))?;
    Ok(channel)
}

/// Why an operation is refused through the 2.4 GHz receiver.
/// Through the receiver: lighting, per-key colours, clock, keys and macros;
/// the rest needs the cable.
pub fn dongle_limit() -> &'static str {
    tr("Non disponibile in 2.4 GHz.", "Not available over 2.4 GHz.")
}

/// The command collection of the 2.4 GHz receiver.
pub fn dongle_interface(dev: &DetectedDevice) -> Option<&HidInterface> {
    dev.device.interfaces.iter().find(|i| {
        i.usage_page == DONGLE_USAGE_PAGE
            && i.input_len == DONGLE_REPORT_LEN
            && i.output_len == DONGLE_REPORT_LEN
    })
}

fn needs_tft(operation: &Operation) -> bool {
    matches!(operation, Operation::UploadTft(_))
}

/// The TFT image collection of a family B keyboard.
pub fn tft_interface(dev: &DetectedDevice) -> Option<&HidInterface> {
    dev.device.interfaces.iter().find(|i| {
        i.usage_page == TFT_USAGE_PAGE && i.output_len == TFT_OUTPUT_LEN && i.input_len > 1
    })
}

/// Progress of a long upload, shared with the thread that runs it.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// TFT chunks written so far.
    pub chunks_done: Arc<AtomicUsize>,
    /// Set to stop before the next chunk: COMMIT is skipped, FINISH is still
    /// sent but not acknowledged. The display is then left half-written (new
    /// header, old frames): see [`recover_tft`].
    pub cancel: Arc<AtomicBool>,
}

/// Wait after a cancelled upload before the next one (verified 2026-12-08:
/// 3 s is enough, no unplugging needed).
pub const TFT_RECOVERY_DELAY: Duration = Duration::from_secs(3);

/// After a cancelled upload: waits [`TFT_RECOVERY_DELAY`] and sends `image`
/// again, restoring the last successfully sent display content when possible.
///
/// Verified on the user's AK820 Pro (2026-12-08): after cancelling 5 of 33
/// chunks, FINISH never acknowledged; 3 s later a 9-chunk still upload was
/// fully acknowledged, showed on the display and survived unplugging.
pub fn recover_tft(
    dev: &DetectedDevice,
    image: &hub_protocol::ops::TftImage,
    timing: &Timing,
) -> Result<WriteReport, Refusal> {
    std::thread::sleep(TFT_RECOVERY_DELAY);
    tracing::info!("restoring the display after a cancelled upload");
    send(dev, &Operation::UploadTft(image.clone()), &[], timing)
}

/// Checks, opens the command channel and runs the operation.
///
/// `Err` means nothing was sent. `Ok` means the transaction was attempted:
/// look at [`WriteReport::result`].
pub fn send(
    dev: &DetectedDevice,
    operation: &Operation,
    opted_in: &[String],
    timing: &Timing,
) -> Result<WriteReport, Refusal> {
    send_with_progress(dev, operation, opted_in, timing, Progress::default())
}

/// [`send`] with progress reporting and cancellation (TFT uploads).
pub fn send_with_progress(
    dev: &DetectedDevice,
    operation: &Operation,
    opted_in: &[String],
    timing: &Timing,
    progress: Progress,
) -> Result<WriteReport, Refusal> {
    // A running stream steps aside for the write and goes on after it.
    let _waiting = WaitingWrite::new();
    let _one_at_a_time = write_lock();
    let running = !hub_hid::find_processes(crate::telemetry::AJAZZ_APP_EXECUTABLES).is_empty();
    let iface = check(dev, operation, opted_in, running)?;
    if dev
        .recognition
        .as_ref()
        .is_some_and(|r| r.connection == Connection::Receiver24G)
    {
        return send_dongle(&dev.device.key, iface, operation);
    }
    let channel = FeatureChannel::open(iface).map_err(|e| {
        Refusal::Device(tr!(
            "apertura del canale comandi: {e}",
            "opening the command channel: {e}"
        ))
    })?;
    let mut t = HidTransport::new(channel);
    t.progress = progress;
    if needs_tft(operation) {
        let iface =
            tft_interface(dev).ok_or_else(|| Refusal::Device("canale immagini assente".into()))?;
        t.tft = Some(ReportChannel::open(iface).map_err(|e| {
            Refusal::Device(tr!(
                "apertura del canale immagini: {e}",
                "opening the image channel: {e}"
            ))
        })?);
    }
    tracing::info!(operation = %operation.title(), "hardware write");
    let result = operation.execute(&mut t, timing);
    match &result {
        Ok(()) => tracing::info!("hardware write completed"),
        Err(e) => tracing::warn!(error = %e, "hardware write failed"),
    }
    Ok(WriteReport {
        transcript: t.log,
        result,
    })
}

/// One frame through the 2.4 GHz receiver, as the original app sends it:
/// written to the `0xFF60` collection, then the receiver's acknowledgement
/// (same cmd and len, zero data) is awaited. Confirmed on the user's
/// keyboard on 2026-12-10 for lighting and clock.
fn send_dongle(
    key: &str,
    iface: &HidInterface,
    operation: &Operation,
) -> Result<WriteReport, Refusal> {
    let frames = dongle::for_operation(operation).map_err(|e| Refusal::Invalid(e.to_string()))?;
    let mut channel = ReportChannel::open(iface).map_err(|e| {
        Refusal::Device(tr!(
            "apertura del canale comandi 2.4G: {e}",
            "opening the 2.4G command channel: {e}"
        ))
    })?;
    tracing::info!(
        operation = %operation.title(),
        frames = frames.len(),
        "hardware write via the 2.4 GHz receiver"
    );
    let mut log = Vec::new();
    // Each frame waits for its own acknowledgement, as the original app does;
    // the first failure stops the sequence.
    let result = frames
        .iter()
        .try_for_each(|frame| dongle_exchange(&mut channel, frame, &mut log));
    match &result {
        Ok(()) => {
            tracing::info!("hardware write completed");
            crate::link::note(key, crate::link::Link::Linked);
        }
        Err(e) => {
            tracing::warn!(error = %e, "hardware write failed");
            if matches!(e, ProtocolError::NotLinked) {
                crate::link::note(key, crate::link::Link::Lost);
            }
        }
    }
    Ok(WriteReport {
        transcript: log,
        result,
    })
}

fn dongle_exchange(
    channel: &mut ReportChannel,
    frame: &dongle::Frame,
    log: &mut Vec<TxRecord>,
) -> Result<(), ProtocolError> {
    log.push(TxRecord::WriteOutput(frame.to_vec()));
    let start = Instant::now();
    tracing::debug!(frame = %hex(frame), "2.4 GHz frame sent");
    // The report ID (frame[0] = 0) is added by the channel.
    channel
        .write_output(&frame[1..], DONGLE_WRITE_TIMEOUT)
        .map_err(report_io)?;
    let deadline = Instant::now() + DONGLE_ACK_TIMEOUT;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match channel.read_input(left) {
            Ok(report) => {
                let mut full = vec![0u8];
                full.extend_from_slice(&report);
                tracing::debug!(
                    ms = start.elapsed().as_millis() as u64,
                    reply = %hex(&full),
                    "2.4 GHz reply"
                );
                log.push(TxRecord::ReadInput(full.clone()));
                // Replies can arrive late, after another command: only the
                // one for this frame counts.
                if let Ok(reply) = dongle::Frame::try_from(full.as_slice()) {
                    if dongle::acknowledges(&reply, frame) {
                        return Ok(());
                    }
                    if dongle::not_linked(&reply) {
                        return Err(ProtocolError::NotLinked);
                    }
                }
            }
            Err(ReportError::Timeout) => break,
            Err(e) => return Err(report_io(e).into()),
        }
    }
    Err(ProtocolError::NoAck { op: frame[1] })
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Frames that may fail one after the other before a live stream gives up.
const MAX_LOST_FRAMES_IN_A_ROW: usize = 5;
/// Pause after a lost frame, for the keyboard to finish what it was doing.
const LOST_FRAME_PAUSE: Duration = Duration::from_millis(100);

/// Set while a live stream runs.
static STREAMING: AtomicBool = AtomicBool::new(false);

/// Writes waiting for the command channel. A stream ends its session when
/// one is waiting, the way the original app ends it when the page is left,
/// and starts a new one once the writes are done: no transaction ever lands
/// between two frames.
static WAITING_WRITES: AtomicUsize = AtomicUsize::new(0);

/// Quiet time after the last write before a stream starts again: writes
/// often come in a row (a profile is several), and the stream should not
/// restart between them.
const RESUME_AFTER_WRITES: Duration = Duration::from_millis(400);

struct WaitingWrite;

impl WaitingWrite {
    fn new() -> Self {
        WAITING_WRITES.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for WaitingWrite {
    fn drop(&mut self) {
        WAITING_WRITES.fetch_sub(1, Ordering::SeqCst);
    }
}

fn writes_waiting() -> bool {
    WAITING_WRITES.load(Ordering::SeqCst) > 0
}

/// Waits until no write has been waiting for [`RESUME_AFTER_WRITES`]; false
/// when the stream is asked to end meanwhile.
fn wait_for_writes(stop: &AtomicBool) -> bool {
    let mut quiet_since = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        if writes_waiting() {
            quiet_since = Instant::now();
        } else if quiet_since.elapsed() >= RESUME_AFTER_WRITES {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Held for the whole of every write and stream: pages and background tasks
/// (the clock sync) run on their own threads, and two transactions must never
/// interleave on the keyboard.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn write_lock() -> MutexGuard<'static, ()> {
    // A write that panicked leaves nothing to repair: the next one starts clean.
    WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether a live stream is running.
pub fn streaming() -> bool {
    STREAMING.load(Ordering::SeqCst)
}

/// End of a live stream.
#[derive(Debug)]
pub struct StreamReport {
    pub frames_sent: usize,
    /// The last exchanges only (the stream would otherwise log ~1000 reports
    /// a minute): the final frame and the closing lights-off.
    pub transcript: Vec<TxRecord>,
    pub result: Result<(), ProtocolError>,
}

/// Live lighting (phase 11), as the original app streams it: lights off,
/// 1 s, then one frame every [`stream::FRAME_INTERVAL`] (start to start)
/// until `stop` is set or `next` returns `None`, then lights off again.
///
/// `next` gets the time since the first frame and returns the colours of the
/// frame to send. The checks of [`check`] run on the first frame before the
/// channel is opened; while the stream runs, every other write ends the
/// session, goes through, and a new session starts after it.
pub fn stream(
    dev: &DetectedDevice,
    timing: &Timing,
    stop: &AtomicBool,
    mut next: impl FnMut(Duration) -> Option<hub_protocol::ops::PerKeyColors>,
) -> Result<StreamReport, Refusal> {
    use hub_protocol::ops::stream;
    let first = next(Duration::ZERO).ok_or_else(|| Refusal::Invalid("nessun fotogramma".into()))?;
    let sample = Operation::StreamFrames {
        frames: vec![first.clone()],
        interval: stream::FRAME_INTERVAL,
    };
    let running = !hub_hid::find_processes(crate::telemetry::AJAZZ_APP_EXECUTABLES).is_empty();
    let iface = check(dev, &sample, &[], running)?;
    if STREAMING.swap(true, Ordering::SeqCst) {
        return Err(Refusal::Device(
            tr(
                "luci in tempo reale già attive",
                "real-time lighting already running",
            )
            .into(),
        ));
    }
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            STREAMING.store(false, Ordering::SeqCst);
        }
    }
    let _release = Release;

    let start = Instant::now();
    let mut colours = Some(first);
    let mut frames_sent = 0;
    let mut transcript = Vec::new();
    let mut result = Ok(());
    let mut first_session = true;
    // One session after another: each ends when a write is waiting and the
    // next starts once the writes are done.
    while colours.is_some() {
        if !first_session && !wait_for_writes(stop) {
            break;
        }
        // Waits for a write already under way.
        let _one_at_a_time = write_lock();
        let channel = match FeatureChannel::open(iface) {
            Ok(c) => c,
            Err(e) if first_session => {
                return Err(Refusal::Device(tr!(
                    "apertura del canale comandi: {e}",
                    "opening the command channel: {e}"
                )));
            }
            Err(e) => {
                result = Err(ProtocolError::Transport(TransportError::Io(e.to_string())));
                break;
            }
        };
        let mut t = HidTransport::new(channel);
        tracing::info!(resumed = !first_session, "live lighting stream started");
        first_session = false;

        let streamed = (|| -> Result<(), ProtocolError> {
            stream::lights_off(&mut t, timing)?;
            t.pause(stream::AFTER_LIGHTS_OFF);
            let mut failures_in_a_row = 0;
            while let Some(c) = &colours {
                if stop.load(Ordering::Relaxed) || writes_waiting() {
                    break;
                }
                let began = Instant::now();
                t.log.clear();
                match stream::send_frame(&mut t, &stream::encode_frame(c)?) {
                    Ok(()) => {
                        frames_sent += 1;
                        failures_in_a_row = 0;
                    }
                    // A lost frame is not a lost stream: the original app goes on
                    // with the next frame after a refused commit, and on
                    // 2026-12-09 a single block timed out (error 121) after 1555
                    // good frames, the keyboard answering normally right after.
                    Err(e) if failures_in_a_row + 1 < MAX_LOST_FRAMES_IN_A_ROW => {
                        failures_in_a_row += 1;
                        tracing::warn!(frames_sent, error = %e, "live frame lost, going on");
                        t.pause(LOST_FRAME_PAUSE);
                    }
                    Err(e) => return Err(e),
                }
                if let Some(rest) = stream::FRAME_INTERVAL.checked_sub(began.elapsed()) {
                    std::thread::sleep(rest);
                }
                colours = next(start.elapsed());
            }
            Ok(())
        })();
        let off = stream::lights_off(&mut t, timing);
        result = streamed.and(off);
        transcript = t.log;
        if result.is_err() || stop.load(Ordering::Relaxed) {
            break;
        }
        if writes_waiting() {
            tracing::info!(frames_sent, "live lighting stream paused for a write");
        }
    }
    match &result {
        Ok(()) => tracing::info!(frames_sent, "live lighting stream stopped"),
        Err(e) => {
            tracing::warn!(frames_sent, error = %e, "live lighting stream failed");
            for r in &transcript {
                tracing::warn!("  {}", r.describe());
            }
        }
    }
    Ok(StreamReport {
        frames_sent,
        transcript,
        result,
    })
}

/// The receiver's command collection, when `dev` is an AK820 Pro linked
/// through the 2.4 GHz receiver and nothing else is in the way: the checks of
/// [`check`] for a music stream, which has no [`Operation`].
pub fn check_music(
    dev: &DetectedDevice,
    ajazz_app_running: bool,
) -> Result<&HidInterface, Refusal> {
    let rec = dev.recognition.as_ref().ok_or_else(|| {
        Refusal::Device(tr("dispositivo non riconosciuto", "device not recognised").into())
    })?;
    if !matches!(rec.support, Support::Configurable { .. }) {
        return Err(Refusal::Device(rec.support.explanation().to_owned()));
    }
    if rec.connection != Connection::Receiver24G {
        return Err(Refusal::Device(
            tr(
                "serve il ricevitore 2.4 GHz",
                "the 2.4 GHz receiver is needed",
            )
            .into(),
        ));
    }
    let channel = dongle_interface(dev).ok_or_else(|| {
        Refusal::Device(
            tr(
                "canale comandi 2.4G 0xFF60 (33 B) non trovato",
                "2.4G command channel 0xFF60 (33 B) not found",
            )
            .into(),
        )
    })?;
    if ajazz_app_running {
        return Err(Refusal::AjazzAppRunning);
    }
    if !ENABLED_COMMANDS.contains(&catalog::DONGLE.id) {
        return Err(Refusal::NotEnabled {
            name: catalog::DONGLE.name,
        });
    }
    Ok(channel)
}

/// Music rhythm through the 2.4 GHz receiver, as the original app sends it
/// (captured 2026-12-18): one `0x0B` frame every [`dongle::MUSIC_INTERVAL`]
/// (start to start), each acknowledged, with nothing before or after.
///
/// `next` returns the frame to send, `Some(None)` to skip this beat (the
/// original app sends nothing while the PC is silent), or `None` to end.
/// Other writes pause the stream, as over the cable.
pub fn stream_music(
    dev: &DetectedDevice,
    stop: &AtomicBool,
    mut next: impl FnMut() -> Option<Option<dongle::Frame>>,
) -> Result<StreamReport, Refusal> {
    let running = !hub_hid::find_processes(crate::telemetry::AJAZZ_APP_EXECUTABLES).is_empty();
    let iface = check_music(dev, running)?;
    if STREAMING.swap(true, Ordering::SeqCst) {
        return Err(Refusal::Device(
            tr(
                "luci in tempo reale già attive",
                "real-time lighting already running",
            )
            .into(),
        ));
    }
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            STREAMING.store(false, Ordering::SeqCst);
        }
    }
    let _release = Release;

    let mut frames_sent = 0;
    let mut log = Vec::new();
    let mut result = Ok(());
    let mut first_session = true;
    let mut ended = false;
    // As over the cable: a waiting write ends the session (the channel is
    // closed, so no acknowledgement can be read by the wrong side) and the
    // beats go on once the writes are done.
    while !ended {
        if !first_session && !wait_for_writes(stop) {
            break;
        }
        let _one_at_a_time = write_lock();
        let mut channel = match ReportChannel::open(iface) {
            Ok(c) => c,
            Err(e) if first_session => {
                return Err(Refusal::Device(tr!(
                    "apertura del canale comandi 2.4G: {e}",
                    "opening the 2.4G command channel: {e}"
                )));
            }
            Err(e) => {
                result = Err(ProtocolError::Transport(TransportError::Io(e.to_string())));
                break;
            }
        };
        tracing::info!(resumed = !first_session, "2.4 GHz music stream started");
        first_session = false;
        result = (|| -> Result<(), ProtocolError> {
            let mut failures_in_a_row = 0;
            while !stop.load(Ordering::Relaxed) && !writes_waiting() {
                let began = Instant::now();
                let Some(frame) = next() else {
                    ended = true;
                    break;
                };
                if let Some(frame) = frame {
                    log.clear();
                    match dongle_exchange(&mut channel, &frame, &mut log) {
                        Ok(()) => {
                            frames_sent += 1;
                            failures_in_a_row = 0;
                        }
                        Err(ProtocolError::NotLinked) => return Err(ProtocolError::NotLinked),
                        // As over the cable, a lost frame is not a lost stream.
                        Err(e) if failures_in_a_row + 1 < MAX_LOST_FRAMES_IN_A_ROW => {
                            failures_in_a_row += 1;
                            tracing::warn!(frames_sent, error = %e, "music frame lost, going on");
                            std::thread::sleep(LOST_FRAME_PAUSE);
                        }
                        Err(e) => return Err(e),
                    }
                }
                if let Some(rest) = dongle::MUSIC_INTERVAL.checked_sub(began.elapsed()) {
                    std::thread::sleep(rest);
                }
            }
            Ok(())
        })();
        if result.is_err() || stop.load(Ordering::Relaxed) {
            break;
        }
    }
    match &result {
        Ok(()) => {
            tracing::info!(frames_sent, "2.4 GHz music stream stopped");
            crate::link::note(&dev.device.key, crate::link::Link::Linked);
        }
        Err(e) => {
            tracing::warn!(frames_sent, error = %e, "2.4 GHz music stream failed");
            if matches!(e, ProtocolError::NotLinked) {
                crate::link::note(&dev.device.key, crate::link::Link::Lost);
            }
            for r in &log {
                tracing::warn!("  {}", r.describe());
            }
        }
    }
    Ok(StreamReport {
        frames_sent,
        transcript: log,
        result,
    })
}

/// [`Transport`] over the real command collection and, for the display, the
/// image collection.
pub struct HidTransport {
    channel: FeatureChannel,
    /// Image channel (`0xFF68`); opened only for TFT uploads.
    pub tft: Option<ReportChannel>,
    pub progress: Progress,
    pub log: Vec<TxRecord>,
}

impl HidTransport {
    pub fn new(channel: FeatureChannel) -> Self {
        Self {
            channel,
            tft: None,
            progress: Progress::default(),
            log: Vec::new(),
        }
    }
}

fn report_io(e: ReportError) -> TransportError {
    match e {
        ReportError::Timeout => TransportError::Timeout,
        e => TransportError::Io(e.to_string()),
    }
}

fn io(e: FeatureError) -> TransportError {
    TransportError::Io(e.to_string())
}

impl Transport for HidTransport {
    fn set_feature(&mut self, payload: &Packet) -> Result<(), TransportError> {
        self.log.push(TxRecord::SetFeature(*payload));
        tracing::debug!(
            "{}",
            self.log.last().map(TxRecord::describe).unwrap_or_default()
        );
        self.channel.set_feature(payload).map_err(io)
    }

    fn get_feature(&mut self) -> Result<Packet, TransportError> {
        let data = self.channel.get_feature().map_err(io)?;
        let mut p = [0u8; PAYLOAD_LEN];
        let n = data.len().min(PAYLOAD_LEN);
        p[..n].copy_from_slice(&data[..n]);
        self.log.push(TxRecord::GetFeature(p));
        tracing::debug!(
            "{}",
            self.log.last().map(TxRecord::describe).unwrap_or_default()
        );
        Ok(p)
    }

    fn write_output(&mut self, chunk: &[u8]) -> Result<(), TransportError> {
        let tft = self.tft.as_mut().ok_or(TransportError::NoChannel(tr(
            "canale immagini non aperto",
            "image channel not open",
        )))?;
        if self.progress.cancel.load(Ordering::Relaxed) {
            return Err(TransportError::Io("annullato dall'utente".into()));
        }
        self.log.push(TxRecord::WriteOutput(chunk.to_vec()));
        tft.write_output(chunk, TFT_WRITE_TIMEOUT)
            .map_err(report_io)?;
        self.progress.chunks_done.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn read_input(&mut self, timeout: Duration) -> Result<Vec<u8>, TransportError> {
        let tft = self.tft.as_mut().ok_or(TransportError::NoChannel(tr(
            "canale immagini non aperto",
            "image channel not open",
        )))?;
        let data = tft.read_input(timeout).map_err(report_io)?;
        self.log.push(TxRecord::ReadInput(data.clone()));
        tracing::debug!(
            "{}",
            self.log.last().map(TxRecord::describe).unwrap_or_default()
        );
        Ok(data)
    }

    fn pause(&mut self, duration: Duration) {
        self.log.push(TxRecord::Pause(duration));
        std::thread::sleep(duration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::group;
    use crate::registry::fixtures::*;
    use crate::registry::recognize;
    use hub_protocol::catalog::Verification;
    use hub_protocol::ops::{ClockTime, Layer, LightingEffect, SleepTimer, TftImage};

    fn detected(interfaces: Vec<HidInterface>) -> DetectedDevice {
        let device = group(interfaces).remove(0);
        DetectedDevice {
            recognition: recognize(&device),
            device,
            telemetry: None,
        }
    }

    fn clock() -> Operation {
        Operation::SyncClock(ClockTime {
            year: 2026,
            month: 12,
            day: 8,
            hour: 10,
            minute: 0,
            second: 0,
        })
    }

    #[test]
    fn clock_over_usb_is_allowed_without_opt_in() {
        let dev = detected(ak820_usb());
        let iface = check(&dev, &clock(), &[], false).unwrap();
        assert_eq!(iface.usage_page, 0xFF13);
        assert_eq!(iface.feature_len, 65);
    }

    #[test]
    fn ajazz_app_blocks_writes() {
        let dev = detected(ak820_usb());
        assert_eq!(
            check(&dev, &clock(), &[], true),
            Err(Refusal::AjazzAppRunning)
        );
    }

    #[test]
    fn opt_in_follows_the_catalogue_level() {
        let dev = detected(ak820_usb());
        let sleep = Operation::SetSleep(SleepTimer::FiveMinutes, Default::default());
        let needs_opt_in = !catalog::SLEEP.verification.sendable_by_default();
        if needs_opt_in {
            assert!(matches!(
                check(&dev, &sleep, &[], false),
                Err(Refusal::NeedsOptIn { id: "sleep", .. })
            ));
            assert!(check(&dev, &sleep, &["lighting".into()], false).is_err());
        }
        assert!(check(&dev, &sleep, &["sleep".into()], false).is_ok());
        // Lighting was confirmed on the user's keyboard (2026-12-08): no opt-in.
        let light = Operation::SetLighting(LightingEffect::default());
        assert!(check(&dev, &light, &[], false).is_ok());
    }

    #[test]
    fn per_key_colours_are_enabled_in_phase_7() {
        let dev = detected(ak820_usb());
        let op = Operation::SetPerKey {
            colors: hub_protocol::ops::PerKeyColors::filled(hub_protocol::ops::Rgb(0, 255, 0)),
            brightness: 4,
        };
        assert!(check(&dev, &op, &[], false).is_ok());
    }

    #[test]
    fn phase9_commands_confirmed_on_hardware_need_no_opt_in() {
        // Keymap (both layers) and macros were captured from the original app and
        // confirmed on the user's keyboard on 2026-12-09.
        let dev = detected(ak820_usb());
        let keymap = Operation::SetKeymap {
            layer: hub_protocol::ops::Layer::Fn,
            map: Default::default(),
        };
        assert!(check(&dev, &keymap, &[], false).is_ok());
        let macros = Operation::SetMacros(Default::default());
        assert!(check(&dev, &macros, &[], false).is_ok());
    }

    fn tft_op() -> Operation {
        Operation::UploadTft(TftImage {
            frames: vec![vec![0; hub_protocol::ops::tft::FRAME_LEN]],
            delays_ms: vec![],
        })
    }

    #[test]
    fn tft_upload_is_enabled_in_phase_8() {
        let dev = detected(ak820_usb());
        assert!(check(&dev, &tft_op(), &[], false).is_ok());
        let tft = tft_interface(&dev).expect("0xFF68");
        assert_eq!(tft.output_len, 4097);
    }

    #[test]
    fn tft_upload_needs_the_image_collection() {
        let mut ifaces = ak820_usb();
        ifaces.retain(|i| i.usage_page != TFT_USAGE_PAGE);
        let dev = detected(ifaces);
        assert!(check(&dev, &clock(), &[], false).is_ok());
        assert!(matches!(
            check(&dev, &tft_op(), &[], false),
            Err(Refusal::Device(_))
        ));
    }

    #[test]
    fn bluetooth_is_not_writable() {
        for ifaces in [ak820_ble(), aj179_ble()] {
            let dev = detected(ifaces);
            assert!(matches!(
                check(&dev, &clock(), &[], false),
                Err(Refusal::Device(_))
            ));
        }
    }

    #[test]
    fn receiver_sends_lighting_clock_keys_and_macros_only() {
        let dev = detected(ak820_receiver());
        let iface = check(&dev, &clock(), &[], false).unwrap();
        assert_eq!(iface.usage_page, DONGLE_USAGE_PAGE);
        assert_eq!(iface.output_len, DONGLE_REPORT_LEN);
        let light = Operation::SetLighting(LightingEffect::default());
        assert!(check(&dev, &light, &[], false).is_ok());
        let per_key = Operation::SetPerKey {
            colors: hub_protocol::ops::PerKeyColors::filled(hub_protocol::ops::Rgb(0, 255, 0)),
            brightness: 4,
        };
        assert!(check(&dev, &per_key, &[], false).is_ok());
        for layer in [Layer::Base, Layer::Fn] {
            let keys = Operation::SetKeys {
                layer,
                keys: Default::default(),
            };
            assert!(check(&dev, &keys, &[], false).is_ok());
        }
        assert!(check(&dev, &Operation::SetMacros(Default::default()), &[], false).is_ok());
        assert_eq!(
            check(&dev, &clock(), &[], true),
            Err(Refusal::AjazzAppRunning)
        );
        let refused = [
            Operation::SetSleep(SleepTimer::FiveMinutes, Default::default()),
            Operation::SetKeymap {
                layer: Layer::Base,
                map: Default::default(),
            },
            tft_op(),
        ];
        for op in refused {
            assert_eq!(
                check(&dev, &op, &[], false),
                Err(Refusal::Device(dongle_limit().into())),
                "{}",
                op.title()
            );
        }
    }

    #[test]
    fn receiver_without_its_command_channel_is_refused() {
        // Recognition itself needs 0xFF60, so the collection is removed after it.
        let mut dev = detected(ak820_receiver());
        dev.device
            .interfaces
            .retain(|i| i.usage_page != DONGLE_USAGE_PAGE);
        assert!(matches!(
            check(&dev, &clock(), &[], false),
            Err(Refusal::Device(_))
        ));
    }

    #[test]
    fn invalid_data_is_refused_before_opening() {
        let dev = detected(ak820_usb());
        let bad = Operation::SyncClock(ClockTime {
            year: 2026,
            month: 2,
            day: 30,
            hour: 0,
            minute: 0,
            second: 0,
        });
        assert!(matches!(
            check(&dev, &bad, &[], false),
            Err(Refusal::Invalid(_))
        ));
    }

    #[test]
    fn enabled_commands_exist_in_catalogue() {
        for id in ENABLED_COMMANDS {
            let spec = catalog::ALL.iter().find(|c| c.id == *id).expect(id);
            assert!(spec.verification != Verification::Unknown);
            assert!(spec.verification != Verification::Forbidden);
        }
    }
}
