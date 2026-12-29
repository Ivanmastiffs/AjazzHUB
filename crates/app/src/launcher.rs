//! Home screen: the connected devices, one at a time on a dark stage.
//! A keyboard and a mouse connected together share the stage, the keyboard
//! on the left and the mouse on the right.
//!
//! Only devices that are actually connected appear. Each one is its
//! official photo cut out from the background, floating over a soft floor
//! shadow, with the model name in large faint letters behind it and the
//! connection state below.
//!
//! Every connection is shown (cable, 2.4 GHz receiver, Bluetooth) and opens
//! the configurator; what a connection cannot send is explained where
//! changes are applied.

use crate::brand;
use crate::configurator::photo_view;
use crate::configurator::profile::{DeviceProfile, PhotoAsset};
use crate::configurator::profile_for;
use crate::devices::connection_present;
use crate::devices::logitech::g435::Headset;
use crate::devices::logitech::mx_vertical::MxVertical;
use crate::devices::tc_helicon::goxlr_mini::Goxlr;
use crate::logo;
use crate::theme::{self, palette};
use crate::tilt::{Body, Tilt};
use crate::ui_kit::{self, Icon};
use device::{Connection, Model, Snapshot};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Shadow, Vec2, pos2, vec2,
};
use i18n::tr;

/// What the user asked for on the home screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Open the configurator; the photo was drawn at this rectangle (start
    /// of the page transition).
    Configure(Rect, Model),
    Settings,
    /// Ask for support for the device with these ids (vendor, product).
    Request(u16, u16),
    /// The user picked another colour of the model.
    Color(Model, &'static str),
}

/// Carousel position, kept between frames.
#[derive(Default)]
pub struct Launcher {
    /// The stop in the middle of the stage.
    focus: usize,
    /// Which keyboard and which mouse the pair shows.
    keyboards: Side,
    mice: Side,
    /// The device whose colour picker is open.
    colors_open: Option<Model>,
    /// Returning from a device page: opacity of everything but the stage (0..1).
    pub returning: Option<f32>,
    /// Coming back here: how far the backdrop name has risen into place
    /// (0..1), which is also its opacity.
    pub rise: Option<f32>,
    /// This photo is not drawn: it is flying back from the configurator.
    pub hidden: Option<Model>,
    /// The devices in the middle as last drawn: where the photo was, and the
    /// backdrop name, which the page transition fades out after the home
    /// screen is gone.
    drawn: Vec<(Model, Rect, Backdrop)>,
    /// The carousel's glide: where it started, when, and towards which device.
    glide: Option<Glide>,
    /// Wheel movement not yet turned into a step.
    wheel: f32,
    /// When the wheel last moved the carousel.
    wheel_step_at: f64,
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: usize,
    start: f64,
}

/// One stop of the carousel. The numbers are places in the list of entries.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Stop {
    /// Keyboards on the left, mice on the right, one of each in view.
    Pair {
        keyboards: Vec<usize>,
        mice: Vec<usize>,
    },
    One(usize),
}

/// The device in view on one side of the pair, among those of its kind.
#[derive(Default)]
struct Side {
    chosen: Option<Model>,
    swap: Option<Swap>,
}

/// The change from one device to another on one side of the pair.
#[derive(Clone, Copy)]
struct Swap {
    from: Model,
    /// Downwards: the new one comes from above.
    down: bool,
    start: f64,
}

/// Which kind of device a model is, for the pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Keyboard,
    Mouse,
    Other,
}

fn family(model: Model) -> Family {
    match model {
        Model::Ak820Pro | Model::Ak33Rgb | Model::K120 => Family::Keyboard,
        Model::Aj179Pro | Model::MxVertical => Family::Mouse,
        Model::GoxlrMini | Model::G435 | Model::StreamDeck => Family::Other,
    }
}

/// The stops of the carousel. Keyboards and mice share the first one when
/// both are there; anything else, and either kind alone, goes one at a time.
fn stops(entries: &[Entry]) -> Vec<Stop> {
    let of = |wanted: Family| -> Vec<usize> {
        (0..entries.len())
            .filter(|i| entries[*i].model.is_some_and(|m| family(m) == wanted))
            .collect()
    };
    let (keyboards, mice) = (of(Family::Keyboard), of(Family::Mouse));
    if keyboards.is_empty() || mice.is_empty() {
        return (0..entries.len()).map(Stop::One).collect();
    }
    let alone = (0..entries.len())
        .filter(|i| !keyboards.contains(i) && !mice.contains(i))
        .map(Stop::One)
        .collect::<Vec<_>>();
    let mut out = vec![Stop::Pair { keyboards, mice }];
    out.extend(alone);
    out
}

/// Where a device is drawn.
#[derive(Clone, Copy)]
struct Spot {
    /// The part of the stage it has.
    cell: Rect,
    /// Largest photo.
    room: Vec2,
    /// Stops from the centre (0 = in the middle of the stage).
    offset: f32,
    /// While one device takes the place of another on its side of the pair:
    /// how far above or below its place it is (-1..1), 0 at rest.
    aside: f32,
}

/// Height of the centre of the devices, as a part of the stage: under the
/// symbol of the maker and the name.
const MIDDLE: f32 = 0.52;
/// The keyboard's part of the stage in the pair; the mouse has the rest.
const KEYBOARD_SHARE: f32 = 0.62;
/// Change of device on one side of the pair (s).
const SWAP: f32 = 0.36;

/// Carousel glide duration (s).
const GLIDE: f32 = 0.42;
/// Wheel movement for one step (points; one notch is about 50).
const WHEEL_STEP: f32 = 40.0;
/// Least time between two wheel steps, so a fast spin or a touchpad
/// fling moves one device at a time.
const WHEEL_PAUSE: f64 = 0.16;

/// Ease in and out (quintic smoothstep): no jolt at either end.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// A large backdrop name, at rest.
#[derive(Clone)]
pub struct Backdrop {
    /// One line, or two for a long name.
    lines: Vec<String>,
    size: f32,
    /// Size its letters are prepared at, see [`letters_size`].
    letters: f32,
    /// Bottom centre of the text box.
    bottom: Pos2,
    alpha: (f32, f32),
    /// The symbol of the maker behind the device, its opacity and the stage
    /// it is on.
    symbol: Option<(Model, logo::Place, f32, Rect)>,
    /// Colour of the stage: the letters cover the symbol with it.
    behind: Color32,
}

/// Distance between the two lines of a name, in sizes of its letters.
const LINE: f32 = 0.9;

/// The lines a name is written on, centred over the device, and the size of
/// its letters. `space` is how wide the lines may be, and how tall the room
/// between the top of the maker's symbol and the photo is. A name that would be
/// small on one line goes on two.
fn name_lines(name: &str, photo: Vec2, space: Vec2) -> (Vec<String>, f32) {
    // Sized as for a keyboard-wide product, so a narrow device (a mouse)
    // gets a name as large as the others.
    let wanted = (photo.x.max(photo.y * 1.8) * 0.19).clamp(44.0, 190.0);
    // A capital is about 0.66 of its size wide and 0.7 tall.
    let fits = |longest: usize, lines: f32| {
        let wide = space.x * 0.94 / (0.66 * longest.max(1) as f32);
        let tall = space.y * 0.88 / (0.7 + LINE * (lines - 1.0));
        wanted.min(wide).min(tall).max(12.0)
    };
    let long = |s: &str| s.chars().count();
    let single = fits(long(name), 1.0);
    let split = name
        .match_indices(' ')
        .map(|(i, _)| (&name[..i], &name[i + 1..]))
        .min_by_key(|(a, b)| long(a).max(long(b)));
    if let Some((a, b)) = split {
        let double = fits(long(a).max(long(b)), 2.0);
        // Two lines only when they make it clearly larger.
        if single < wanted * 0.6 && double > single * 1.2 {
            return (vec![a.to_owned(), b.to_owned()], double);
        }
    }
    (vec![name.to_owned()], single)
}

