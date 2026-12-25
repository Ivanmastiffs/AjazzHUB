//! Home screen: the connected AJAZZ devices, one at a time on a dark stage.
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
use crate::configurator::profile::DeviceProfile;
use crate::configurator::profile_for;
use crate::devices::connection_present;
use crate::theme::{self, palette};
use crate::ui_kit::{self, Icon};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Shadow, Vec2, pos2, vec2,
};
use hub_device::{Connection, Model, Snapshot};
use hub_i18n::tr;

/// What the user asked for on the home screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Open the configurator; the photo was drawn at this rectangle (start
    /// of the page transition).
    Configure(Rect, Model),
    Settings,
    /// The user picked another colour of the model.
    Color(Model, &'static str),
}

/// Carousel position, kept between frames.
#[derive(Default)]
pub struct Launcher {
    focus: usize,
    /// The colour picker of the focused device is open.
    colors_open: bool,
    /// Returning from a device page: opacity of everything but the stage (0..1).
    pub returning: Option<f32>,
    /// Coming back here: how far the backdrop name has risen into place
    /// (0..1), which is also its opacity.
    pub rise: Option<f32>,
    /// The focused photo is not drawn: it is flying back from the configurator.
    pub hide_focused: bool,
    /// Where the focused device's photo was drawn last frame.
    focused_rect: Option<Rect>,
    /// The focused device's backdrop name as drawn last frame: the page
    /// transition fades it out after the home screen is gone.
    backdrop: Option<Backdrop>,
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
    text: String,
    suffix: &'static str,
    size: f32,
    /// Size its letters are prepared at, see [`letters_size`].
    letters: f32,
    /// Bottom centre of the text box.
    bottom: Pos2,
    alpha: (f32, f32),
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
    profile: Option<&'static DeviceProfile>,
    /// A device AJAZZ HUB will support: shown for its looks only, never
    /// connected, never opened.
    coming: bool,
}

impl Entry {
    /// "AK820 PRO": the model without the brand, for the large backdrop name.
    fn backdrop_name(&self) -> String {
        self.title
            .strip_prefix("AJAZZ ")
            .unwrap_or(&self.title)
            .to_uppercase()
    }

