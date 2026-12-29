//! The board drawn on the home screen and on the Mixer and Lighting pages: its faders move with the
//! real ones and can be used with the mouse. As in GoXLR Utility it shows the
//! colours that were chosen; on the Lighting page, what the lights are doing.
//!
//! It is GoXLR Utility's own drawing (see NOTICE), taken apart once: the
//! board without faders and lights, one fader, and the lights, which are
//! then tinted in the user's colours. Only "MINI" is not in it: it comes
//! from TC-Helicon's photo. The white board is the same drawing with other
//! colours, see `white`.

use super::mixer_page::short_name;
use super::pages::{FADERS, percent, volume};
use super::{Goxlr, PHOTO_PNG, is_white, lighting, settings, texture, white};
use crate::configurator::photo_view;
use crate::theme;
use crate::tilt::{Body, Print, Tilt};
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Vec2, pos2, vec2};
use goxlr::lights::{Colour, FaderLight, Lights};
use goxlr::protocol::Light;
use i18n::tr;
use image::{Rgba, RgbaImage};
use serde_json::json;
use std::time::Duration;

const PICTURE_PNG: &[u8] = include_bytes!("../../../../assets/tc-helicon/goxlr-mini/drawing.png");
pub(super) const SIZE: Vec2 = vec2(975.0, 1271.0);
/// The drawing's own text and lights.
const LIGHT: [u8; 3] = [35, 255, 255];

/// A light that is off.
const DARK: Color32 = Color32::from_gray(18);

/// Left edge of each fader, and where the drawing has it.
const FADER_X: [u32; 4] = [169, 355, 541, 726];
const FADER_Y: [u32; 4] = [323, 521, 425, 611];
const FADER_SIZE: [u32; 2] = [85, 179];
/// Top edge of a fader at full volume and at zero.
const TRAVEL: [f32; 2] = [305.0, 625.0];
/// Lights beside the first fader: left edges, width, first top, step.
const METER_X: [f32; 2] = [136.0, 255.0];
const METER_SIZE: Vec2 = vec2(31.5, 18.5);
const METER_Y: f32 = 315.5;
const METER_STEP: f32 = 31.5;
pub(super) const METER_LIGHTS: usize = 15;
const COLUMN: f32 = 185.6;

pub(super) const LOGO: Rect = Rect::from_min_max(pos2(430.0, 70.0), pos2(550.0, 188.0));
/// "MINI" in the photo: left, top, width, height.
const PHOTO_MINI: [u32; 4] = [726, 148, 70, 31];
/// The same after the drawing's logo, as large as there and on its foot.
const MINI: Rect = Rect::from_min_max(pos2(687.0, 137.3), pos2(749.0, 164.8));
/// The names over the faders, and a row of the board with nothing on it.
const NAMES_Y: [f32; 2] = [205.0, 250.0];
const NAMES_X: [u32; 2] = [130, 850];
const PLAIN_Y: u32 = 264;
const VOLUME_Y: f32 = 862.0;
const BLEEP: Rect = Rect::from_min_max(pos2(217.0, 1036.0), pos2(390.0, 1141.0));
const MIC: Rect = Rect::from_min_max(pos2(588.0, 1036.0), pos2(761.0, 1141.0));

const fn mute_button(fader: usize) -> Rect {
    let left = 127.0 + COLUMN * fader as f32;
    Rect::from_min_max(pos2(left, 919.0), pos2(left + 166.0, 919.0 + 99.0))
}

/// Every button, and the slots of the faders.
pub(super) const BUTTONS: [Rect; 6] = [
    mute_button(0),
    mute_button(1),
    mute_button(2),
    mute_button(3),
    BLEEP,
    MIC,
];
pub(super) const SLOTS: [Rect; 4] = [slot(0), slot(1), slot(2), slot(3)];

const fn slot(fader: usize) -> Rect {
    let middle = 210.0 + COLUMN * fader as f32;
    Rect::from_min_max(pos2(middle - 14.0, 286.0), pos2(middle + 14.0, 814.0))
}

pub(super) fn meter_light(fader: usize, side: usize, place: usize) -> Rect {
    let x = METER_X[side] + COLUMN * fader as f32;
    let y = METER_Y + METER_STEP * place as f32;
    Rect::from_min_size(pos2(x, y), METER_SIZE)
}