/// Size to prepare the letters of a name shown at up to `size`. While the
/// carousel glides the name changes size on every frame: laid out anew each
/// time, its large letters fill egui's font texture, and the window freezes
/// whenever that grows. They are laid out once instead, then scaled down;
/// the steps keep the sizes few while the window is resized too.
fn letters_size(size: f32) -> f32 {
    const STEP: f32 = 16.0;
    (size / STEP).ceil() * STEP
}

/// One connected device as shown on the home screen.
struct Entry {
    title: String,
    connection: String,
    link: Connection,
    battery: Option<u8>,
    /// The model its pages are for; none when there are none.
    model: Option<Model>,
    profile: Option<&'static DeviceProfile>,
    /// A device Cygnus will support: shown for its looks only, never
    /// connected, never opened.
    coming: bool,
}

impl Entry {
    fn photo(&self) -> Option<&'static PhotoAsset> {
        self.model
            .map(crate::configurator::photo_of)
            .or_else(|| self.profile.map(|p| &p.photo))
    }

    /// Width / height of its photo.
    fn aspect(&self, ctx: &egui::Context) -> f32 {
        self.texture(ctx).as_ref().map_or(2.4, |t| {
            let [w, h] = t.texture.resolution();
            w as f32 / h.max(1) as f32
        })
    }

    fn texture(&self, ctx: &egui::Context) -> Option<photo_view::Cutout> {
        match self.model {
            Some(model) => crate::configurator::cutout_of(ctx, model),
            None => photo_view::cutout_texture(ctx, self.photo()?),
        }
    }

    /// "AK820 PRO", "LOGITECH G435": for the large backdrop name, the model
    /// without the AJAZZ brand.
    fn backdrop_name(&self) -> String {
        self.title
            .strip_prefix("AJAZZ ")
            .unwrap_or(&self.title)
            .to_uppercase()
    }

    /// A keyboard or a mouse that never comes without its cable.
    fn cable_only(&self) -> bool {
        self.profile.is_some_and(|p| p.model.wired_only())
    }
}

/// Connected devices, one entry per product: the same keyboard reachable
/// on several links is one entry, the most capable link wins (cable, then
/// receiver, then Bluetooth). The battery level is kept from any link.
fn entries(snapshot: &Snapshot) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for device in snapshot.recognised().filter(|d| connection_present(d)) {
        let Some(r) = device.recognition.as_ref() else {
            continue;
        };
        let battery = device
            .telemetry
            .as_ref()
            .and_then(|t| t.bluetooth.as_ref())
            .and_then(|b| b.battery_percent)
            // The mouse's receiver reports it in its status.
            .or_else(|| {
                (r.connection == Connection::Receiver24G)
                    .then(|| device::link::battery(&device.device.key))
                    .flatten()
            });
        let entry = Entry {
            title: r.title.clone(),
            connection: r.connection.to_string(),
            link: r.connection,
            battery,
            model: r.model.filter(|m| profile_for(*m).is_some()),
            profile: r.model.and_then(profile_for),
            coming: false,
        };
        match out.iter_mut().find(|e| e.title == entry.title) {
            Some(existing) => {
                let battery = existing.battery.or(entry.battery);
                if link_rank(entry.link) < link_rank(existing.link) {
                    *existing = entry;
                }
                existing.battery = battery;
            }
            None => out.push(entry),
        }
    }
    out
}

/// The GoXLR Mini, found through GoXLR Utility and not in the snapshot.
fn goxlr_entry() -> Entry {
    Entry {
        title: Model::GoxlrMini.name().to_owned(),
        connection: Connection::UsbCable.to_string(),
        link: Connection::UsbCable,
        battery: None,
        model: Some(Model::GoxlrMini),
        profile: None,
        coming: false,
    }
}

/// The Stream Deck, looked for by its own module.
fn streamdeck_entry() -> Entry {
    Entry {
        title: crate::devices::elgato::stream_deck::title(),
        connection: Connection::UsbCable.to_string(),
        link: Connection::UsbCable,
        battery: None,
        model: Some(Model::StreamDeck),
        profile: None,
        coming: false,
    }
}

/// The headset, found among the audio devices of Windows.
fn headset_entry(headset: &Headset) -> Option<Entry> {
    let link = headset.connection()?;
    Some(Entry {
        title: Model::G435.name().to_owned(),
        connection: link.to_string(),
        link,
        battery: headset.battery(),
        model: Some(Model::G435),
        profile: None,
        coming: false,
    })
}

/// The MX Vertical, looked for by its own module also behind its receiver.
fn vertical_entry(mouse: &MxVertical) -> Option<Entry> {
    let link = mouse.connection()?;
    Some(Entry {
        title: Model::MxVertical.name().to_owned(),
        connection: link.to_string(),
        link,
        battery: mouse.battery(),
        model: Some(Model::MxVertical),
        profile: None,
        coming: false,
    })
}

/// Names of the devices announced as coming; none now.
const COMING: &[&str] = &[];

/// Devices not supported yet, after the connected ones; one that is
/// connected already has its own entry.
fn coming_entries(connected: &[Entry]) -> Vec<Entry> {
    let mut out: Vec<Entry> = COMING
        .iter()
        .map(|title| Entry {
            title: (*title).to_owned(),
            connection: String::new(),
            // Never used for a coming device.
            link: Connection::Other,
            battery: None,
            model: None,
            profile: None,
            coming: true,
        })
        .collect();
    out.retain(|c| !connected.iter().any(|e| e.title.starts_with(&c.title)));
    out
}

/// Preference between links of the same device: lower is more capable.
fn link_rank(link: Connection) -> u8 {
    match link {
        Connection::UsbCable => 0,
        Connection::Bluetooth => 2,
        _ => 1,
    }
}

/// True when `model` is connected (any link).
pub fn model_present(snapshot: Option<&Snapshot>, model: Model) -> bool {
    snapshot.is_some_and(|s| {
        entries(s)
            .iter()
            .any(|e| e.profile.is_some_and(|p| p.model == model))
    })
}

impl Launcher {
    /// Puts `model` in the middle, for the next time this screen shows.
    pub fn focus_on(&mut self, snapshot: Option<&Snapshot>, model: Model) {
        let Some(entries) = snapshot.map(entries) else {
            return;
        };
        match family(model) {
            Family::Keyboard => self.keyboards = Side::showing(model),
            Family::Mouse => self.mice = Side::showing(model),
            Family::Other => {}
        }
        let Some(place) = entries.iter().position(|e| e.model == Some(model)) else {
            // A mouse its own module looks for is with the keyboards, first.
            if family(model) == Family::Mouse {
                self.focus = 0;
                self.glide = None;
            }
            return;
        };
        let stop = stops(&entries).iter().position(|s| match s {
            Stop::Pair { keyboards, mice } => keyboards.contains(&place) || mice.contains(&place),
            Stop::One(i) => *i == place,
        });
        if let Some(stop) = stop {
            self.focus = stop;
            self.glide = None;
        }
    }

