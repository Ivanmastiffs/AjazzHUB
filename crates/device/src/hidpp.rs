//! Logitech devices behind a Unifying receiver. Windows shows the receiver
//! only: which devices are paired with it is asked through it.
//!
//! Reading only: every request is one of [`protocol::hidpp::Query`]. The
//! device's own serial number is never kept.

use crate::catalog;
use crate::model::PhysicalDevice;
use hid::{Bus, HidInterface, ReportChannel, ReportError};
use protocol::hidpp::{self as proto, Answer, DpiValues, Query, feature};
use std::time::{Duration, Instant};

const VID: u16 = 0x046D;
/// The Unifying receiver. Others speak alike; none was tried.
const RECEIVERS: [u16; 1] = [0xC52B];
/// Devices one receiver can hold.
const PLACES: std::ops::RangeInclusive<u8> = 1..=6;
const TIMEOUT: Duration = Duration::from_millis(400);
/// The first request to a device whose radio rests is lost at times (seen on
/// an MX Vertical, 2026-12-29).
const TRIES: usize = 3;
/// How often the receiver's own channel is looked at during a ping.
const TURN: Duration = Duration::from_millis(40);

/// What a device says of itself; `None` for what it does not tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paired {
    /// Its place on the receiver.
    pub place: u8,
    pub name: Option<String>,
    pub product_ids: Vec<u16>,
    pub battery: Option<u8>,
    pub dpi: Option<u16>,
    pub dpi_values: Option<DpiValues>,
}

impl Paired {
    /// Its entry in the catalogue.
    pub fn known(&self) -> Option<&'static catalog::Known> {
        self.product_ids.iter().find_map(|id| {
            catalog::find(VID, *id, Bus::Usb).or_else(|| catalog::find(VID, *id, Bus::BluetoothLe))
        })
    }
}

fn reports(device: &PhysicalDevice, usage: u16, len: usize) -> Option<&HidInterface> {
    let ours =
        device.bus == Bus::Usb && device.vendor_id == VID && RECEIVERS.contains(&device.product_id);
    device.interfaces.iter().find(|i| {
        ours && (i.usage_page, i.usage) == (proto::USAGE_PAGE, usage)
            && usize::from(i.input_len) == len
            && usize::from(i.output_len) == len
    })
}

/// The devices awake behind `receiver`; `None` if it is not one. One that is
/// off or asleep does not answer and is left out. Takes up to
/// [`TIMEOUT`] times [`TRIES`] for each one asleep: not for the UI thread.
pub fn paired(receiver: &PhysicalDevice) -> Option<Result<Vec<Paired>, ReportError>> {
    let long = reports(receiver, proto::USAGE_LONG, proto::LEN)?;
    let short = reports(receiver, proto::USAGE_SHORT, proto::SHORT_LEN)?;
    let open = || Ok((ReportChannel::open(long)?, ReportChannel::open(short)?));
    Some(open().and_then(|(mut channel, mut errors)| {
        let mut out = Vec::new();
        for place in PLACES {
            let mut link = Link {
                channel: &mut channel,
                errors: &mut errors,
                place,
            };
            if let Some(found) = link.device()? {
                out.push(found);
            }
        }
        Ok(out)
    }))
}

struct Link<'a> {
    channel: &'a mut ReportChannel,
    /// Where the receiver answers for a device that is not there.
    errors: &'a mut ReportChannel,
    place: u8,
}

