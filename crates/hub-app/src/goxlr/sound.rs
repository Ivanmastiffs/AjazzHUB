//! How loud each channel is, for the lights drawn beside the faders.
//!
//! The board says it only of the microphone. The channels of the PC are
//! outputs of Windows, which keeps the peak of each: nothing is recorded.

use hub_goxlr::protocol::Channel;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_Device_DeviceDesc, PKEY_DeviceInterface_FriendlyName,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ,
};

const EVERY: Duration = Duration::from_millis(33);
/// The outputs may come and go.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// The last peak of each channel, 0 to 1, shared between threads.
#[derive(Clone, Default)]
pub struct Levels(Arc<[AtomicU32; 11]>);

impl Levels {
    pub fn get(&self, channel: Channel) -> f32 {
        f32::from_bits(self.0[channel as usize].load(Ordering::Relaxed))
    }

    pub fn set(&self, channel: Channel, peak: f32) {
        self.0[channel as usize].store(peak.to_bits(), Ordering::Relaxed);
    }
}

/// The channels that are outputs of Windows.
pub const OUTPUTS: [Channel; 5] = [
    Channel::System,
    Channel::Game,
    Channel::Chat,
    Channel::Music,
    Channel::Sample,
];

/// The outputs of the board, by the name Windows gives them.
fn channel(output: &str) -> Option<Channel> {
    Some(match output {
        "System" => Channel::System,
        "Game" => Channel::Game,
        "Chat" => Channel::Chat,
        "Music" => Channel::Music,
        "Sample" => Channel::Sample,
        _ => return None,
    })
}

fn meters() -> windows::core::Result<Vec<(Channel, IAudioMeterInformation)>> {
    let mut found = Vec::new();
    // SAFETY: COM is initialised on this thread, and the interfaces are
    // released when dropped.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let outputs = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..outputs.GetCount()? {
            let output = outputs.Item(i)?;
            let about = output.OpenPropertyStore(STGM_READ)?;
            let board = about.GetValue(&PKEY_DeviceInterface_FriendlyName)?;
            if !board.to_string().contains("GoXLR") {
                continue;
            }
            let name = about.GetValue(&PKEY_Device_DeviceDesc)?.to_string();
            if let Some(channel) = channel(&name) {
                found.push((channel, output.Activate(CLSCTX_ALL, None)?));
            }
        }
    }
    Ok(found)
}

/// Follows the outputs while `open` says that they are wanted, until
/// nobody holds it any more.
pub fn follow(levels: Levels, open: Weak<AtomicBool>) {
    // SAFETY: first COM call of this thread, which lives as long as the app
    // does: nothing to undo.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        return;
    }
    let mut meters_now = Vec::new();
    let mut looked: Option<Instant> = None;
    while let Some(open) = open.upgrade().map(|o| o.load(Ordering::Relaxed)) {
        if !open {
            meters_now.clear();
            looked = None;
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        if looked.is_none_or(|t| t.elapsed() > LOOK_AGAIN) {
            looked = Some(Instant::now());
            meters_now = meters()
                .inspect_err(|e| tracing::debug!(error = %e, "no GoXLR outputs"))
                .unwrap_or_default();
        }
        for (channel, meter) in &meters_now {
            // SAFETY: the interface is alive, and the call takes nothing.
            let peak = unsafe { meter.GetPeakValue() }.unwrap_or_default();
            levels.set(*channel, peak);
        }
        std::thread::sleep(EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_shared() {
        let levels = Levels::default();
        levels.clone().set(Channel::Music, 0.5);
        assert_eq!(levels.get(Channel::Music), 0.5);
        assert_eq!(levels.get(Channel::Chat), 0.0);
    }

    /// Only reads what Windows already knows.
    #[test]
    #[ignore = "needs a GoXLR Mini"]
    fn real_outputs_are_found() {
        // SAFETY: first COM call of this thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.unwrap();
        let meters = meters().unwrap();
        for (channel, meter) in &meters {
            let mut top = 0.0f32;
            for _ in 0..30 {
                // SAFETY: the interface is alive.
                top = top.max(unsafe { meter.GetPeakValue() }.unwrap());
                std::thread::sleep(Duration::from_millis(33));
            }
            println!("{channel:?} {top:.3}");
        }
        assert_eq!(meters.len(), 5);
    }
}