    /// The carousel's position (device index, fractional while gliding).
    /// A new target starts a glide from wherever it is now, so a change in
    /// mid-glide carries on smoothly.
    fn position(&mut self, ctx: &egui::Context, n: usize) -> f32 {
        let now = ctx.input(|i| i.time);
        let duration = f64::from(crate::theme::anim(GLIDE));
        let at = |g: &Glide| {
            let t = if duration > 0.0 {
                ((now - g.start) / duration) as f32
            } else {
                1.0
            };
            g.from + (g.to as f32 - g.from) * ease(t)
        };
        let target = self.focus.min(n - 1);
        match self.glide {
            None => {
                self.glide = Some(Glide {
                    from: target as f32,
                    to: target,
                    start: now,
                });
            }
            Some(g) if g.to != target => {
                self.glide = Some(Glide {
                    from: at(&g),
                    to: target,
                    start: now,
                });
            }
            _ => {}
        }
        let g = self.glide.expect("set above");
        if now - g.start < duration {
            ctx.request_repaint();
        }
        at(&g)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        // A GoXLR Mini may be there too (it is not in the snapshot).
        goxlr: &Goxlr,
        headset: &Headset,
        vertical: &MxVertical,
        // The keys of a Stream Deck, if one is there.
        streamdeck: Option<&crate::devices::elgato::stream_deck::Shown>,
        screen: photo_view::Screen,
    ) -> Option<Action> {
        let p = palette(ui);
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, p.stage);
        if let Some(fade) = self.returning {
            ui.multiply_opacity(fade);
        }
        let mut action = None;

        // Top bar: logo on the left, settings on the right.
        let bar = Rect::from_min_size(full.min, vec2(full.width(), 72.0));
        brand::paint_logo(ui, bar.left() + 32.0, bar.center().y, 28.0);
        let gear =
            Rect::from_center_size(pos2(bar.right() - 44.0, bar.center().y), vec2(36.0, 36.0));
        if icon_button(
            ui,
            gear,
            Icon::Sliders,
            tr("Impostazioni", "Settings"),
            "gear",
        )
        .clicked()
        {
            action = Some(Action::Settings);
        }

        let stage = Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max);
        let Some(snapshot) = snapshot else {
            message(
                ui,
                stage,
                tr("Ricerca periferiche…", "Looking for devices…"),
                None,
                true,
            );
            return action;
        };
        if let Some(ids) = request_button(ui, gear, snapshot, &vertical.others()) {
            action = Some(Action::Request(ids.0, ids.1));
        }
        let mut entries = entries(snapshot);
        if goxlr.present() {
            entries.push(goxlr_entry());
        }
        entries.extend(vertical_entry(vertical));
        entries.extend(headset_entry(headset));
        if streamdeck.is_some() {
            entries.push(streamdeck_entry());
        }
        if entries.is_empty() {
            message(
                ui,
                stage,
                tr("Nessuna periferica connessa", "No device connected"),
                Some(tr(
                    "Collega una periferica supportata con il cavo USB, il ricevitore 2.4 GHz o il Bluetooth, e accendila.",
                    "Connect a supported device with the USB cable, the 2.4 GHz receiver or Bluetooth, and switch it on.",
                )),
                false,
            );
            return action;
        }
        // Coming devices after the connected ones, for their looks only.
        entries.extend(coming_entries(&entries));

        let stops = stops(&entries);
        let n = stops.len();
        self.focus = self.focus.min(n - 1);
        if n > 1 && !ui.ctx().egui_wants_keyboard_input() {
            ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowLeft) {
                    self.focus = self.focus.saturating_sub(1);
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    self.focus = (self.focus + 1).min(n - 1);
                }
            });
        }
        // The wheel over the stage: down or right for the next device.
        let over_stage = ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| stage.contains(p));
        if n > 1 && over_stage && self.colors_open.is_none() {
            let (delta, now) = ui.input(|i| {
                let delta: Vec2 = i
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                            egui::MouseWheelUnit::Point => *delta,
                            egui::MouseWheelUnit::Line => *delta * 50.0,
                            egui::MouseWheelUnit::Page => *delta * WHEEL_STEP,
                        }),
                        _ => None,
                    })
                    .fold(Vec2::ZERO, |a, b| a + b);
                (delta, i.time)
            });
            self.wheel += delta.y + delta.x;
            if self.wheel.abs() >= WHEEL_STEP && now - self.wheel_step_at >= WHEEL_PAUSE {
                if self.wheel < 0.0 {
                    self.focus = (self.focus + 1).min(n - 1);
                } else {
                    self.focus = self.focus.saturating_sub(1);
                }
                self.wheel = 0.0;
                self.wheel_step_at = now;
            } else if delta == Vec2::ZERO && now - self.wheel_step_at > 0.4 {
                self.wheel = 0.0;
            }
        }
        let position = self.position(ui.ctx(), n);
        let tilt = crate::tilt::follow(ui.ctx(), stage);

        // Neighbours first, the stop in focus last (on top).
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| {
            let da = (*a as f32 - position).abs();
            let db = (*b as f32 - position).abs();
            db.total_cmp(&da)
        });
        self.drawn.clear();
        for i in order {
            let offset = i as f32 - position;
            if offset.abs() > 1.8 {
                continue;
            }
            let in_focus = i == self.focus;
            // Which devices, and where.
            let mut spots: Vec<(usize, Spot)> = Vec::new();
            // Where the arrows of each side of the pair go.
            let mut arrows = [Pos2::ZERO; 2];
            match &stops[i] {
                Stop::One(e) => spots.push((
                    *e,
                    Spot {
                        cell: stage,
                        room: vec2((stage.width() * 0.58).min(1100.0), stage.height() * 0.46),
                        offset,
                        aside: 0.0,
                    },
                )),
                Stop::Pair { keyboards, mice } => {
                    let (left, right) = stage.split_left_right_at_fraction(KEYBOARD_SHARE);
                    let keyboards = self.keyboards.shown(ui.ctx(), &entries, keyboards);
                    let mice = self.mice.shown(ui.ctx(), &entries, mice);
                    let room = vec2((left.width() * 0.86).min(1100.0), stage.height() * 0.46);
                    // As tall as the keyboard, so the two names and the two
                    // lines below are level.
                    let height: f32 = keyboards
                        .iter()
                        .map(|(e, aside)| {
                            let tall = (room.x / entries[*e].aspect(ui.ctx())).min(room.y);
                            tall * (1.0 - aside.abs())
                        })
                        .sum();
                    let beside = vec2(right.width() * 0.8, height);
                    let middle = stage.top() + stage.height() * MIDDLE;
                    let sides = [(left, room, &keyboards), (right, beside, &mice)];
                    arrows = sides.map(|(cell, room, shown)| {
                        let half = shown.last().map_or(0.0, |(e, _)| {
                            room.x.min(room.y * entries[*e].aspect(ui.ctx())) / 2.0
                        });
                        pos2(cell.center().x + half + 32.0, middle)
                    });
                    for (cell, room, shown) in [(left, room, keyboards), (right, beside, mice)] {
                        for (e, aside) in shown {
                            let spot = Spot {
                                cell,
                                room,
                                offset,
                                aside,
                            };
                            spots.push((e, spot));
                        }
                    }
                }
            }
            for (e, spot) in spots {
                let entry = &entries[e];
                let (click, drawn, backdrop, palette_at) = device(
                    ui,
                    stage,
                    entry,
                    e,
                    in_focus,
                    spot,
                    tilt,
                    screen,
                    goxlr,
                    headset,
                    vertical,
                    streamdeck,
                    in_focus && entry.model.is_some() && self.hidden == entry.model,
                    self.rise.unwrap_or(1.0),
                );
                if in_focus
                    && let (Some(at), Some(photo), Some(model)) =
                        (palette_at, entry.photo(), entry.model)
                {
                    let button = icon_button(
                        ui,
                        at,
                        Icon::Palette,
                        tr("Colore", "Colour"),
                        ("palette", e),
                    );
                    let mut open = self.colors_open == Some(model);
                    let was = open;
                    if button.clicked() {
                        open = !open;
                    }
                    if open && let Some(color) = color_picker(ui, at, photo, &mut open) {
                        action = Some(Action::Color(model, color));
                    }
                    if open != was {
                        self.colors_open = open.then_some(model);
                    }
                }
                if in_focus && let Some(model) = entry.model {
                    self.drawn.push((model, drawn, backdrop));
                }
                if click.is_some() {
                    self.colors_open = None;
                }
                match click {
                    Some(DeviceClick::Open(at)) if in_focus => {
                        if let Some(model) = entry.model {
                            action = Some(Action::Configure(at, model));
                        }
                    }
                    Some(_) => self.focus = i,
                    None => {}
                }
            }
            // Other keyboards, other mice: each side changes on its own.
            if let Stop::Pair { keyboards, mice } = &stops[i]
                && in_focus
                && offset.abs() < 0.01
            {
                for (at, side, places) in [
                    (arrows[0], &mut self.keyboards, keyboards),
                    (arrows[1], &mut self.mice, mice),
                ] {
                    if side.buttons(ui, &entries, places, at) {
                        self.colors_open = None;
                    }
                }
            }
        }

        // The picker goes with its device.
        if self
            .colors_open
            .is_some_and(|m| self.photo_rect(m).is_none())
        {
            self.colors_open = None;
        }

        if n > 1 {
            // One on each side of the stage.
            let place = |x: f32| {
                let centre = pos2(x, stage.top() + stage.height() * MIDDLE);
                Rect::from_center_size(centre, vec2(40.0, 40.0))
            };
            let left = place(stage.left() + 44.0);
            let right = place(stage.right() - 44.0);
            let previous = tr("Precedente", "Previous");
            if self.focus > 0
                && icon_button(ui, left, Icon::ChevronLeft, previous, "back").clicked()
            {
                self.focus -= 1;
            }
            let next = tr("Successiva", "Next");
            if self.focus + 1 < n
                && icon_button(ui, right, Icon::ChevronRight, next, "forward").clicked()
            {
                self.focus += 1;
            }
        }
        action
    }
}

