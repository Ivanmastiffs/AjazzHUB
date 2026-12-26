//! The Logitech G435 headset. It has no program of its own: volumes are
//! those of Windows (`sound`), looked after by a thread (`worker`). Over
//! Bluetooth Windows knows the battery; through the receiver it is asked
//! by itself, better while the headset is silent (`hub_device::g435`).

mod faders;
mod mic_test;
mod sound;
mod worker;

use crate::battery;
use crate::configurator::layout::{self, Part};
use crate::configurator::photo_view::{self, Cutout};
use crate::configurator::profile::{ColorVariant, NormRect, PhotoAsset};
use crate::devices::Notices;
use crate::launcher;
use crate::theme::palette;
use crate::ui_kit as kit;
use eframe::egui::{self, Color32, Rect, vec2};
use hub_device::g435::{self, Charge};
use hub_device::{Connection, Model};
use hub_i18n::tr;
use mic_test::{MicTest, Phase};
use worker::{Reply, Request, Worker};

const PHOTO_PNG: &[u8] = include_bytes!("../../assets/g435/g435-photo.png");
const BLUE_PNG: &[u8] = include_bytes!("../../assets/g435/g435-blue-photo.png");
const WHITE_PNG: &[u8] = include_bytes!("../../assets/g435/g435-white-photo.png");

/// The product photos (see NOTICE), without their empty margins.
pub static PHOTO: PhotoAsset = PhotoAsset {
    id: "g435",
    file_name: "g435-photo.png",
    bytes: PHOTO_PNG,
    size: [840, 1000],
    body_radius: None,
    crop: NormRect {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
    },
    colors: &[
        ColorVariant {
            id: "black",
            name: "Nero",
            swatch: [0x26, 0x28, 0x2C],
            file_name: "g435-photo.png",
            bytes: PHOTO_PNG,
            body: [0, 0, 840, 1000],
        },
        ColorVariant {
            id: "blue",
            name: "Blu e lampone",
            swatch: [0x0C, 0x6C, 0xBE],
            file_name: "g435-blue-photo.png",
            bytes: BLUE_PNG,
            body: [0, 0, 738, 887],
        },
        ColorVariant {
            id: "white",
            name: "Bianco e lilla",
            swatch: [0xE8, 0xE9, 0xEE],
            file_name: "g435-white-photo.png",
            bytes: WHITE_PNG,
            body: [0, 0, 738, 887],
        },
    ],
};

/// The photo in the colour picked, decoded once and cached.
pub fn picture(ctx: &egui::Context) -> Option<Cutout> {
    let (name, bytes) = PHOTO
        .color()
        .map_or((PHOTO.file_name, PHOTO.bytes), |c| (c.file_name, c.bytes));
    photo_view::transparent_texture(ctx, name, bytes)
}

/// From here on it counts as charged, and until it has lost a little: the
/// readings swing by one percent.
const CHARGED: u8 = 90;
const CHARGED_UNTIL: u8 = 88;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Receiver,
    Bluetooth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Speakers,
    Microphone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub percent: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    link: Link,
    speakers: Option<Level>,
    microphone: Option<Level>,
    /// Told by Windows, over Bluetooth.
    battery: Option<u8>,
    /// The default device of Windows, to play and to record.
    in_use: bool,
    /// The app made it so, and knows what was there before.
    can_go_back: bool,
}

impl State {
    fn side(&mut self, side: Side) -> &mut Option<Level> {
        match side {
            Side::Speakers => &mut self.speakers,
            Side::Microphone => &mut self.microphone,
        }
    }
}

pub struct Headset {
    worker: Worker,
    mic_test: MicTest,
    state: Option<State>,
    /// Changes that show at once, until a state that includes them.
    pending: Vec<(u64, Side, Level)>,
    seq: u64,
    /// The battery asked through the receiver.
    asked: Option<Charge>,
    /// The receiver answered that the headset is off.
    off: bool,
    /// See `CHARGED`.
    charged: bool,
}

impl Headset {
    pub fn new(ctx: &egui::Context, notices: Notices) -> Self {
        Self::with(Worker::start(ctx.clone(), notices), Some(ctx.clone()))
    }