    /// After the name, a little smaller: "USB" for a device with a cable only.
    fn backdrop_suffix(&self) -> &'static str {
        if self.cable_only() { "USB" } else { "" }
    }

    /// The AK33 RGB supported here has a cable only. AJAZZ also sells a
    /// wireless AK33, not tested: how it differs is not known.
    fn cable_only(&self) -> bool {
        self.profile.is_some_and(|p| p.model == Model::Ak33Rgb)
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
                    .then(|| hub_device::link::battery(&device.device.key))
                    .flatten()
            });
        let entry = Entry {
            title: r.title.clone(),
            connection: r.connection.to_string(),
            link: r.connection,
            battery,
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

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        screen: photo_view::Screen,
    ) -> Option<Action> {
        let p = palette(ui);
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, p.stage);
        if let Some(fade) = self.returning {
            ui.multiply_opacity(fade);
        }
        let mut action = None;

        // Top bar: official logo on the left, settings on the right.
        let bar = Rect::from_min_size(full.min, vec2(full.width(), 72.0));
        let logo = brand::logo_texture(ui.ctx(), ui.visuals().dark_mode);
        brand::paint_fitted(
            ui.painter(),
            &logo,
            bar.left() + 32.0,
            bar.center().y,
            26.0,
            Color32::WHITE,
        );
        let gear =
            Rect::from_center_size(pos2(bar.right() - 44.0, bar.center().y), vec2(36.0, 36.0));
        if icon_button(ui, gear, Icon::Sliders, tr("Impostazioni", "Settings")).clicked() {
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
        let entries = entries(snapshot);
        if entries.is_empty() {
            message(
                ui,
                stage,
                tr(
                    "Nessuna periferica AJAZZ connessa",
                    "No AJAZZ device connected",
                ),
                Some(tr(
                    "Collega una periferica AJAZZ con il cavo USB, il ricevitore 2.4 GHz o il Bluetooth, e accendila.",
                    "Connect an AJAZZ device with the USB cable, the 2.4 GHz receiver or Bluetooth, and switch it on.",
                )),
                false,
            );
            return action;
        }
        // Coming devices after the connected ones, for their looks only.
        let mut entries = entries;
        entries.extend(coming_entries(&entries));

        let n = entries.len();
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
        if n > 1 && over_stage && !self.colors_open {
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

        // Neighbours first, the focused device last (on top).
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| {
            let da = (*a as f32 - position).abs();
            let db = (*b as f32 - position).abs();
            db.total_cmp(&da)
        });
        for i in order {
            let offset = i as f32 - position;
            if offset.abs() > 1.8 {
                continue;
            }
            let hide = self.hide_focused && i == self.focus;
            let rise = self.rise.unwrap_or(1.0);
            let (click, drawn, backdrop, palette_at) = device(
                ui,
                stage,
                &entries[i],
                i,
                i == self.focus,
                offset,
                screen,
                hide,
                rise,
            );
            if i == self.focus
                && let (Some(at), Some(profile)) = (palette_at, entries[i].profile)
            {
                let button = icon_button(ui, at, Icon::Palette, tr("Colore", "Colour"));
                if button.clicked() {
                    self.colors_open = !self.colors_open;
                }
                if self.colors_open
                    && let Some(color) = color_picker(ui, at, profile, &mut self.colors_open)
                {
                    action = Some(Action::Color(profile.model, color));
                }
            }
            if i == self.focus {
                self.focused_rect = Some(drawn);
                self.backdrop = Some(backdrop);
            }
            if click.is_some() {
                self.colors_open = false;
            }
            match click {
                Some(DeviceClick::Open(at)) if i == self.focus => {
                    if let Some(p) = entries[i].profile {
                        action = Some(Action::Configure(at, p.model));
                    }
                }
                Some(_) => self.focus = i,
                None => {}
            }
        }

        if n > 1 {
            let y = stage.top() + stage.height() * 0.44;
            let left = Rect::from_center_size(pos2(stage.left() + 44.0, y), vec2(40.0, 40.0));
            let right = Rect::from_center_size(pos2(stage.right() - 44.0, y), vec2(40.0, 40.0));
            if self.focus > 0
                && icon_button(ui, left, Icon::ChevronLeft, tr("Precedente", "Previous")).clicked()
            {
                self.focus -= 1;
            }
            if self.focus + 1 < n
                && icon_button(ui, right, Icon::ChevronRight, tr("Successiva", "Next")).clicked()
            {
                self.focus += 1;
            }
        }
        action
    }
}

enum DeviceClick {
    /// Click on the focused device, drawn at this rectangle.
    Open(Rect),
    /// Click on a device that is not the focused one.
    Focus,
}