impl Side {
    fn showing(model: Model) -> Self {
        Self {
            chosen: Some(model),
            swap: None,
        }
    }

    /// The device in view among `places`: the chosen one, or the first when
    /// that has left.
    fn place(&self, entries: &[Entry], places: &[usize]) -> usize {
        places
            .iter()
            .copied()
            .find(|i| self.chosen.is_some() && entries[*i].model == self.chosen)
            .unwrap_or(places[0])
    }

    /// The devices to draw on this side, each with how far it is from its
    /// place: one at rest, two while one takes the place of the other.
    fn shown(
        &mut self,
        ctx: &egui::Context,
        entries: &[Entry],
        places: &[usize],
    ) -> Vec<(usize, f32)> {
        let now = self.place(entries, places);
        let Some(swap) = self.swap else {
            return vec![(now, 0.0)];
        };
        let duration = theme::anim(SWAP);
        let t = if duration > 0.0 {
            (ctx.input(|i| i.time) - swap.start) as f32 / duration
        } else {
            1.0
        };
        let before = places
            .iter()
            .copied()
            .find(|i| entries[*i].model == Some(swap.from) && *i != now);
        let (Some(before), true) = (before, t < 1.0) else {
            self.swap = None;
            return vec![(now, 0.0)];
        };
        ctx.request_repaint();
        let way = if swap.down { -1.0 } else { 1.0 };
        let e = ease(t);
        vec![(before, -way * e), (now, way * (1.0 - e))]
    }

    /// The two arrows beside the device, one above the other, when there are others of its kind;
    /// true when one was clicked.
    fn buttons(
        &mut self,
        ui: &mut egui::Ui,
        entries: &[Entry],
        places: &[usize],
        centre: Pos2,
    ) -> bool {
        if places.len() < 2 {
            return false;
        }
        let now = self.place(entries, places);
        let at = places.iter().position(|i| *i == now).unwrap_or(0);
        let arrow = |y: f32| Rect::from_center_size(centre + vec2(0.0, y), Vec2::splat(40.0));
        let mut next = None;
        if icon_button(
            ui,
            arrow(-24.0),
            Icon::ChevronUp,
            tr("Precedente", "Previous"),
            ("up", places[0]),
        )
        .clicked()
        {
            next = Some(((at + places.len() - 1) % places.len(), false));
        }
        if icon_button(
            ui,
            arrow(24.0),
            Icon::ChevronDown,
            tr("Successiva", "Next"),
            ("down", places[0]),
        )
        .clicked()
        {
            next = Some(((at + 1) % places.len(), true));
        }
        let Some((next, down)) = next else {
            return false;
        };
        self.swap = entries[now].model.map(|from| Swap {
            from,
            down,
            start: ui.input(|i| i.time),
        });
        self.chosen = entries[places[next]].model;
        ui.ctx().request_repaint();
        true
    }
}

enum DeviceClick {
    /// Click on the focused device, drawn at this rectangle.
    Open(Rect),
    /// Click on a device that is not the focused one.
    Focus,
}