    /// Without a context the microphone is never listened to.
    fn with(worker: Worker, ctx: Option<egui::Context>) -> Self {
        Self {
            mic_test: MicTest::new(ctx, worker.busy.clone()),
            worker,
            state: None,
            pending: Vec::new(),
            seq: 0,
            asked: None,
            off: false,
            charged: false,
        }
    }

    /// The headset on Bluetooth, or its receiver, is there.
    pub fn present(&self) -> bool {
        self.state.is_some()
    }

    pub fn connection(&self) -> Option<Connection> {
        Some(match self.state?.link {
            Link::Receiver => Connection::Receiver24G,
            Link::Bluetooth => Connection::Bluetooth,
        })
    }

    /// Whether the headset is on is known only once its battery was asked.
    pub fn status(&self) -> &'static str {
        match self.state.map(|s| s.link) {
            Some(Link::Receiver) if self.off => tr("Spente", "Off"),
            Some(Link::Receiver) if self.asked.is_some() => tr("Connesse", "Connected"),
            Some(Link::Receiver) => tr("Chiavetta collegata", "Receiver connected"),
            _ => tr("Connesse · Bluetooth", "Connected · Bluetooth"),
        }
    }

    pub fn is_off(&self) -> bool {
        self.off
    }

    pub fn battery(&self) -> Option<u8> {
        self.state?.battery.or(self.asked.map(|a| a.percent))
    }

    /// On the cable, as far as its voltage tells; not known over Bluetooth.
    pub fn charging(&self) -> bool {
        self.asked.is_some_and(|a| a.charging)
    }

    /// Needs no cable, whether there is one or not.
    pub fn charged(&self) -> bool {
        self.charged && !self.off && !self.charging() && self.asked.is_some()
    }

    /// The battery in words: always with its percentage. That it charges,
    /// the sign tells.
    pub fn battery_label(&self) -> Option<String> {
        let percent = self.battery()?;
        Some(if self.charging() {
            format!("{percent}%")
        } else if self.charged() {
            tr!("{percent}% · Carica", "{percent}% · Charged")
        } else {
            match battery::State::new(false, Some(percent))? {
                battery::State::Full => format!("{percent}%"),
                state => state.label(),
            }
        })
    }

    /// It is the default device of Windows.
    pub fn in_use(&self) -> bool {
        self.state.is_some_and(|s| s.in_use)
    }

    /// The default device, or back to the one before it.
    pub fn toggle_use(&self) {
        match self.state {
            Some(s) if !s.in_use => self.worker.send(Request::Use),
            Some(s) if s.can_go_back => self.worker.send(Request::GoBack),
            _ => {}
        }
    }

    pub fn microphone_muted(&self) -> bool {
        let microphone = self.state.and_then(|s| s.microphone);
        microphone.is_some_and(|level| level.muted)
    }

    pub fn toggle_microphone(&mut self) {
        if let Some(level) = self.state.and_then(|s| s.microphone) {
            let muted = !level.muted;
            self.set(Side::Microphone, Level { muted, ..level });
        }
    }

    /// Whether its page is on screen: changes made elsewhere show sooner.
    pub fn set_open(&self, open: bool) {
        self.worker.set_open(open);
        if !open {
            self.mic_test.stop();
        }
    }

    /// Something went wrong, in words.
    pub fn poll(&mut self) -> Option<String> {
        let mut told = None;
        while let Ok(reply) = self.worker.rx.try_recv() {
            match reply {
                Reply::State(seq, state) => self.adopt(seq, state),
                Reply::Battery(read) => self.learn(read),
                Reply::Failed(e) => told = Some(tr!("Volume: {e}", "Volume: {e}")),
                Reply::NotUsed(e) => {
                    told = Some(tr!(
                        "Dispositivo principale non cambiato: {e}",
                        "Default device not changed: {e}"
                    ));
                }
            }
        }
        if let Some(e) = self.mic_test.failure() {
            told = Some(tr!("Prova microfono: {e}", "Microphone test: {e}"));
        }
        told
    }

    fn learn(&mut self, read: Result<Charge, g435::Error>) {
        match read {
            Ok(charge) => {
                let from = if self.charged { CHARGED_UNTIL } else { CHARGED };
                self.charged = charge.percent >= from;
                self.asked = Some(charge);
                self.off = false;
            }
            // The last level stays on screen.
            Err(g435::Error::Off) => {
                if let Some(asked) = &mut self.asked {
                    asked.charging = false;
                }
                self.off = true;
            }
            // Not answered this time: what was known stays.
            Err(_) => {}
        }
    }

    fn adopt(&mut self, seq: u64, state: Option<State>) {
        // On another link, or plugged in again: maybe much later.
        if state.map(|s| s.link) != self.state.map(|s| s.link) {
            self.asked = None;
            self.off = false;
        }
        self.state = state;
        self.pending.retain(|(s, _, _)| *s > seq);
        for (_, side, level) in &self.pending {
            if let Some(shown) = self.state.as_mut().and_then(|s| s.side(*side).as_mut()) {
                *shown = *level;
            }
        }
    }

    fn set(&mut self, side: Side, level: Level) {
        let Some(shown) = self.state.as_mut().and_then(|s| s.side(side).as_mut()) else {
            return;
        };
        *shown = level;
        self.seq += 1;
        self.pending.retain(|(_, s, _)| *s != side);
        self.pending.push((self.seq, side, level));
        self.worker.send(Request::Set {
            seq: self.seq,
            side,
            level,
        });
    }

    pub fn page_ui(&mut self, ui: &mut egui::Ui) {
        let device = (Model::G435.name(), self.present() && !self.off);
        kit::page_header_with(ui, "Audio", Some(device), |ui| self.battery_tag(ui));
        let [w, h] = PHOTO.size.map(|v| v as f32);
        layout::split(ui, "g435", w / h, 1.0, |ui, part| match part {
            Part::Photo => photo(ui),
            Part::Panel => self.panel(ui),
        });
    }

    /// The battery next to the headset's name, once it is known.
    fn battery_tag(&self, ui: &mut egui::Ui) {
        const SIGN: egui::Vec2 = vec2(22.0, 11.0);
        let Some(label) = self.battery_label() else {
            return;
        };
        let Some(state) = battery::State::new(self.charging(), self.battery()) else {
            return;
        };
        let p = palette(ui);
        let green = self.charging() || self.charged();
        // The colours of the home screen.
        let (fill, ink) = match state {
            _ if green => (p.success, p.text_secondary),
            battery::State::Critical(_) => (p.error, p.error),
            battery::State::Low(_) => (p.warning, p.warning),
            _ => (p.text_secondary, p.text_secondary),
        };
        let outline = if green { fill } else { p.text_secondary };
        egui::Frame::new()
            .fill(p.raised)
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (body, _) = ui.allocate_exact_size(SIGN, egui::Sense::hover());
                    launcher::paint_battery(ui.painter(), body, state.level(), outline, fill);
                    if state == battery::State::Charging {
                        launcher::paint_bolt(ui.painter(), body, p.raised);
                    }
                    let words = egui::RichText::new(label).small();
                    ui.label(words.color(ink));
                });
            });
    }

    /// The two volumes, as tall as the page, and two buttons.
    fn panel(&mut self, ui: &mut egui::Ui) {
        const GAP: f32 = 16.0;
        /// Under the faders: the margins of the card, and enough for the
        /// column never to need its scroll bar.
        const BELOW: f32 = 36.0;
        let Some(state) = self.state else {
            return;
        };
        const BUTTON: f32 = 42.0;
        const BETWEEN: f32 = 8.0;
        const BUTTONS: f32 = 14.0 + 2.0 * BUTTON + BETWEEN;
        let room = ui.clip_rect().bottom() - ui.cursor().top() - BELOW - BUTTONS;
        let size = vec2(ui.available_width(), faders::height(room));
        let whole = vec2(size.x, size.y + BUTTONS);
        let (all, _) = ui.allocate_exact_size(whole, egui::Sense::hover());
        let column = vec2((size.x - GAP) / 2.0, size.y);
        let second = vec2(column.x + GAP, 0.0);
        for (side, level, shift) in [
            (Side::Speakers, state.speakers, vec2(0.0, 0.0)),
            (Side::Microphone, state.microphone, second),
        ] {
            let area = Rect::from_min_size(all.min + shift, column);
            if let Some(new) = faders::fader(ui, area, side, level) {
                self.set(side, new);
            }
        }
        let button = |bottom: f32| {
            let top = all.bottom() - bottom - BUTTON;
            Rect::from_min_size(egui::pos2(all.left(), top), vec2(size.x, BUTTON))
        };
        self.mic_test_ui(ui, button(BUTTON + BETWEEN), state.microphone);
        self.use_ui(ui, button(0.0), state);
    }

    fn mic_test_ui(&self, ui: &mut egui::Ui, rect: Rect, microphone: Option<Level>) {
        let phase = self.mic_test.phase();
        let (words, filled) = match phase {
            Phase::Idle | Phase::Failed(_) => {
                (tr("Prova microfono", "Test microphone").to_owned(), None)
            }
            Phase::Speak(level, left) => (tr!("Parla… {left}", "Speak… {left}"), Some(level)),
            Phase::Listen(done) => (tr("Ti riascolti…", "Playing back…").to_owned(), Some(done)),
            Phase::Nothing if microphone.is_some_and(|m| m.muted) => (
                tr("Microfono silenziato", "Microphone muted").to_owned(),
                None,
            ),
            Phase::Nothing => (tr("Non sento niente", "I hear nothing").to_owned(), None),
        };
        let what = tr(
            "Parla per 5 secondi, poi ti riascolti nelle cuffie. La registrazione non viene salvata.",
            "Speak for 5 seconds, then hear yourself in the headset. The recording is not saved.",
        );
        let icon = Some(Side::Microphone);
        if faders::action(ui, rect, icon, &words, filled, microphone.is_some(), what) {
            self.mic_test.press();
        }
    }

    fn use_ui(&self, ui: &mut egui::Ui, rect: Rect, state: State) {
        let (words, what, request) = if !state.in_use {
            (
                tr("Usa queste cuffie", "Use this headset"),
                tr(
                    "Windows usa le cuffie come audio e microfono principali.",
                    "Windows uses the headset as its main sound and microphone.",
                ),
                Some(Request::Use),
            )
        } else if state.can_go_back {
            (
                tr("Torna a prima", "Go back"),
                tr(
                    "Rimette l'audio e il microfono principali che usavi prima.",
                    "Puts back the main sound and microphone you used before.",
                ),
                Some(Request::GoBack),
            )
        } else {
            (
                tr("Cuffie in uso", "Headset in use"),
                tr(
                    "Sono già l'audio e il microfono principali di Windows.",
                    "It is already the main sound and microphone of Windows.",
                ),
                None,
            )
        };
        if faders::action(
            ui,
            rect,
            Some(Side::Speakers),
            words,
            None,
            request.is_some(),
            what,
        ) && let Some(request) = request
        {
            self.worker.send(request);
        }
    }
}