/// Top edge of the fader for a volume from 0 to 1, and back from the middle
/// of the fader.
fn fader_top(volume: f32) -> f32 {
    egui::lerp(TRAVEL[1]..=TRAVEL[0], volume)
}

fn volume_at(middle: f32) -> f32 {
    let top = middle - FADER_SIZE[1] as f32 / 2.0;
    ((TRAVEL[1] - top) / (TRAVEL[1] - TRAVEL[0])).clamp(0.0, 1.0)
}

#[derive(Clone)]
struct Parts {
    board: egui::TextureHandle,
    /// White, as opaque as the light is strong.
    lights: egui::TextureHandle,
    fader: egui::TextureHandle,
    mini: egui::TextureHandle,
}

/// The board without what moves or shines, the lights, one fader.
fn take_apart(drawing: &RgbaImage) -> [RgbaImage; 3] {
    let [w, h] = FADER_SIZE;
    let fader = image::imageops::crop_imm(drawing, FADER_X[0], FADER_Y[0], w, h).to_image();
    let mut board = drawing.clone();
    let mut fill = |x: u32, y: u32, from: (u32, u32)| {
        board.put_pixel(x, y, *drawing.get_pixel(from.0, from.1));
    };
    // Under each fader, its own slot as it is just above or below.
    for (left, top) in FADER_X.into_iter().zip(FADER_Y) {
        let row = if top < 400 { top + h + 40 } else { top - 40 };
        for y in top - 1..=top + h {
            for x in 0..w {
                fill(left + x, y, (left + x, row));
            }
        }
    }
    // The names in the drawing are in English and never change: the app
    // writes its own.
    for y in NAMES_Y[0] as u32..NAMES_Y[1] as u32 {
        for x in NAMES_X[0]..NAMES_X[1] {
            fill(x, y, (x, PLAIN_Y));
        }
    }
    let mut lights = RgbaImage::new(board.width(), board.height());
    for (x, y, pixel) in board.enumerate_pixels_mut() {
        let Rgba([red, green, _, alpha]) = *pixel;
        let strength = f32::from(green.saturating_sub(red)) / f32::from(LIGHT[1] - LIGHT[0]);
        if strength > 0.02 && alpha == 255 {
            let strength = strength.min(1.0);
            lights.put_pixel(x, y, Rgba([255, 255, 255, (strength * 255.0) as u8]));
            let y = y as f32;
            let dark = if LOGO.contains(pos2(x as f32, y)) {
                30
            } else if (TRAVEL[0]..VOLUME_Y).contains(&y) {
                DARK.r()
            } else {
                0
            };
            *pixel = Rgba([dark, dark, dark, 255]);
        }
    }
    [board, lights, fader]
}

/// "MINI" as printed in TC-Helicon's photo: white, as opaque as it is
/// bright there.
fn mini(photo: &RgbaImage) -> RgbaImage {
    const BOARD: f32 = 70.0;
    let [x, y, w, h] = PHOTO_MINI;
    let mut print = image::imageops::crop_imm(photo, x, y, w, h).to_image();
    for pixel in print.pixels_mut() {
        let bright = (f32::from(pixel[1]) - BOARD) / (250.0 - BOARD);
        *pixel = Rgba([255, 255, 255, (bright.clamp(0.0, 1.0) * 255.0) as u8]);
    }
    print
}

fn parts(ctx: &egui::Context) -> Option<Parts> {
    let id = egui::Id::unique(("goxlr-mini-parts", is_white()));
    if let Some(cached) = ctx.data(|d| d.get_temp::<Option<Parts>>(id)) {
        return cached;
    }
    let decode = |png: &[u8]| {
        image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .inspect_err(|e| tracing::warn!(error = %e, "cannot decode the GoXLR Mini drawing"))
            .ok()
            .map(|image| image.to_rgba8())
    };
    let parts = decode(PICTURE_PNG)
        .zip(decode(PHOTO_PNG))
        .map(|(drawing, photo)| {
            let mut all = take_apart(&drawing);
            if is_white() {
                white::paint(&mut all);
            }
            let [board, lights, fader] = all;
            Parts {
                board: texture(ctx, "goxlr-board", &board),
                lights: texture(ctx, "goxlr-lights", &lights),
                fader: texture(ctx, "goxlr-fader", &fader),
                mini: texture(ctx, "goxlr-mini-print", &mini(&photo)),
            }
        });
    ctx.data_mut(|d| d.insert_temp(id, parts.clone()));
    parts
}