/// Draws one device in its `spot`.
/// `rise` (0..1) lifts the backdrop name into place when coming back here.
#[allow(clippy::too_many_arguments)]
fn device(
    ui: &mut egui::Ui,
    stage: Rect,
    entry: &Entry,
    index: usize,
    // In the stop in focus: only there its palette can be a button.
    in_focus: bool,
    spot: Spot,
    tilt: Tilt,
    screen: photo_view::Screen,
    goxlr: &Goxlr,
    headset: &Headset,
    vertical: &MxVertical,
    streamdeck: Option<&crate::devices::elgato::stream_deck::Shown>,
    hide_photo: bool,
    rise: f32,
) -> (Option<DeviceClick>, Rect, Backdrop, Option<Rect>) {
    let p = palette(ui);
    let Spot {
        cell,
        room,
        offset,
        aside,
        ..
    } = spot;
    let distance = offset.abs().min(1.0);
    let scale = 1.0 - 0.42 * distance;
    let opacity = (1.0 - 0.7 * distance) * (1.0 - aside.abs());

    let texture = entry.texture(ui.ctx());
    let aspect = entry.aspect(ui.ctx());
    let base_width = room.x.min(room.y * aspect);
    let photo_size = vec2(base_width, base_width / aspect) * scale;
    let centre = pos2(
        cell.center().x + offset * stage.width(),
        stage.top() + stage.height() * (MIDDLE + 0.4 * aside),
    );
    let photo_rect = Rect::from_center_size(centre, photo_size);

    let id = Id::unique(("launcher-device", index));
    let response = ui.interact(photo_rect.expand(8.0), id, Sense::click());
    let focused = distance < 0.01 && aside == 0.0;
    let openable = entry.model.is_some();
    let clickable = aside == 0.0 && (!focused || openable);
    if response.hovered() && clickable {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hover = ui.ctx().animate_bool_with_time(
        id.with("hover"),
        response.hovered() && clickable,
        crate::theme::anim(0.18),
    );
    // Devices without a configurator stay dimmer.
    let presence = if openable { 1.0 } else { 0.72 };
    let alpha = opacity * presence;

    let painter = ui.painter_at(stage);

    // Large model name behind the device: the foot of the letters is hidden
    // by the product, as if it rose from behind it, in a light shade.
    // Laid out as at rest, so that the lines do not change while it glides.
    let photo_top = stage.height() * MIDDLE - photo_size.y / scale / 2.0;
    let space = vec2(cell.width(), stage.top() + photo_top - logo::line(stage));
    let (lines, at_rest) = name_lines(&entry.backdrop_name(), photo_size / scale, space);
    let letters = letters_size(at_rest);
    let name_size = at_rest * scale;
    let (top_alpha, foot_alpha) = if ui.visuals().dark_mode {
        (0.94, 0.30)
    } else {
        (0.86, 0.26)
    };
    let backdrop = Backdrop {
        lines,
        size: name_size,
        letters,
        // Bottom of the text box = baseline + descent: with 0.34 em the
        // baseline is just under the photo's top edge.
        bottom: pos2(centre.x, photo_rect.top() + name_size * 0.34),
        alpha: (
            (top_alpha + 0.06 * hover) * opacity,
            (foot_alpha + 0.03 * hover) * opacity,
        ),
        symbol: entry.model.map(|m| {
            let at = logo::place(stage, centre.x, scale);
            (m, at, opacity * (1.0 + 0.3 * hover), stage)
        }),
        behind: p.stage,
    };
    // Coming back to this page the name rises from behind the device. While
    // it moves it is cut at the photo's top edge: the photo may still be
    // fading in, and the name must not show through it.
    if rise < 1.0 {
        let mut above = stage;
        above.max.y = photo_rect.top() + name_size * 0.12;
        // Its own opacity, not the page fade on top of it.
        let mut name = painter.with_clip_rect(above);
        name.set_opacity(rise);
        backdrop.paint(&name, p.text, 1.0 - rise, 1.0);
    } else {
        backdrop.paint(&painter, p.text, 0.0, 1.0);
    }

    // Floor shadow, then the product, slightly lifted on hover.
    let lift = 1.0 + 0.02 * hover;
    let drawn = Rect::from_center_size(centre - vec2(0.0, 4.0 * hover), photo_size * lift);
    let shadow_alpha: f32 = if ui.visuals().dark_mode { 200.0 } else { 70.0 };
    let floor = Rect::from_center_size(
        pos2(centre.x, drawn.bottom() - photo_size.y * 0.02),
        vec2(photo_size.x * 0.84, photo_size.y * 0.08),
    );
    // Hidden while the page transition draws it in flight.
    let mut photo = painter.clone();
    if hide_photo {
        photo.set_opacity(0.0);
    }
    photo.add(
        Shadow {
            offset: [0, 14],
            // Blurred more than it is tall, it shows dark lines.
            blur: (34.0 * scale).min(floor.height() * 0.9) as u8,
            spread: 0,
            color: Color32::from_black_alpha((shadow_alpha * alpha) as u8),
        }
        .as_shape(floor, CornerRadius::same(60)),
    );
    // Only the device in the centre leans, once it has arrived there.
    let tilt = tilt.scaled(ui.ctx().animate_bool_with_time(
        id.with("tilt"),
        focused,
        crate::theme::anim(0.25),
    ));
    match texture {
        // As on its pages, with its faders where they are.
        _ if entry.model == Some(Model::GoxlrMini) && goxlr.is_drawn() => {
            let mut faded = photo.clone();
            faded.multiply_opacity(opacity);
            goxlr.paint(&faded, drawn, tilt, focused);
        }
        Some(cut) => {
            tilt.photo(
                &photo,
                cut.texture.id(),
                drawn,
                entry.photo().map_or(Body::Slab, PhotoAsset::body),
                focused,
                // Dimmed, not see-through: only the carousel fade is alpha.
                Color32::from_gray((255.0 * presence) as u8).gamma_multiply(opacity),
            );
            if entry.model == Some(Model::StreamDeck)
                && let Some(keys) = streamdeck
            {
                let mut faded = photo.clone();
                faded.multiply_opacity(opacity);
                keys.paint(&faded, drawn, tilt);
            }
            // The display shows its content, never the photo's screen.
            if let Some(profile) = entry.profile {
                let m = cut.mapping(&profile.photo, drawn);
                let mut faded = photo.clone();
                faded.multiply_opacity(opacity);
                for e in profile
                    .elements
                    .iter()
                    .filter(|e| e.kind == crate::configurator::profile::ElementKind::Display)
                {
                    photo_view::paint_leaning_screen(&faded, &m, e, screen, tilt);
                }
            }
        }
        None => {
            let icon = Rect::from_center_size(drawn.center(), Vec2::splat(drawn.height() * 0.5));
            ui_kit::paint_icon(
                &photo,
                icon,
                if entry.model == Some(Model::GoxlrMini) {
                    Icon::Sliders
                } else {
                    Icon::Keyboard
                },
                p.text_muted.gamma_multiply(alpha),
            );
        }
    }

    // Connection and battery under the device; the device itself is the
    // button (no name repeated, no "Configura"). The palette at the end
    // picks the colour, when the model comes in more than one.
    // The palette stays in the line while the carousel moves, so it glides
    // and fades with it; it is a button only at rest in the centre.
    let colors = entry.photo().is_some_and(|photo| photo.colors.len() > 1);
    let mut palette_at = None;
    if opacity > 0.4 {
        let text_alpha = ((opacity - 0.4) / 0.6).clamp(0.0, 1.0);
        // From the photo's resting place: the hover lift moves the photo only.
        let y = photo_rect.bottom() + 40.0 * scale;
        let (status, dot) = if entry.coming {
            (tr("In arrivo", "Coming soon").to_owned(), p.text_muted)
        } else if entry.cable_only() {
            (
                tr("Connessa · Solo cavo", "Connected · Wired only").to_owned(),
                p.success,
            )
        } else if entry.model == Some(Model::G435) {
            let dot = if headset.is_off() {
                p.text_muted
            } else {
                p.success
            };
            (headset.status().to_owned(), dot)
        } else if entry.model == Some(Model::MxVertical) {
            let dot = if vertical.is_asleep() {
                p.text_muted
            } else {
                p.success
            };
            (vertical.status().to_owned(), dot)
        } else if openable {
            (tr("Connessa", "Connected").to_owned(), p.success)
        } else {
            (
                tr!(
                    "{} · configurazione non disponibile",
                    "{} · configuration not available",
                    entry.connection
                ),
                p.text_muted,
            )
        };
        let text_color = p.text_secondary.gamma_multiply(text_alpha);
        let font = egui::FontId::proportional(13.0);
        let galley = painter.layout_no_wrap(status, font.clone(), text_color);
        let charging = entry.link == Connection::UsbCable
            || (entry.model == Some(Model::G435) && headset.charging())
            || (entry.model == Some(Model::MxVertical) && vertical.charging());
        let battery = crate::battery::State::new(charging, entry.battery)
            .filter(|_| !entry.coming && !entry.model.is_some_and(Model::wired_only))
            .map(|s| {
                let color = match s {
                    crate::battery::State::Low(_) => p.warning.gamma_multiply(text_alpha),
                    crate::battery::State::Critical(_) => p.error.gamma_multiply(text_alpha),
                    _ => text_color,
                };
                let own = match entry.model {
                    Some(Model::G435) => headset.battery_label(),
                    Some(Model::MxVertical) => vertical.battery_label(),
                    _ => None,
                };
                let label = own.unwrap_or_else(|| s.label());
                (s, painter.layout_no_wrap(label, font, color))
            });
        // Dot · status · battery icon · percentage, centred as one line.
        const GAP: f32 = 22.0;
        const BATTERY: Vec2 = vec2(22.0, 11.0);
        let mut width = 14.0 + galley.size().x;
        if let Some((_, pct)) = &battery {
            width += GAP + BATTERY.x + 6.0 + pct.size().x;
        }
        const PALETTE: f32 = 30.0;
        if colors {
            width += 12.0 + PALETTE;
        }
        // Dot and battery are centred on the letters (cap height above the
        // baseline), not on the text box, which has more room above them.
        let mid = y + cap_middle(&galley);
        let mut x = centre.x - width / 2.0;
        painter.circle_filled(pos2(x + 4.0, mid), 3.5, dot.gamma_multiply(text_alpha));
        x += 14.0;
        let status_w = galley.size().x;
        painter.galley(pos2(x, y), galley, Color32::WHITE);
        x += status_w;
        if let Some((state, pct)) = battery {
            use crate::battery::State;
            x += GAP;
            let body = Rect::from_min_size(pos2(x, mid - BATTERY.y / 2.0), BATTERY);
            let fill = match state {
                State::Critical(_) => p.error,
                State::Low(_) => p.warning,
                State::Charging | State::Full => p.success,
                State::Good(_) => p.text_secondary,
            };
            // The whole sign of the headset is green while it charges (with
            // the bolt) and when it is charged (without).
            let green =
                entry.model == Some(Model::G435) && (state == State::Charging || headset.charged());
            let fill = if green { p.success } else { fill }.gamma_multiply(text_alpha);
            let outline = if green { fill } else { text_color };
            paint_battery(&painter, body, state.level(), outline, fill);
            if state == State::Charging {
                paint_bolt(&painter, body, p.stage);
            }
            x += BATTERY.x + 6.0;
            let pct_w = pct.size().x;
            painter.galley(pos2(x, y), pct, Color32::WHITE);
            x += pct_w;
        }
        if colors {
            let at =
                Rect::from_center_size(pos2(x + 12.0 + PALETTE / 2.0, mid), Vec2::splat(PALETTE));
            // The device leaving the focus is still near the centre at first:
            // drawn as an icon from the first frame, so it never blinks.
            if in_focus && offset.abs() < 0.05 && aside == 0.0 {
                palette_at = Some(at);
            } else {
                ui_kit::paint_icon(
                    &painter,
                    Rect::from_center_size(at.center(), Vec2::splat(20.0)),
                    Icon::Palette,
                    text_color,
                );
            }
        }
    }

    let click = if !response.clicked() || aside != 0.0 {
        None
    } else if focused {
        openable.then_some(DeviceClick::Open(drawn))
    } else {
        Some(DeviceClick::Focus)
    };
    (click, drawn, backdrop, palette_at)
}

/// Text centred on `bottom_centre` (bottom of its box) with a vertical fade:
/// `alpha.0` at the top of the letters, `alpha.1` at their foot. egui text
/// has one colour, so the rectangle of each letter is cut in slices, whose
/// corners have the colour of their height: the shade has no steps.
fn backdrop_name(
    painter: &egui::Painter,
    text: &str,
    size: f32,
    letters: f32,
    bottom_centre: Pos2,
    color: Color32,
    alpha: (f32, f32),
) {
    const SLICES: usize = 16;
    let galley = painter.layout_no_wrap(text.to_owned(), theme::semibold(letters), color);
    let scale = size / letters;
    let text_size = galley.size() * scale;
    let origin = bottom_centre - vec2(text_size.x / 2.0, text_size.y);
    let mut name = egui::epaint::TextShape::new(Pos2::ZERO, galley, color);
    name.transform(egui::emath::TSTransform::new(origin.to_vec2(), scale));
    // Capitals span roughly 20 %..80 % of the text box.
    let (cap_top, cap_foot) = (text_size.y * 0.2, text_size.y * 0.8);
    let shade = |y: f32| {
        let t = ((y - cap_top) / (cap_foot - cap_top)).clamp(0.0, 1.0);
        // Full for most of its height, in the shade only near the product,
        // as if it came out from behind it.
        color.gamma_multiply(egui::lerp(alpha.0..=alpha.1, t * t * t))
    };
    for placed in &mut std::sync::Arc::make_mut(&mut name.galley).rows {
        let top = placed.pos.y;
        let visuals = &mut std::sync::Arc::make_mut(&mut placed.row).visuals;
        let mut mesh = egui::Mesh::default();
        // Four corners a letter: the first is the top left one, the last
        // the bottom right one.
        for letter in visuals.mesh.vertices.as_chunks::<4>().0 {
            let (a, z) = (letter[0], letter[3]);
            let first = mesh.vertices.len() as u32;
            for slice in 0..=SLICES {
                let t = slice as f32 / SLICES as f32;
                let y = egui::lerp(a.pos.y..=z.pos.y, t);
                let v = egui::lerp(a.uv.y..=z.uv.y, t);
                let color = shade(top + y);
                for corner in [&a, &z] {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: pos2(corner.pos.x, y),
                        uv: pos2(corner.uv.x, v),
                        color,
                    });
                }
            }
            for slice in 0..SLICES as u32 {
                let k = first + slice * 2;
                mesh.add_triangle(k, k + 1, k + 2);
                mesh.add_triangle(k + 2, k + 1, k + 3);
            }
        }
        mesh.texture_id = visuals.mesh.texture_id;
        visuals.glyph_vertex_range = 0..mesh.vertices.len();
        visuals.mesh = mesh;
    }
    painter.add(name);
}

