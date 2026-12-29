//! Logitech devices. Behind a Unifying receiver Windows shows the receiver
//! only: which devices are paired with it is asked through it ([`paired`]).
//! [`Mouse`] is a line kept open to one of them, on any connection.
//!
//! Every request is one of [`protocol::hidpp::Query`], every change one of
//! [`protocol::hidpp::Order`]. The device's own serial number is never kept.

use crate::catalog;
use crate::model::PhysicalDevice;
use hid::{Bus, HidInterface, ReportChannel, ReportError};
use protocol::hidpp::{
    self as proto, Answer, DpiValues, Event, Order, Places, Query, Report, feature,
};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub use hid::ReportError as Error;

pub const VID: u16 = 0x046D;
/// The Unifying receiver. Others speak alike; none was tried.
pub const RECEIVERS: [u16; 1] = [0xC52B];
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
    /// The receiver, by its key, and its place on it.
    pub receiver: String,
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

    /// As if Windows showed it by itself, to ask support for it.
    pub fn as_device(&self) -> PhysicalDevice {
        PhysicalDevice {
            key: format!("{}|{}", self.receiver, self.place),
            vendor_id: VID,
            product_id: self.product_ids.last().copied().unwrap_or(0),
            release: 0,
            bus: Bus::Usb,
            manufacturer: Some("Logitech".into()),
            product: self.name.clone(),
            interfaces: Vec::new(),
        }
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
/// off or asleep does not answer and is left out. Those `known` already are
/// not asked again, which would keep them awake. Takes up to [`TIMEOUT`]
/// times [`TRIES`] for each one asleep: not for the UI thread.
pub fn paired(
    receiver: &PhysicalDevice,
    known: &[Paired],
) -> Option<Result<Vec<Paired>, ReportError>> {
    let long = reports(receiver, proto::USAGE_LONG, proto::LEN)?;
    let short = reports(receiver, proto::USAGE_SHORT, proto::SHORT_LEN)?;
    let open = || Ok((ReportChannel::open(long)?, ReportChannel::open(short)?));
    Some(open().and_then(|(mut channel, mut errors)| {
        let mut out = Vec::new();
        let is_known = |place| {
            let same = |p: &Paired| p.receiver == receiver.key && p.place == place;
            known.iter().any(same)
        };
        for place in PLACES.filter(|p| !is_known(*p)) {
            let mut link = Link {
                channel: &mut channel,
                errors: Some(&mut errors),
                place,
                heard: None,
            };
            if let Some(mut found) = link.device()? {
                found.receiver.clone_from(&receiver.key);
                out.push(found);
            }
        }
        Ok(out)
    }))
}

struct Link<'a> {
    channel: &'a mut ReportChannel,
    /// Where the receiver answers for a device that is not there.
    errors: Option<&'a mut ReportChannel>,
    place: u8,
    /// Where what the device says meanwhile is kept.
    heard: Option<(&'a Places, &'a mut VecDeque<Event>)>,
}

impl Link<'_> {
    /// The data of the answer; `None` if refused or not answered in time.
    fn ask(&mut self, query: Query) -> Result<Option<Vec<u8>>, ReportError> {
        self.send(query.report(self.place))
    }

    fn hear(&mut self, got: &[u8]) {
        if let Some((places, heard)) = &mut self.heard {
            heard.extend(proto::event(self.place, places, got));
        }
    }

    fn send(&mut self, request: Report) -> Result<Option<Vec<u8>>, ReportError> {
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
                    tracing::debug!(request = ?&request[..7], code, "HID++ request refused");
                    return Ok(None);
                }
                Answer::Other => self.hear(&got),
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
                if let Some(got) = read(self.channel)? {
                    if let Answer::Data(data) = proto::answer(&request, &got) {
                        return Ok(proto::version(data));
                    }
                    self.hear(&got);
                }
                if let Some(errors) = &mut self.errors
                    && read(errors)?.is_some_and(|got| proto::nobody_there(&request, &got))
                {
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
            receiver: String::new(),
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

/// How a [`Mouse`] is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Cable,
    Receiver,
    Bluetooth,
}

/// What to look for: the product ids of a model on each connection.
#[derive(Debug, Clone, Copy)]
pub struct Wanted {
    pub cable: &'static [u16],
    pub receiver: &'static [u16],
    pub bluetooth: &'static [u16],
}

/// A computer the device can go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub paired: bool,
    pub name: String,
}