fn colour(hex: &str) -> Color32 {
    let [red, green, blue] = super::pages::parse_colour(hex);
    Color32::from_rgb(red, green, blue)
}

/// What a button shows.
fn button_colour(style: &str, state: &str, [one, two]: [Color32; 2], blink: bool) -> Color32 {
    let dim = |c: Color32| c.gamma_multiply(0.4);
    match (state, style) {
        ("MutedToX", _) => one,
        ("MutedToAll", _) => {
            if blink {
                one
            } else {
                two
            }
        }
        (_, "Colour2") => two,
        (_, "DimmedColour2") => dim(two),
        _ => dim(one),
    }
}

fn is_lit(place: usize, volume: i64) -> bool {
    (place as f32) < (METER_LIGHTS as f32 / 255.0 * volume as f32 + 0.25).ceil()
}

/// A light beside a fader, as GoXLR Utility shows it: `place` from 1 at the
/// bottom to 15 at the top, `volume` from 0 to 255.
fn meter_colour(style: &str, place: usize, volume: i64, [top, bottom]: [Color32; 2]) -> Color32 {
    let lights = METER_LIGHTS as f32;
    match (style.starts_with("Gradient"), is_lit(place, volume)) {
        (true, true) => bottom.lerp_to_gamma(top, place as f32 / lights),
        (true, false) => DARK,
        (false, true) => bottom,
        (false, false) => top,
    }
}

fn on_screen(Colour([red, green, blue]): Colour) -> Color32 {
    Color32::from_rgb(red, green, blue)
}

fn style_of(off: Light) -> &'static str {
    match off {
        Light::Colour2 => "Colour2",
        Light::DimmedColour2 => "DimmedColour2",
        _ => "Dimmed",
    }
}

/// What the lights beside a fader are doing on the board. From 0 at the
/// bottom to 1 at the top: where the fader is, how far up the sound goes.
#[derive(Clone, Copy)]
struct Column {
    light: FaderLight,
    /// Muted, and without light.
    dark: bool,
    level: f32,
    sound: f32,
}

impl Column {
    /// The light `up` from 1 at the bottom to 15 at the top.
    fn colour(&self, up: usize) -> Color32 {
        let place = (up as f32 - 0.5) / METER_LIGHTS as f32;
        let FaderLight {
            colours,
            gradient,
            meter,
        } = self.light;
        let [top, bottom] = colours.map(on_screen);
        let lit = place < if meter { self.sound } else { self.level };
        if self.dark || gradient && meter && !lit {
            DARK
        } else if gradient {
            bottom.lerp_to_gamma(top, place)
        } else if lit {
            bottom
        } else {
            top
        }
    }
}

/// Decibels between no light and all of them [hypothesis: by eye].
const RANGE_DB: f32 = 48.0;

/// How far up the lights go for a sound, after the fader.
fn height(peak: f32, volume: f32) -> f32 {
    let db = 20.0 * (peak * volume).max(1e-6).log10();
    (db / RANGE_DB + 1.0).clamp(0.0, 1.0)
}

/// The sound shown beside one fader.
#[derive(Clone, Copy, Default)]
struct Meter {
    height: f32,
    volume: f32,
    /// When the fader last moved, and when this was last drawn.
    moved: f64,
    drawn: f64,
}

impl Meter {
    /// With no sound to show, a fader being moved shows where it is.
    const SHOWN: f64 = 0.6;

    /// Up at once and down slowly, as lights do.
    fn follow(&mut self, sound: f32, volume: f32, now: f64) {
        if self.drawn == 0.0 {
            self.moved = -1.0;
        } else if (volume - self.volume).abs() > 0.002 {
            self.moved = now;
        }
        let shown = if sound == 0.0 && self.moved >= 0.0 && now - self.moved < Self::SHOWN {
            volume
        } else {
            sound
        };
        let fall = (now - self.drawn).clamp(0.0, 0.2) as f32 * 1.8;
        self.height = shown.max(self.height - fall);
        self.volume = volume;
        self.drawn = now.max(1e-9);
    }
}

/// The widest the board can be in `space`.
pub fn fit(space: Vec2) -> Vec2 {
    SIZE * (space.x / SIZE.x).min(space.y / SIZE.y).max(0.1)
}