/// Round, borderless icon button with a soft hover fill.
fn icon_button(
    ui: &mut egui::Ui,
    rect: Rect,
    icon: Icon,
    tooltip: &str,
    id: impl std::hash::Hash + std::fmt::Debug,
) -> egui::Response {
    let p = palette(ui);
    let response = ui
        .interact(rect, Id::unique(("launcher-icon", id)), Sense::click())
        .on_hover_text(tooltip);
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered(),
        crate::theme::anim(0.12),
    );
    if hover > 0.0 {
        ui.painter().circle_filled(
            rect.center(),
            rect.width() / 2.0,
            p.hover.gamma_multiply(hover),
        );
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let color = ui_kit::lerp_color(p.text_secondary, p.text, hover);
    ui_kit::paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(20.0)),
        icon,
        color,
    );
    response
}

/// "Richiedi supporto" beside the settings, only while a device that is not
/// supported is connected; under it the devices to choose from. Gives the ids
/// of the one chosen.
fn request_button(
    ui: &mut egui::Ui,
    gear: Rect,
    snapshot: &Snapshot,
    // Those Windows does not show: behind a receiver.
    others: &[device::PhysicalDevice],
) -> Option<(u16, u16)> {
    let mut wanted = snapshot.unsupported();
    wanted.extend(others.iter().map(device::ask_for));
    if wanted.is_empty() {
        return None;
    }
    let size = vec2(170.0, 32.0);
    let place = Rect::from_center_size(
        pos2(gear.left() - 12.0 - size.x / 2.0, gear.center().y),
        size,
    );
    let button = ui
        .put(
            place,
            egui::Button::new(tr("Richiedi supporto", "Request support")),
        )
        .on_hover_text(tr(
            "Una periferica collegata non è ancora supportata",
            "A connected device is not supported yet",
        ));
    let mut chosen = None;
    egui::Popup::menu(&button).show(|ui| {
        ui.set_width(300.0);
        ui_kit::note(
            ui,
            tr(
                "Scegli la periferica: si apre GitHub con la richiesta già scritta. La invii tu.",
                "Choose the device: GitHub opens with the request already written. You send it.",
            ),
        );
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                for u in &wanted {
                    if ui.button(u.name()).clicked() {
                        chosen = Some((u.device.vendor_id, u.device.product_id));
                    }
                }
            });
    });
    chosen
}