/// A line kept open to a mouse. What it says by itself is never lost while
/// something else is asked.
pub struct Mouse {
    channel: ReportChannel,
    errors: Option<ReportChannel>,
    place: u8,
    pub way: Way,
    places: Places,
    dpi: u8,
    hosts: u8,
    host: u8,
    info: u8,
    heard: VecDeque<Event>,
}

/// The collections of a device connected by itself: long reports, and the
/// short ones if there are.
fn alone<'a>(device: &'a PhysicalDevice, wanted: &Wanted) -> Option<(Way, &'a HidInterface)> {
    let id = &device.product_id;
    let (way, usage) = match device.bus {
        _ if device.vendor_id != VID => return None,
        Bus::Usb if wanted.cable.contains(id) => {
            (Way::Cable, (proto::USAGE_PAGE, proto::USAGE_LONG))
        }
        Bus::BluetoothLe if wanted.bluetooth.contains(id) => {
            (Way::Bluetooth, proto::BLUETOOTH_USAGE)
        }
        _ => return None,
    };
    let long = device.interfaces.iter().find(|i| {
        (i.usage_page, i.usage) == usage
            && usize::from(i.input_len) == proto::LEN
            && usize::from(i.output_len) == proto::LEN
    });
    Some((way, long?))
}

impl Mouse {
    /// The first one there is: on the cable, behind the receiver, over
    /// Bluetooth. `None` if there is none awake. `others` are the devices
    /// met on the way behind a receiver: they are asked once.
    pub fn find(
        devices: &[PhysicalDevice],
        wanted: &Wanted,
        others: &mut Vec<Paired>,
    ) -> Result<Option<Self>, ReportError> {
        let by_itself = |way: Way| {
            let found = devices.iter().filter_map(|d| alone(d, wanted));
            found.filter(move |(w, _)| *w == way).map(|(_, long)| long)
        };
        for long in by_itself(Way::Cable) {
            if let Some(m) = Self::open(long, None, proto::ALONE, Way::Cable)? {
                return Ok(Some(m));
            }
        }
        for receiver in devices {
            let Some(found) = paired(receiver, others) else {
                continue;
            };
            let ours = |p: &Paired| p.product_ids.iter().any(|id| wanted.receiver.contains(id));
            let (mine, rest): (Vec<_>, Vec<_>) = found?.into_iter().partition(ours);
            others.extend(rest);
            let long = reports(receiver, proto::USAGE_LONG, proto::LEN);
            let short = reports(receiver, proto::USAGE_SHORT, proto::SHORT_LEN);
            if let (Some(p), Some(long)) = (mine.first(), long)
                && let Some(m) = Self::open(long, short, p.place, Way::Receiver)?
            {
                return Ok(Some(m));
            }
        }
        for long in by_itself(Way::Bluetooth) {
            if let Some(m) = Self::open(long, None, proto::ALONE, Way::Bluetooth)? {
                return Ok(Some(m));
            }
        }
        Ok(None)
    }

    fn open(
        long: &HidInterface,
        short: Option<&HidInterface>,
        place: u8,
        way: Way,
    ) -> Result<Option<Self>, ReportError> {
        let mut mouse = Self {
            channel: ReportChannel::open(long)?,
            errors: short.map(ReportChannel::open).transpose()?,
            place,
            way,
            places: Places::default(),
            dpi: 0,
            hosts: 0,
            host: 0,
            info: 0,
            heard: VecDeque::new(),
        };
        let mut link = mouse.link();
        if link.version()?.is_none_or(|(major, _)| major < 2) {
            return Ok(None);
        }
        let mut at = |id| {
            let found = link.ask(Query::Feature(id))?;
            Ok::<u8, ReportError>(found.and_then(|d| d.first().copied()).unwrap_or(0))
        };
        let places = Places {
            controls: at(feature::CONTROLS)?,
            wheel: at(feature::RATCHET_WHEEL)?,
            battery: at(feature::BATTERY_STATUS)?,
            wireless: at(feature::WIRELESS_STATUS)?,
        };
        let (dpi, hosts) = (at(feature::ADJUSTABLE_DPI)?, at(feature::HOSTS_INFO)?);
        let (host, info) = (at(feature::CHANGE_HOST)?, at(feature::DEVICE_INFO)?);
        mouse.places = places;
        (mouse.dpi, mouse.hosts) = (dpi, hosts);
        (mouse.host, mouse.info) = (host, info);
        Ok(Some(mouse))
    }