impl Link<'_> {
    /// The data of the answer; `None` if refused or not answered in time.
    fn ask(&mut self, query: Query) -> Result<Option<Vec<u8>>, ReportError> {
        let request = query.report(self.place);
        self.channel.write_numbered(&request, TIMEOUT)?;
        let until = Instant::now() + TIMEOUT;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            let got = match self.channel.read_numbered(left) {
                Ok(got) => got,
                Err(ReportError::Timeout) => break,
                Err(e) => return Err(e),
            };
            match proto::answer(&request, &got) {
                Answer::Data(data) => return Ok(Some(data.to_vec())),
                Answer::Refused(code) => {
                    tracing::debug!(?query, code, "HID++ request refused");
                    return Ok(None);
                }
                Answer::Other => {}
            }
        }
        Ok(None)
    }

    /// The protocol version of the device here, if one answers.
    fn version(&mut self) -> Result<Option<(u8, u8)>, ReportError> {
        let request = Query::Ping.report(self.place);
        let read = |channel: &mut ReportChannel| match channel.read_numbered(TURN) {
            Ok(got) => Ok(Some(got)),
            Err(ReportError::Timeout) => Ok(None),
            Err(e) => Err(e),
        };
        for _ in 0..TRIES {
            self.channel.write_numbered(&request, TIMEOUT)?;
            let until = Instant::now() + TIMEOUT;
            while Instant::now() < until {
                if let Some(got) = read(self.channel)?
                    && let Answer::Data(data) = proto::answer(&request, &got)
                {
                    return Ok(proto::version(data));
                }
                if read(self.errors)?.is_some_and(|got| proto::nobody_there(&request, &got)) {
                    return Ok(None);
                }
            }
        }
        Ok(None)
    }

    /// Asks a feature by its public number, if the device has it.
    fn with(
        &mut self,
        id: u16,
        query: impl FnOnce(u8) -> Query,
    ) -> Result<Option<Vec<u8>>, ReportError> {
        match self
            .ask(Query::Feature(id))?
            .and_then(|d| d.first().copied())
        {
            Some(at) if at != 0 => self.ask(query(at)),
            _ => Ok(None),
        }
    }

    fn device(&mut self) -> Result<Option<Paired>, ReportError> {
        // Older devices (HID++ 1.0) do not answer this one.
        if self.version()?.is_none_or(|(major, _)| major < 2) {
            return Ok(None);
        }
        let info = self.with(feature::DEVICE_INFO, |at| Query::Info { at })?;
        let mut battery = self.with(feature::UNIFIED_BATTERY, |at| Query::UnifiedBattery { at })?;
        if battery.is_none() {
            battery = self.with(feature::BATTERY_STATUS, |at| Query::BatteryStatus { at })?;
        }
        let list = self.with(feature::ADJUSTABLE_DPI, |at| Query::DpiList { at })?;
        let dpi = self.with(feature::ADJUSTABLE_DPI, |at| Query::Dpi { at })?;
        Ok(Some(Paired {
            place: self.place,
            name: self.name()?,
            product_ids: info.map(|d| proto::product_ids(&d)).unwrap_or_default(),
            battery: battery.and_then(|d| proto::battery(&d)),
            dpi: dpi.and_then(|d| proto::dpi(&d)),
            dpi_values: list.and_then(|d| proto::dpi_values(&d)),
        }))
    }

    fn name(&mut self) -> Result<Option<String>, ReportError> {
        let place = self.ask(Query::Feature(feature::DEVICE_NAME))?;
        let Some(at) = place.and_then(|d| d.first().copied()).filter(|a| *a != 0) else {
            return Ok(None);
        };
        let Some(length) = self.ask(Query::NameLength { at })?.map(|d| d[0].min(64)) else {
            return Ok(None);
        };
        let mut name = Vec::new();
        while name.len() < usize::from(length) {
            let from = name.len() as u8;
            let Some(part) = self.ask(Query::Name { at, from })? else {
                return Ok(None);
            };
            name.extend(part);
        }
        name.truncate(usize::from(length));
        let name = String::from_utf8_lossy(&name);
        let name = name.trim_matches(['\0', ' ']).to_owned();
        Ok((!name.is_empty()).then_some(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the real devices: `cargo test -p device -- --ignored behind --nocapture`.
    #[test]
    #[ignore]
    fn behind_a_real_receiver() {
        let devices = crate::model::group(hid::enumerate().unwrap().interfaces);
        for found in devices.iter().filter_map(paired) {
            for p in found.unwrap() {
                println!("{p:?}\n  catalogue: {:?}", p.known());
            }
        }
    }
}