/// Empty edge around the board in the drawing; the photo has next to none.
const EDGE: f32 = 6.0;

/// Where the photo lies exactly on the board drawn in `whole`, and back.
fn photo_on(whole: Rect) -> Rect {
    whole.shrink(EDGE * whole.width() / SIZE.x)
}

fn under_photo(photo: Rect) -> Rect {
    photo.expand(EDGE * photo.width() / (SIZE.x - 2.0 * EDGE))
}

/// The board as it is now, leaning by `tilt`, in the place of its photo.
/// `sides`: its thickness is drawn too.
pub fn in_place_of(painter: &egui::Painter, g: &Goxlr, photo: Rect, tilt: Tilt, sides: bool) {
    // The photo is a little wider than the drawing.
    let whole = under_photo(photo);
    let whole = Rect::from_center_size(whole.center(), fit(whole.size()));
    paint(painter, g, whole, tilt, sides, None);
}

/// A part of the board with lights of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Logo,
    Fader(usize),
    Bleep,
    Mic,
}

impl Zone {
    const ALL: [Zone; 7] = [
        Zone::Logo,
        Zone::Fader(0),
        Zone::Fader(1),
        Zone::Fader(2),
        Zone::Fader(3),
        Zone::Bleep,
        Zone::Mic,
    ];

    fn place(self) -> Rect {
        match self {
            Zone::Logo => LOGO,
            Zone::Fader(i) => {
                let button = mute_button(i);
                Rect::from_min_max(
                    pos2(button.left() - 8.0, NAMES_Y[0] - 8.0),
                    button.max + vec2(8.0, 8.0),
                )
            }
            Zone::Bleep => BLEEP.expand(4.0),
            Zone::Mic => MIC.expand(4.0),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Zone::Logo => tr("Luce del logo", "Logo light"),
            Zone::Fader(i) => ["1", "2", "3", "4"][i],
            Zone::Bleep => tr("Bip", "Bleep"),
            Zone::Mic => tr("Tosse", "Cough"),
        }
    }
}

/// The board as it is now, not to be used but to choose one of its lights;
/// the one clicked. The effect in use moves on it.
pub fn choose(ui: &mut egui::Ui, g: &mut Goxlr, size: Vec2, chosen: Option<Zone>) -> Option<Zone> {
    zones(ui, g, size, chosen, false)
}

/// The board of the Mixer page: a click chooses a part and changes nothing,
/// a drag moves a fader. The part taken, if any.
pub fn mixer(ui: &mut egui::Ui, g: &mut Goxlr, size: Vec2, chosen: Option<Zone>) -> Option<Zone> {
    zones(ui, g, size, chosen, true)
}