fn photo(ui: &mut egui::Ui) {
    let Some(area) = layout::photo_area(ui) else {
        return;
    };
    let Some(cut) = picture(ui.ctx()) else {
        return;
    };
    let [w, h] = PHOTO.size.map(|v| v as f32);
    // Not larger than the photo is.
    let scale = (area.width() / w).min(area.height() / h).min(1.0);
    let rect = Rect::from_center_size(area.center(), vec2(w, h) * scale);
    photo_view::remember_page_photo(ui.ctx(), rect);
    if !photo_view::photo_hidden(ui.ctx()) {
        let whole = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        ui.painter()
            .image(cut.texture.id(), rect, whole, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(percent: u8) -> Level {
        Level {
            percent,
            muted: false,
        }
    }

    fn state(link: Link, percent: u8) -> Option<State> {
        Some(State {
            link,
            speakers: Some(level(percent)),
            microphone: None,
            battery: None,
            in_use: false,
            can_go_back: false,
        })
    }

    #[test]
    fn a_change_stays_on_screen_until_a_newer_state() {
        let mut h = Headset::with(Worker::idle(), None);
        h.set(Side::Speakers, level(30));
        assert!(h.pending.is_empty(), "no headset");
        h.adopt(0, state(Link::Receiver, 80));
        h.set(Side::Microphone, level(30));
        assert!(h.pending.is_empty(), "no microphone");
        h.set(Side::Speakers, level(30));
        h.adopt(0, state(Link::Receiver, 80));
        assert_eq!(h.state, state(Link::Receiver, 30));
        h.adopt(1, state(Link::Receiver, 29));
        assert_eq!(h.state, state(Link::Receiver, 29));
    }

    #[test]
    fn a_battery_read_is_forgotten_on_another_link() {
        let mut h = Headset::with(Worker::idle(), None);
        h.adopt(0, state(Link::Receiver, 80));
        h.learn(Ok(Charge {
            percent: 60,
            charging: true,
        }));
        assert!(h.charging());
        h.learn(Err(g435::Error::NoAnswer));
        h.adopt(0, state(Link::Receiver, 70));
        assert_eq!(h.battery(), Some(60));
        h.learn(Err(g435::Error::Off));
        assert_eq!((h.battery(), h.charging()), (Some(60), false), "off");
        h.adopt(0, state(Link::Bluetooth, 70));
        assert_eq!((h.battery(), h.charging()), (None, false));
        h.learn(Err(g435::Error::Off));
        assert!(h.is_off());
        h.adopt(0, state(Link::Receiver, 70));
        assert!(!h.is_off());
        h.adopt(0, state(Link::Bluetooth, 70));
        assert_eq!(h.connection(), Some(Connection::Bluetooth));
        h.adopt(0, None);
        assert!(!h.present());
    }

    #[test]
    fn the_home_screen_always_has_the_percentage() {
        let mut h = Headset::with(Worker::idle(), None);
        h.adopt(0, state(Link::Receiver, 80));
        assert_eq!(h.battery_label(), None);
        for (percent, charging, expected) in [
            (60, false, "60%"),
            (60, true, "60%"),
            (89, false, "89%"),
            (90, false, "90% · Carica"),
            (89, false, "89% · Carica"),
            (100, false, "100% · Carica"),
            (95, true, "95%"),
            (87, false, "87%"),
            (89, false, "89%"),
            (15, false, "15% · Bassa"),
        ] {
            h.learn(Ok(Charge { percent, charging }));
            assert_eq!(h.battery_label().as_deref(), Some(expected));
            assert_eq!(h.charged(), expected.ends_with("· Carica"));
        }
        h.learn(Ok(Charge {
            percent: 100,
            charging: true,
        }));
        h.learn(Err(g435::Error::Off));
        assert_eq!(h.battery_label().as_deref(), Some("100%"), "off");
        assert!(!h.charged(), "off");
    }

    /// Clicks all over the panel: every control moves its own value only.
    #[test]
    fn every_control_of_the_panel_answers() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let both = State {
            link: Link::Receiver,
            speakers: Some(level(80)),
            microphone: Some(level(80)),
            battery: None,
            in_use: false,
            can_go_back: false,
        };
        let mut seen = [false; 6];
        for (x, y) in (0..75).flat_map(|i| [(150.0, i), (225.0, i), (75.0, i)]) {
            let mut h = Headset::with(Worker::idle(), None);
            h.adopt(0, Some(both));
            let at = egui::pos2(x, y as f32 * 8.0);
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for events in [
                vec![egui::Event::PointerMoved(at)],
                vec![button(true)],
                vec![button(false)],
                vec![egui::Event::PointerGone],
            ] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(300.0, 600.0))),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run_ui(input, |ui| h.panel(ui));
            }
            let now = h.state.unwrap();
            let (s, m) = (now.speakers.unwrap(), now.microphone.unwrap());
            let sent = h.worker.sent.as_ref().unwrap();
            let used = sent.try_iter().any(|r| r == Request::Use);
            let tested = h.mic_test.phase() != Phase::Idle;
            let changed = [
                s.percent != 80,
                s.muted,
                m.percent != 80,
                m.muted,
                tested,
                used,
            ];
            assert!(changed.iter().filter(|c| **c).count() <= 1, "{at:?}");
            for (seen, changed) in seen.iter_mut().zip(changed) {
                *seen |= changed;
            }
        }
        assert_eq!(seen, [true; 6]);
    }

    #[test]
    fn the_pictures_are_as_large_as_said() {
        let ctx = egui::Context::default();
        assert_eq!(PHOTO.colors[0].body[2..], PHOTO.size);
        for c in PHOTO.colors {
            let cut = photo_view::transparent_texture(&ctx, c.file_name, c.bytes);
            let size = cut.expect("decoded").texture.resolution();
            assert_eq!(
                size[..],
                c.body[2..].iter().map(|v| *v as usize).collect::<Vec<_>>()
            );
            // Drawn in the place of the first: the same shape.
            let shape = size[0] as f32 / size[1] as f32;
            assert!((shape / PHOTO.aspect() - 1.0).abs() < 0.02, "{}", c.id);
        }
    }
}