/// Draws one device at `offset` slots from the centre (0 = focused).
/// `rise` (0..1) lifts the backdrop name into place when coming back here.
#[allow(clippy::too_many_arguments)]
fn device(
    ui: &mut egui::Ui,
    stage: Rect,
    entry: &Entry,
    index: usize,
    // The device in focus: only its palette can be a button.
    in_focus: bool,
    offset: f32,
    screen: photo_view::Screen,
    hide_photo: bool,
    rise: f32,
) -> (Option<DeviceClick>, Rect, Backdrop, Option<Rect>) {
    let p = palette(ui);
    let distance = offset.abs().min(1.0);
    let scale = 1.0 - 0.42 * distance;
    let opacity = 1.0 - 0.7 * distance;

    let texture = entry
        .profile
        .map(|pr| &pr.photo)
        .and_then(|photo| photo_view::cutout_texture(ui.ctx(), photo));
    let aspect = texture.as_ref().map_or(2.4, |t| {
        let [w, h] = t.texture.resolution();
        w as f32 / h.max(1) as f32
    });
    let base_width = (stage.width() * 0.58)
        .min(stage.height() * 0.46 * aspect)
        .min(1100.0);
    let photo_size = vec2(base_width, base_width / aspect) * scale;
    let centre = pos2(
        stage.center().x + offset * stage.width() * 0.56,
        stage.top() + stage.height() * 0.46,
    );
    let photo_rect = Rect::from_center_size(centre, photo_size);

    let id = Id::unique(("launcher-device", index));
    let response = ui.interact(photo_rect.expand(8.0), id, Sense::click());
    let focused = distance < 0.01;
    let openable = entry.profile.is_some();
    let clickable = !focused || openable;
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
    // by the product, as if it rose from behind it, and it fades from top
    // to bottom into the stage.
    // Sized as for a keyboard-wide product, so a narrow device (a mouse)
    // gets a name as large as the others.
    let name_size = |photo: Vec2| (photo.x.max(photo.y * 1.8) * 0.19).clamp(44.0, 190.0);
    let letters = letters_size(name_size(photo_size / scale));
    let name_size = name_size(photo_size);
    let (top_alpha, foot_alpha) = if ui.visuals().dark_mode {
        (0.46, 0.04)
    } else {
        (0.36, 0.03)
    };
    let backdrop = Backdrop {
        text: entry.backdrop_name(),
        suffix: entry.backdrop_suffix(),
        size: name_size,
        letters,
        // Bottom of the text box = baseline + descent: with 0.34 em the
        // baseline is just under the photo's top edge.
        bottom: pos2(centre.x, photo_rect.top() + name_size * 0.34),
        alpha: (
            (top_alpha + 0.06 * hover) * opacity,
            (foot_alpha + 0.03 * hover) * opacity,
        ),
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
            blur: (34.0 * scale) as u8,
            spread: 0,
            color: Color32::from_black_alpha((shadow_alpha * alpha) as u8),
        }
        .as_shape(floor, CornerRadius::same(60)),
    );
    match texture {
        Some(cut) => {
            photo.image(
                cut.texture.id(),
                drawn,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                // Dimmed, not see-through: only the carousel fade is alpha.
                Color32::from_gray((255.0 * presence) as u8).gamma_multiply(opacity),
            );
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
                    photo_view::paint_screen(&faded, &m, e, screen);
                }
            }
        }
        None => {
            let icon = Rect::from_center_size(drawn.center(), Vec2::splat(drawn.height() * 0.5));
            ui_kit::paint_icon(
                &photo,
                icon,
                Icon::Keyboard,
                p.text_muted.gamma_multiply(alpha),
            );
        }
    }

    // Connection and battery under the device; the device itself is the
    // button (no name repeated, no "Configura"). The palette at the end
    // picks the colour, when the model comes in more than one.
    // The palette stays in the line while the carousel moves, so it glides
    // and fades with it; it is a button only at rest in the centre.
    let colors = entry.profile.is_some_and(|pr| pr.photo.colors.len() > 1);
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
        let battery = crate::battery::State::new(entry.link == Connection::UsbCable, entry.battery)
            .filter(|_| !entry.coming)
            .map(|s| {
                let color = match s {
                    crate::battery::State::Low(_) => p.warning.gamma_multiply(text_alpha),
                    crate::battery::State::Critical(_) => p.error.gamma_multiply(text_alpha),
                    _ => text_color,
                };
                (s, painter.layout_no_wrap(s.label(), font, color))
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
            paint_battery(
                &painter,
                body,
                state.level(),
                text_color,
                fill.gamma_multiply(text_alpha),
            );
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
            if in_focus && offset.abs() < 0.05 {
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

    let click = if !response.clicked() {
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
/// has one colour, so the text is drawn once per horizontal band, each band
/// clipped to its strip and tinted with its own alpha. Band edges fall on
/// physical pixels, so the strips join without seams.
fn backdrop_name(
    painter: &egui::Painter,
    (text, suffix): (&str, &str),
    size: f32,
    letters: f32,
    bottom_centre: Pos2,
    color: Color32,
    alpha: (f32, f32),
) {
    const BANDS: usize = 28;
    /// Size of the suffix, and the space before it, in letter sizes.
    const SUFFIX: f32 = 0.78;
    const SPACE: f32 = 0.26;
    let galley = painter.layout_no_wrap(text.to_owned(), theme::semibold(letters), color);
    let scale = size / letters;
    let small = painter.layout_no_wrap(suffix.to_owned(), theme::semibold(letters * SUFFIX), color);
    let small_at = if suffix.is_empty() {
        Vec2::ZERO
    } else {
        // On the same baseline.
        let baseline = |g: &egui::Galley| {
            g.rows
                .first()
                .and_then(|r| r.row.glyphs.first().map(|l| r.pos.y + l.pos.y))
                .unwrap_or(0.0)
        };
        vec2(
            galley.size().x + letters * SPACE,
            baseline(&galley) - baseline(&small),
        )
    };
    let width = galley.size().x.max(small_at.x + small.size().x);
    let text_size = vec2(width, galley.size().y) * scale;
    let origin = bottom_centre - vec2(text_size.x / 2.0, text_size.y);
    let text_rect = Rect::from_min_size(origin, text_size);
    let mut name = egui::epaint::TextShape::new(Pos2::ZERO, galley, color);
    let mut small = egui::epaint::TextShape::new(small_at.to_pos2(), small, color);
    for shape in [&mut name, &mut small] {
        shape.transform(egui::emath::TSTransform::new(origin.to_vec2(), scale));
    }
    // Capitals span roughly 20 %..80 % of the text box.
    let (cap_top, cap_foot) = (
        text_rect.top() + text_rect.height() * 0.2,
        text_rect.top() + text_rect.height() * 0.8,
    );
    let pixels_per_point = painter.ctx().pixels_per_point();
    let snap = |y: f32| (y * pixels_per_point).round() / pixels_per_point;
    let clip = painter.clip_rect();
    for band in 0..BANDS {
        let y0 = snap(egui::lerp(
            text_rect.top()..=text_rect.bottom(),
            band as f32 / BANDS as f32,
        ));
        let y1 = snap(egui::lerp(
            text_rect.top()..=text_rect.bottom(),
            (band + 1) as f32 / BANDS as f32,
        ));
        if y1 <= y0 {
            continue;
        }
        let t = (((y0 + y1) / 2.0 - cap_top) / (cap_foot - cap_top)).clamp(0.0, 1.0);
        // Ease-in: stays bright on the upper half, fades near the product.
        let a = egui::lerp(alpha.0..=alpha.1, t * t);
        let strip = Rect::from_x_y_ranges(text_rect.x_range(), y0..=y1).intersect(clip);
        if strip.is_negative() || a <= 0.0 {
            continue;
        }
        let banded = painter.with_clip_rect(strip);
        for shape in [&name, &small] {
            banded.add(
                shape
                    .clone()
                    .with_override_text_color(color.gamma_multiply(a)),
            );
        }
    }
}

/// Round, borderless icon button with a soft hover fill.
fn icon_button(ui: &mut egui::Ui, rect: Rect, icon: Icon, tooltip: &str) -> egui::Response {
    let p = palette(ui);
    let response = ui
        .interact(rect, Id::unique(("launcher-icon", tooltip)), Sense::click())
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

/// The model's colours as swatches under the palette button; `Some` with
/// the one clicked. A click elsewhere closes it.
fn color_picker(
    ui: &mut egui::Ui,
    button: Rect,
    profile: &'static crate::configurator::profile::DeviceProfile,
    open: &mut bool,
) -> Option<&'static str> {
    let p = palette(ui);
    let current = profile.photo.color().map(|c| c.id);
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
                        for c in profile.photo.colors {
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
fn paint_bolt(painter: &egui::Painter, body: Rect, color: Color32) {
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
fn paint_battery(painter: &egui::Painter, body: Rect, level: u8, outline: Color32, fill: Color32) {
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
    /// Where the photo of the device in focus sits on the home screen.
    pub fn focused_rect(&self) -> Option<Rect> {
        self.focused_rect
    }

    /// The backdrop name of the device in focus, as last drawn.
    pub fn backdrop(&self) -> Option<&Backdrop> {
        self.backdrop.as_ref()
    }
}

impl Backdrop {
    /// Draws the name `sink` (0..1) of the way down behind the device, with
    /// its opacity multiplied by `opacity`.
    pub fn paint(&self, painter: &egui::Painter, color: Color32, sink: f32, opacity: f32) {
        let drop = self.size * 0.55 * sink.clamp(0.0, 1.0);
        backdrop_name(
            painter,
            (&self.text, self.suffix),
            self.size,
            self.letters,
            self.bottom + vec2(0.0, drop),
            color,
            (self.alpha.0 * opacity, self.alpha.1 * opacity),
        );
    }
}