    fn link(&mut self) -> Link<'_> {
        Link {
            channel: &mut self.channel,
            errors: self.errors.as_mut(),
            place: self.place,
            heard: Some((&self.places, &mut self.heard)),
        }
    }

    /// `None` for a feature it has not got, or when it does not answer.
    fn ask(&mut self, at: u8, query: Query) -> Result<Option<Vec<u8>>, ReportError> {
        if at == 0 {
            return Ok(None);
        }
        self.link().ask(query)
    }

    /// Whether it took it. Lost over the radio at times: sent again.
    fn order(&mut self, at: u8, order: Order) -> Result<bool, ReportError> {
        for _ in 0..TRIES {
            let report = order.report(self.place);
            if at != 0 && self.link().send(report)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether it answers.
    pub fn is_awake(&mut self) -> Result<bool, ReportError> {
        Ok(self.link().version()?.is_some())
    }

    /// The next thing it says by itself, waiting for it at most `wait`.
    pub fn next(&mut self, wait: Duration) -> Result<Option<Event>, ReportError> {
        if let Some(e) = self.heard.pop_front() {
            return Ok(Some(e));
        }
        match self.channel.read_numbered(wait) {
            Ok(got) => Ok(proto::event(self.place, &self.places, &got)),
            Err(ReportError::Timeout) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether the receiver told that it came or left since the last time.
    pub fn link_change(&mut self) -> Result<Option<bool>, ReportError> {
        let Some(errors) = &mut self.errors else {
            return Ok(None);
        };
        let mut last = None;
        loop {
            match errors.read_numbered(Duration::ZERO) {
                Ok(got) => last = proto::link(self.place, &got).or(last),
                Err(ReportError::Timeout) => return Ok(last),
                Err(e) => return Err(e),
            }
        }
    }

    /// Percentage and whether it is on the cable.
    pub fn battery(&mut self) -> Result<Option<(Option<u8>, bool)>, ReportError> {
        let at = self.places.battery;
        let read = self.ask(at, Query::BatteryStatus { at })?;
        Ok(read.map(|d| (proto::battery(&d), proto::charging(&d))))
    }

    pub fn dpi(&mut self) -> Result<Option<u16>, ReportError> {
        let at = self.dpi;
        Ok(self
            .ask(at, Query::Dpi { at })?
            .and_then(|d| proto::dpi(&d)))
    }

    pub fn dpi_values(&mut self) -> Result<Option<DpiValues>, ReportError> {
        let at = self.dpi;
        let list = self.ask(at, Query::DpiList { at })?;
        Ok(list.and_then(|d| proto::dpi_values(&d)))
    }

    pub fn set_dpi(&mut self, dpi: u16) -> Result<bool, ReportError> {
        let at = self.dpi;
        self.order(at, Order::Dpi { at, dpi })
    }

    /// Whether the presses of a button come here, and the movements.
    pub fn diverted(&mut self, control: u16) -> Result<Option<(bool, bool)>, ReportError> {
        let at = self.places.controls;
        let read = self.ask(at, Query::Reporting { at, control })?;
        Ok(read.and_then(|d| proto::diverted(&d)))
    }

    pub fn divert(
        &mut self,
        control: u16,
        presses: bool,
        movement: bool,
    ) -> Result<bool, ReportError> {
        let at = self.places.controls;
        let order = Order::Divert {
            at,
            control,
            presses,
            movement,
        };
        self.order(at, order)
    }

    pub fn wheel_diverted(&mut self) -> Result<Option<bool>, ReportError> {
        let at = self.places.wheel;
        let read = self.ask(at, Query::Wheel { at })?;
        Ok(read.and_then(|d| d.first().map(|b| b & 1 != 0)))
    }

    pub fn divert_wheel(&mut self, on: bool) -> Result<bool, ReportError> {
        let at = self.places.wheel;
        self.order(at, Order::DivertWheel { at, on })
    }

    pub fn firmware(&mut self) -> Result<Option<String>, ReportError> {
        let at = self.info;
        let count = self.ask(at, Query::FirmwareCount { at })?;
        for part in 0..count.map_or(0, |d| d[0].min(8)) {
            let read = self.ask(at, Query::Firmware { at, part })?;
            if let Some(version) = read.and_then(|d| proto::firmware(&d)) {
                return Ok(Some(version));
            }
        }
        Ok(None)
    }

    /// The computers it goes between, and which is this one.
    pub fn hosts(&mut self) -> Result<Option<(Vec<Host>, u8)>, ReportError> {
        let at = self.host;
        let read = self.ask(at, Query::Hosts { at })?;
        let Some((count, now)) = read.and_then(|d| proto::hosts(&d)) else {
            return Ok(None);
        };
        let at = self.hosts;
        let mut all = Vec::new();
        for host in 0..count {
            let read = self.ask(at, Query::HostInfo { at, host })?;
            let (paired, length) = read.and_then(|d| proto::host_info(&d)).unwrap_or_default();
            let mut name = Vec::new();
            while name.len() < usize::from(length) {
                let from = name.len() as u8;
                match self.ask(at, Query::HostName { at, host, from })? {
                    // The computer and the place are repeated first.
                    Some(part) => name.extend_from_slice(&part[2..]),
                    None => break,
                }
            }
            name.truncate(usize::from(length));
            let name = String::from_utf8_lossy(&name);
            let name = name.trim_matches(['\0', ' ']).to_owned();
            all.push(Host {
                paired: paired || host == now,
                name,
            });
        }
        Ok(Some((all, now)))
    }

    /// Sends it to another computer: it leaves this one without answering.
    pub fn go_to(&mut self, host: u8) -> Result<(), ReportError> {
        let at = self.host;
        if at == 0 {
            return Ok(());
        }
        let report = Order::GoTo { at, host }.report(self.place);
        self.channel.write_numbered(&report, TIMEOUT)
    }
}

/// Logitech's own programs: while one runs, the buttons are its own.
pub fn other_programs() -> Vec<hid::ProcessInfo> {
    hid::find_processes(&[
        "logioptionsplus_agent.exe",
        "LogiOptionsMgr.exe",
        "SetPoint.exe",
    ])
}

/// Every device there is, as Windows shows them.
pub fn devices() -> Vec<PhysicalDevice> {
    hid::enumerate().map_or_else(
        |_| Vec::new(),
        |found| crate::model::group(found.interfaces),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the real devices: `cargo test -p device -- --ignored behind --nocapture`.
    #[test]
    #[ignore]
    fn behind_a_real_receiver() {
        let devices = crate::model::group(hid::enumerate().unwrap().interfaces);
        for found in devices.iter().filter_map(|d| paired(d, &[])) {
            for p in found.unwrap() {
                println!("{p:?}\n  catalogue: {:?}", p.known());
            }
        }
    }

    /// Changes each thing on a real MX Vertical and puts it back:
    /// `cargo test -p device -- --ignored real_mx --nocapture`.
    #[test]
    #[ignore]
    fn a_real_mx_vertical_takes_changes_and_gives_them_back() {
        let wanted = Wanted {
            cable: &[0xC08A],
            receiver: &[0x407B],
            bluetooth: &[0xB020],
        };
        let mut m = Mouse::find(&devices(), &wanted, &mut Vec::new())
            .unwrap()
            .expect("an MX Vertical, awake");
        println!("{:?} {:?}", m.way, m.places);
        println!("battery {:?}", m.battery().unwrap());
        println!("firmware {:?}", m.firmware().unwrap());
        let (hosts, now) = m.hosts().unwrap().expect("computers");
        let told: Vec<_> = hosts.iter().map(|h| (h.paired, h.name.len())).collect();
        println!("computers (paired, length of the name) {told:?}, here {now}");

        let values = m.dpi_values().unwrap().unwrap();
        let before = m.dpi().unwrap().unwrap();
        let other = values.nearest(before + 100);
        assert!(m.set_dpi(other).unwrap());
        let changed = m.dpi().unwrap();
        assert!(m.set_dpi(before).unwrap());
        assert_eq!((changed, m.dpi().unwrap()), (Some(other), Some(before)));
        println!("dpi {before} -> {other} -> {before}");

        for control in [0x52, 0x53, 0x56, 0xFD] {
            let (presses, movement) = m.diverted(control).unwrap().unwrap();
            assert!(m.divert(control, true, true).unwrap());
            let on = m.diverted(control).unwrap();
            assert!(m.divert(control, false, false).unwrap());
            let off = m.diverted(control).unwrap();
            assert!(m.divert(control, presses, movement).unwrap());
            assert_eq!(m.diverted(control).unwrap(), Some((presses, movement)));
            assert_eq!((on, off), (Some((true, true)), Some((false, false))));
            println!("button {control:02X}: {presses} {movement}, put back");
        }

        let before = m.wheel_diverted().unwrap().unwrap();
        assert!(m.divert_wheel(true).unwrap());
        let on = m.wheel_diverted().unwrap();
        assert!(m.divert_wheel(before).unwrap());
        assert_eq!(
            (on, m.wheel_diverted().unwrap()),
            (Some(true), Some(before))
        );
        println!("wheel: {before}, put back");
    }
}