/// The model's colours as swatches under the palette button; `Some` with
/// the one clicked. A click elsewhere closes it.
fn color_picker(
    ui: &mut egui::Ui,
    button: Rect,
    photo: &'static PhotoAsset,
    open: &mut bool,
) -> Option<&'static str> {
    let p = palette(ui);
    let current = photo.color().map(|c| c.id);
    let mut picked = None;
    let area = egui::Area::new(Id::unique("launcher-colors"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(button.center().x, button.bottom() + 8.0))
        .pivot(egui::Align2::CENTER_TOP)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(p.raised)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for c in photo.colors {
                            let (rect, r) =
                                ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                            let r = r.on_hover_text(c.label());
                            let [red, green, blue] = c.swatch;
                            let selected = current == Some(c.id);
                            let painter = ui.painter();
                            painter.circle_filled(
                                rect.center(),
                                9.0,
                                Color32::from_rgb(red, green, blue),
                            );
                            painter.circle_stroke(
                                rect.center(),
                                9.0,
                                egui::Stroke::new(1.0, p.text_muted.gamma_multiply(0.7)),
                            );
                            if selected || r.hovered() {
                                painter.circle_stroke(
                                    rect.center(),
                                    12.5,
                                    egui::Stroke::new(
                                        2.0,
                                        if selected { p.accent } else { p.text_secondary },
                                    ),
                                );
                            }
                            if r.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if r.clicked() {
                                picked = Some(c.id);
                            }
                        }
                    });
                });
        });
    let outside = ui.input(|i| i.pointer.any_click())
        && !area.response.hovered()
        && !ui.rect_contains_pointer(button);
    if picked.is_some() || outside {
        *open = false;
    }
    picked.filter(|id| Some(*id) != current)
}

/// Centred message on the stage (searching, no device), under a faint mark.
fn message(ui: &mut egui::Ui, stage: Rect, title: &str, detail: Option<&str>, busy: bool) {
    let p = palette(ui);
    let painter = ui.painter_at(stage);
    let centre = stage.center() - vec2(0.0, stage.height() * 0.06);
    let mark = brand::mark_texture(ui.ctx());
    let size = 76.0;
    let [w, h] = mark.resolution();
    let mark_rect = Rect::from_center_size(
        centre - vec2(0.0, 70.0),
        vec2(size * w as f32 / h.max(1) as f32, size),
    );
    painter.image(
        mark.id(),
        mark_rect,
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE.gamma_multiply(0.22),
    );
    painter.text(
        centre + vec2(0.0, 6.0),
        Align2::CENTER_TOP,
        title,
        theme::semibold(18.0),
        p.text,
    );
    if let Some(detail) = detail {
        painter.text(
            centre + vec2(0.0, 36.0),
            Align2::CENTER_TOP,
            detail,
            egui::FontId::proportional(14.0),
            p.text_secondary,
        );
    }
    if busy {
        let r = Rect::from_center_size(centre + vec2(0.0, 52.0), Vec2::splat(18.0));
        egui::Spinner::new().color(p.text_muted).paint_at(ui, r);
    }
}

/// Middle of the capital letters of a one-line galley, from its top: the
/// ink of the first capital or digit (baseline to cap top), else the box.
fn cap_middle(galley: &egui::Galley) -> f32 {
    galley
        .rows
        .iter()
        .flat_map(|row| row.row.glyphs.iter().map(move |g| (row.pos.y, g)))
        .find(|(_, g)| g.chr.is_ascii_uppercase() || g.chr.is_ascii_digit())
        .map_or(galley.size().y / 2.0, |(row_y, g)| {
            let top = row_y + g.pos.y + g.uv_rect.offset.y;
            let baseline = top + g.uv_rect.size.y;
            (top + baseline) / 2.0
        })
}

/// Lightning bolt over the battery body (charging), cut out of the fill.
pub fn paint_bolt(painter: &egui::Painter, body: Rect, color: Color32) {
    // Centred on the battery body as `paint_battery` snaps it to pixels.
    let ppp = painter.pixels_per_point();
    let px = |v: f32| (v * ppp).round() / ppp;
    let (left, right) = (px(body.min.x), px(body.max.x - px(2.0) - 1.0));
    let (top, bottom) = (px(body.min.y), px(body.max.y));
    let c = pos2((left + right) / 2.0, (top + bottom) / 2.0);
    let h = body.height() * 0.42;
    // Two overlapping triangles: the bolt is not convex.
    for points in [
        [c + vec2(1.4, -h), c + vec2(-2.6, 0.7), c + vec2(0.8, 0.7)],
        [c + vec2(-1.4, h), c + vec2(2.6, -0.7), c + vec2(-0.8, -0.7)],
    ] {
        painter.add(egui::Shape::convex_polygon(
            points.to_vec(),
            color,
            egui::Stroke::NONE,
        ));
    }
}

/// Battery outline with a terminal nub, filled to `level` percent.
pub fn paint_battery(
    painter: &egui::Painter,
    body: Rect,
    level: u8,
    outline: Color32,
    fill: Color32,
) {
    // Everything on whole physical pixels, with the same stroke and gap on
    // every side: a body on half pixels is blurred unevenly and the fill
    // looks shifted to one side.
    let ppp = painter.pixels_per_point();
    let px = |v: f32| (v * ppp).round() / ppp;
    let unit = 1.0 / ppp;
    let stroke = px(1.25).max(unit);
    let gap = px(1.25).max(unit);
    let nub_w = px(2.0);
    let shell = Rect::from_min_max(
        pos2(px(body.min.x), px(body.min.y)),
        pos2(px(body.max.x - nub_w - 1.0), px(body.max.y)),
    );
    painter.rect_stroke(
        shell,
        CornerRadius::same(3),
        egui::Stroke::new(stroke, outline),
        egui::StrokeKind::Inside,
    );
    let nub_h = px(shell.height() * 0.42);
    let nub = Rect::from_min_size(
        pos2(shell.max.x + px(1.0), px(shell.center().y - nub_h / 2.0)),
        vec2(nub_w, nub_h),
    );
    painter.rect_filled(nub, CornerRadius::same(1), outline);
    let inner = shell.shrink(stroke + gap);
    let level = f32::from(level.min(100)) / 100.0;
    if level > 0.0 {
        let width = (inner.width() * level * ppp).round() / ppp;
        let filled = Rect::from_min_size(inner.min, vec2(width, inner.height()));
        painter.rect_filled(filled, CornerRadius::same(1), fill);
    }
}