fn zones(
    ui: &mut egui::Ui,
    g: &mut Goxlr,
    size: Vec2,
    chosen: Option<Zone>,
    used: bool,
) -> Option<Zone> {
    let lights = g.lights_now().filter(|_| !used).map(|(lights, _)| lights);
    let whole = draw(ui, g, size, lights);
    if photo_view::photo_hidden(ui.ctx()) {
        return None;
    }
    let scale = whole.width() / SIZE.x;
    let on = |r: Rect| Rect::from_min_size(whole.min + r.min.to_vec2() * scale, r.size() * scale);
    let mut taken = None;
    for (i, zone) in Zone::ALL.into_iter().enumerate() {
        // It does nothing on the Mixer page.
        if used && zone == Zone::Logo {
            continue;
        }
        let place = on(zone.place());
        let response = ui
            .interact(place, ui.scope_id().with(("zone", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let selected = chosen == Some(zone);
        let name = match zone {
            Zone::Fader(i) => short_name(g.text(&format!("/fader_status/{}/channel", FADERS[i]))),
            _ => zone.name(),
        };
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
        let mut hovered = response.hovered() || response.has_focus();
        let mut clicked = response.clicked();
        if let (true, Zone::Fader(i)) = (used, zone) {
            let hand = drag(ui, g, whole, i);
            hovered |= hand.hovered() || hand.dragged();
            clicked |= hand.clicked() || hand.dragged();
        }
        if selected {
            lighting::mark(ui, place, 1.0);
        } else if hovered {
            lighting::mark(ui, place, 0.5);
        }
        if clicked {
            taken = Some(zone);
        }
    }
    taken
}

/// The drawn fader `i` under the mouse: it moves from where it is.
fn drag(ui: &mut egui::Ui, g: &mut Goxlr, whole: Rect, i: usize) -> egui::Response {
    let scale = whole.width() / SIZE.x;
    let channel = g.text(&format!("/fader_status/{}/channel", FADERS[i]));
    let volume_place = format!("/levels/volumes/{channel}");
    let name = short_name(channel);
    let left = FADER_X[i] as f32;
    let track = Rect::from_min_max(
        pos2(left - 4.0, TRAVEL[0]),
        pos2(
            left + FADER_SIZE[0] as f32 + 4.0,
            TRAVEL[1] + FADER_SIZE[1] as f32,
        ),
    );
    let track = Rect::from_min_size(
        whole.min + track.min.to_vec2() * scale,
        track.size() * scale,
    );
    let id = ui.scope_id().with(("fader", i));
    let response = ui
        .interact(track, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let half = FADER_SIZE[1] as f32 / 2.0;
    if response.drag_started()
        && let Some(start) = ui.input(|i| i.pointer.press_origin())
    {
        let middle = fader_top(g.number(&volume_place) as f32 / 255.0) + half;
        let off = (start.y - whole.top()) / scale - middle;
        ui.data_mut(|d| d.insert_temp(id, off));
    }
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let off = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_default();
        let y = (pointer.y - whole.top()) / scale - off;
        let new = volume((volume_at(y) * 100.0).round() as i64);
        if new != g.number(&volume_place) {
            g.set(&volume_place, json!(new));
        }
    }
    let level = percent(g.number(&volume_place)) as f64;
    response.widget_info(|| egui::WidgetInfo::slider(true, level, name));
    response
}

/// Returns where the board is.
fn draw(ui: &mut egui::Ui, g: &Goxlr, size: Vec2, playing: Option<Lights>) -> Rect {
    let (whole, _) = ui.allocate_exact_size(size, Sense::hover());
    photo_view::remember_page_photo(ui.ctx(), photo_on(whole));
    // Its photo is flying here or away from here.
    if !photo_view::photo_hidden(ui.ctx()) {
        paint(ui.painter(), g, whole, Tilt::default(), false, playing);
    }
    whole
}

/// The board itself: faders where they are, in the colours chosen or in
/// those that are `playing`.
fn paint(
    painter: &egui::Painter,
    g: &Goxlr,
    whole: Rect,
    tilt: Tilt,
    sides: bool,
    playing: Option<Lights>,
) {
    let ctx = painter.ctx();
    let Some(parts) = parts(ctx) else {
        return;
    };
    let scale = whole.width() / SIZE.x;
    let at = |p: Pos2| whole.min + p.to_vec2() * scale;
    let on = |r: Rect| Rect::from_min_max(at(r.min), at(r.max));
    let everything = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let board = parts.board.id();
    tilt.photo(painter, board, whole, Body::Slab, sides, Color32::WHITE);
    let shine = |r: Rect, colour: Color32| {
        let uv = Rect::from_min_max(
            (r.min.to_vec2() / SIZE).to_pos2(),
            (r.max.to_vec2() / SIZE).to_pos2(),
        );
        tilt.image(painter, parts.lights.id(), [whole, on(r)], uv, colour);
    };
    let put = |texture: &egui::TextureHandle, r: Rect, tint: Color32| {
        let places = [whole, on(r)];
        tilt.image(painter, texture.id(), places, everything, tint);
    };
    // The words, the logo and the lights that are off.
    let (ink, print, dark) = if is_white() {
        let print = Color32::from_rgb(133, 135, 143);
        (Color32::from_gray(98), print, Color32::from_gray(82))
    } else {
        (Color32::from_gray(150), Color32::WHITE, DARK)
    };
    let blink = ctx.input(|i| i.time).rem_euclid(1.0) < 0.5;
    let mut flashing = false;
    let mut sounding = false;
    let colours =
        |at: &str| ["one", "two"].map(|n| colour(g.text(&format!("{at}/colours/colour_{n}"))));
    let button_light = |n: usize, name: &str, state: &str| {
        let at = format!("/lighting/buttons/{name}");
        let (style, both) = match &playing {
            Some(lights) => {
                let button = lights.buttons[n];
                (style_of(button.off), button.colours.map(on_screen))
            }
            None => (g.text(&format!("{at}/off_style")), colours(&at)),
        };
        button_colour(style, state, both, blink)
    };

    let accent = colour(g.text("/lighting/simple/Accent/colour_one"));
    shine(LOGO, playing.map_or(accent, |l| on_screen(l.accent)));
    put(&parts.mini, MINI, print);

    for (i, name) in FADERS.into_iter().enumerate() {
        let status = format!("/fader_status/{name}");
        let channel = g.text(&format!("{status}/channel"));
        let left = FADER_X[i] as f32;
        let level = g.number(&format!("/levels/volumes/{channel}")) as f32 / 255.0;
        // Short: only to join the steps of a quick movement.
        let id = egui::Id::unique(("goxlr-fader", i, channel));
        let level = ctx.animate_value_with_time(id, level, 0.05);

        let light = format!("/lighting/faders/{name}");
        let both = colours(&light);
        let style = g.text(&format!("{light}/style"));
        let lit = (level * 255.0).round() as i64;
        let state = g.text(&format!("{status}/mute_state"));
        let column = playing.map(|lights| {
            let silent = match state {
                "MutedToAll" => true,
                "MutedToX" => g.text(&format!("{status}/mute_type")) == "All",
                _ => false,
            };
            let sound = settings::channel(channel).map_or(0.0, |c| g.worker.levels.get(c));
            let sound = if silent { 0.0 } else { height(sound, level) };
            let id = egui::Id::unique(("goxlr-meter", i));
            let mut meter = ctx.data(|d| d.get_temp::<Meter>(id)).unwrap_or_default();
            meter.follow(sound, level, ctx.input(|i| i.time));
            ctx.data_mut(|d| d.insert_temp(id, meter));
            sounding |= meter.height > 0.0;
            Column {
                light: lights.faders[i],
                dark: silent,
                level,
                sound: meter.height,
            }
        });
        for place in 0..METER_LIGHTS {
            let up = METER_LIGHTS - place;
            let colour = match column {
                Some(column) => column.colour(up),
                None => meter_colour(style, up, lit, both),
            };
            let colour = if colour == DARK { dark } else { colour };
            for side in 0..2 {
                shine(meter_light(i, side, place).expand(1.0), colour);
            }
        }
        let size = vec2(FADER_SIZE[0] as f32, FADER_SIZE[1] as f32);
        put(
            &parts.fader,
            Rect::from_min_size(pos2(left, fader_top(level)), size),
            Color32::WHITE,
        );
        // What it controls, where the board has it printed.
        let middle = at(pos2(left + size.x / 2.0, (NAMES_Y[0] + NAMES_Y[1]) / 2.0));
        let name = short_name(channel).to_owned();
        let words = |text: String, size: f32| Print {
            text,
            size: (size * scale).max(9.0),
            colour: ink,
        };
        tilt.text(painter, whole, middle, words(name, 28.0));
        let reading = format!("{}%", percent(lit));
        let middle = at(pos2(left + size.x / 2.0, VOLUME_Y));
        tilt.text(painter, whole, middle, words(reading, 23.0));

        let button = format!("Fader{}Mute", i + 1);
        shine(mute_button(i), button_light(i, &button, state));
        flashing |= state == "MutedToAll";
    }

    let state = g.text("/cough_button/state");
    flashing |= state == "MutedToAll";
    for (n, button, place, state) in [(4, "Bleep", BLEEP, ""), (5, "Cough", MIC, state)] {
        shine(place, button_light(n, button, state));
    }
    let effect = g.text("/lighting/animation/mode");
    let moves = !matches!(effect, "" | "None");
    let moving = playing.is_some() && moves && theme::anim(1.0) > 0.0;
    let next = if moving || sounding {
        Some(33)
    } else if flashing {
        Some(100)
    } else {
        // A sound may start at any moment, and nothing else would say it.
        playing.map(|_| 150)
    };
    if let Some(next) = next {
        ctx.request_repaint_after(Duration::from_millis(next));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fader_goes_where_the_mouse_puts_it() {
        let half = FADER_SIZE[1] as f32 / 2.0;
        for v in [0.0, 0.25, 0.5, 1.0] {
            assert!((volume_at(fader_top(v) + half) - v).abs() < 1e-4);
        }
        assert_eq!((volume_at(0.0), volume_at(2000.0)), (1.0, 0.0));
        assert!(fader_top(1.0) < fader_top(0.0), "up is louder");
    }

    #[test]
    fn nothing_of_the_drawing_shines_by_itself() {
        let drawing = image::load_from_memory(PICTURE_PNG).unwrap().to_rgba8();
        assert_eq!(
            (drawing.width() as f32, drawing.height() as f32),
            (SIZE.x, SIZE.y)
        );
        let [board, lights, fader] = take_apart(&drawing);
        assert_eq!([fader.width(), fader.height()], FADER_SIZE);
        let light = |p: &Rgba<u8>| p[3] == 255 && p[1] > p[0].saturating_add(20);
        assert!(!board.pixels().any(light));
        // Every light left is in one of the places that are painted.
        let places = [LOGO, BLEEP, MIC]
            .into_iter()
            .chain((0..4).map(mute_button))
            .chain((0..4 * 2 * METER_LIGHTS).map(|n| {
                let place = n % METER_LIGHTS;
                let n = n / METER_LIGHTS;
                meter_light(n / 2, n % 2, place).expand(1.0)
            }))
            .collect::<Vec<_>>();
        for (x, y, p) in lights.enumerate_pixels() {
            let here = pos2(x as f32, y as f32);
            assert!(
                p[3] == 0 || places.iter().any(|r| r.contains(here)),
                "{here:?}"
            );
        }
    }

    #[test]
    fn mini_is_read_from_the_photo() {
        let photo = image::load_from_memory(PHOTO_PNG).unwrap().to_rgba8();
        let print = mini(&photo);
        let solid = print.pixels().filter(|p| p[3] > 200).count();
        assert!((200..1000).contains(&solid), "{solid}");
        // Whole: nothing of it, nor of the logo, at the edges.
        let [w, h] = [print.width(), print.height()];
        for (x, y, p) in print.enumerate_pixels() {
            let edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            assert!(!edge || p[3] < 40, "{x} {y}");
        }
    }

    #[test]
    fn buttons_show_their_state() {
        let [one, two] = [Color32::RED, Color32::GREEN];
        let show = |style, state, blink| button_colour(style, state, [one, two], blink);
        assert_eq!(show("Colour2", "Unmuted", true), two);
        assert_eq!(show("Colour2", "MutedToX", false), one);
        assert_ne!(show("Dimmed", "Unmuted", true), one);
        assert_ne!(
            show("Colour2", "MutedToAll", true),
            show("Colour2", "MutedToAll", false)
        );
    }

    #[test]
    fn the_photo_lands_on_the_board() {
        let whole = Rect::from_min_size(pos2(40.0, 90.0), fit(vec2(700.0, 800.0)));
        let back = under_photo(photo_on(whole));
        assert!((back.min - whole.min).length() < 0.01);
        assert!((back.max - whole.max).length() < 0.01);
    }

    /// On the board the meters show the sound, wherever the fader is.
    #[test]
    fn a_meter_follows_the_sound() {
        let both = [Color32::WHITE, Color32::RED];
        let mut column = Column {
            light: FaderLight {
                colours: [Colour([255; 3]), Colour([255, 0, 0])],
                gradient: false,
                meter: true,
            },
            dark: false,
            level: 1.0,
            sound: 0.0,
        };
        assert_eq!(column.colour(1), both[0], "silence");
        column.sound = 0.5;
        assert_eq!([column.colour(15), column.colour(1)], both);
        column.light.meter = false;
        assert_eq!(column.colour(15), both[1], "the fader");
        column.dark = true;
        assert_eq!(column.colour(1), DARK);
        assert_eq!((height(0.0, 1.0), height(1.0, 1.0)), (0.0, 1.0));
    }

    #[test]
    fn each_style_has_its_lights() {
        let both = [Color32::WHITE, Color32::RED];
        let show = |style, place, volume| meter_colour(style, place, volume, both);
        for style in ["TwoColour", "Meter"] {
            assert_eq!(show(style, 1, 128), both[1]);
            assert_eq!(show(style, 15, 128), both[0]);
        }
        for style in ["Gradient", "GradientMeter"] {
            assert_eq!(show(style, 15, 128), DARK);
            assert_ne!(show(style, 1, 128), DARK);
            assert_eq!((show(style, 15, 255), show(style, 1, 0)), (both[0], DARK));
        }
    }
}