impl Launcher {
    /// Where the photo of `model` sits on the home screen, when it is in
    /// the middle.
    pub fn photo_rect(&self, model: Model) -> Option<Rect> {
        let found = self.drawn.iter().find(|(m, ..)| *m == model);
        found.map(|(_, rect, _)| *rect)
    }

    /// Its backdrop name, as last drawn.
    pub fn backdrop(&self, model: Model) -> Option<&Backdrop> {
        let found = self.drawn.iter().find(|(m, ..)| *m == model);
        found.map(|(.., backdrop)| backdrop)
    }
}

impl Backdrop {
    /// Draws the symbol and the name `sink` (0..1) of the way down behind the device, with
    /// its opacity multiplied by `opacity`.
    pub fn paint(&self, painter: &egui::Painter, color: Color32, sink: f32, opacity: f32) {
        let drop = self.size * 0.55 * sink.clamp(0.0, 1.0);
        // It sinks behind the name as the name does behind the device; its
        // own foot cuts it, not the edge the name is cut at.
        if let Some((model, at, strength, stage)) = self.symbol {
            let whole = painter.with_clip_rect(stage);
            logo::paint(&whole, model, at.sunk(sink), color, strength * opacity);
        }
        let last = self.lines.len().saturating_sub(1);
        for (i, line) in self.lines.iter().enumerate() {
            let up = (last - i) as f32 * self.size * LINE;
            // Only the last one fades into the product.
            let foot = if i == last {
                self.alpha.1
            } else {
                self.alpha.0
            };
            let bottom = self.bottom + vec2(0.0, drop - up);
            // The letters let light through: without this the edges of the
            // symbol would cross them.
            if let Some((_, _, strength, _)) = self.symbol {
                let cover = (strength * opacity).min(1.0);
                let cover = (cover, cover);
                backdrop_name(
                    painter,
                    line,
                    self.size,
                    self.letters,
                    bottom,
                    self.behind,
                    cover,
                );
            }
            backdrop_name(
                painter,
                line,
                self.size,
                self.letters,
                bottom,
                color,
                (self.alpha.0 * opacity, foot * opacity),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(model: Option<Model>) -> Entry {
        Entry {
            model,
            profile: model.and_then(profile_for),
            ..goxlr_entry()
        }
    }

    #[test]
    fn long_names_go_on_two_lines() {
        let mouse = vec2(200.0, 290.0);
        let (lines, size) = name_lines("LOGITECH MX VERTICAL", mouse, vec2(576.0, 160.0));
        assert_eq!(lines, ["LOGITECH", "MX VERTICAL"]);
        // It stays in its room, in width and in height.
        assert!(size * 0.66 * 11.0 <= 576.0 && size * (0.7 + LINE) <= 160.0);
        let (lines, _) = name_lines("LOGITECH K120", vec2(810.0, 280.0), vec2(960.0, 160.0));
        assert_eq!(lines, ["LOGITECH K120"]);
        let (lines, _) = name_lines("G435", mouse, vec2(100.0, 100.0));
        assert_eq!(lines, ["G435"]);
    }

    #[test]
    fn support_is_asked_for_the_device_clicked() {
        use device::{Bus, DetectedDevice, HidInterface, PhysicalDevice};
        let mouse = |product_id| {
            let interface = HidInterface {
                path: String::new(),
                instance_id: String::new(),
                container_id: None,
                vendor_id: 0x1234,
                product_id,
                release: 1,
                usage_page: 1,
                usage: 2,
                input_len: 9,
                output_len: 0,
                feature_len: 0,
                manufacturer: None,
                product: None,
                bus: Bus::Usb,
                interface_number: None,
                collection: None,
                function_driver: None,
            };
            DetectedDevice {
                device: PhysicalDevice {
                    key: format!("{product_id}"),
                    vendor_id: 0x1234,
                    product_id,
                    release: 1,
                    bus: Bus::Usb,
                    manufacturer: None,
                    product: None,
                    interfaces: vec![interface],
                },
                recognition: None,
                telemetry: None,
            }
        };
        let mut snapshot = Snapshot {
            // The second twice, as when two are connected.
            devices: vec![mouse(1), mouse(2), mouse(2)],
            skipped: 0,
            ajazz_app: Vec::new(),
            taken_at: std::time::SystemTime::now(),
            error: None,
        };
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let gear = Rect::from_center_size(pos2(956.0, 36.0), vec2(36.0, 36.0));
        let frame = |snapshot: &Snapshot, events: Vec<egui::Event>| {
            let mut chosen = None;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| chosen = request_button(ui, gear, snapshot, &[]));
            out.textures_delta.clear();
            (chosen, out.shapes)
        };
        let click = |snapshot: &Snapshot, at: Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(snapshot, vec![egui::Event::PointerMoved(at)]);
            frame(snapshot, vec![button(true)]);
            let clicked = frame(snapshot, vec![button(false)]).0;
            frame(snapshot, Vec::new());
            clicked
        };
        let find = |snapshot: &Snapshot, words: &str| {
            let shapes = frame(snapshot, Vec::new()).1;
            let places: Vec<Pos2> = shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == words => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .collect();
            places
        };
        frame(&snapshot, Vec::new());
        let button = find(&snapshot, tr("Richiedi supporto", "Request support"));
        assert_eq!(button.len(), 1);
        assert!(button[0].x < gear.left());
        assert_eq!(find(&snapshot, "1234:0002"), [], "closed");
        assert_eq!(click(&snapshot, button[0]), None);
        let second = find(&snapshot, "1234:0002");
        assert_eq!(second.len(), 1);
        assert_eq!(click(&snapshot, second[0]), Some((0x1234, 2)));

        // Nothing to ask for: no button.
        snapshot.devices.clear();
        assert!(frame(&snapshot, Vec::new()).1.is_empty());
    }

    #[test]
    fn a_keyboard_and_a_mouse_share_the_first_stop() {
        let list = [
            Some(Model::Aj179Pro),
            None,
            Some(Model::Ak33Rgb),
            Some(Model::GoxlrMini),
            Some(Model::Ak820Pro),
        ]
        .map(entry);
        assert_eq!(
            stops(&list),
            [
                Stop::Pair {
                    keyboards: vec![2, 4],
                    mice: vec![0],
                },
                Stop::One(1),
                Stop::One(3),
            ]
        );
    }

    #[test]
    fn without_both_every_device_is_on_its_own() {
        for models in [
            vec![Model::Ak33Rgb, Model::Ak820Pro, Model::GoxlrMini],
            vec![Model::Aj179Pro, Model::GoxlrMini],
            vec![Model::GoxlrMini],
        ] {
            let list: Vec<Entry> = models.iter().map(|m| entry(Some(*m))).collect();
            let alone: Vec<Stop> = (0..list.len()).map(Stop::One).collect();
            assert_eq!(stops(&list), alone);
        }
    }

    #[test]
    fn a_side_falls_back_when_its_device_leaves() {
        let list = [Model::Ak33Rgb, Model::Ak820Pro].map(|m| entry(Some(m)));
        let side = Side::showing(Model::Ak820Pro);
        assert_eq!(side.place(&list, &[0, 1]), 1);
        assert_eq!(side.place(&list, &[0]), 0);
        assert_eq!(Side::default().place(&list, &[0, 1]), 0);
    }
}
