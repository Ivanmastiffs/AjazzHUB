//! The board drawn on the Mixer page: it moves with the real one, and can
//! be used with the mouse in the same places.
//!
//! It is GoXLR Utility's own drawing (see NOTICE), taken apart once: the
//! board without faders and lights, one fader, and the lights, which are
//! then tinted in the user's colours. Only "MINI" is not in it: it comes
//! from TC-Helicon's photo. There is no drawing of the white board.

use super::animation::DARK;
use super::pages::{CHANNELS, FADERS, percent, volume};
use super::{Goxlr, PHOTO_PNG, lighting, settings, texture};
use crate::configurator::photo_view;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Vec2, pos2, vec2,
};
use hub_i18n::tr;
use image::{Rgba, RgbaImage};
use serde_json::json;
use std::time::Duration;

const PICTURE_PNG: &[u8] = include_bytes!("../../assets/goxlr/goxlr-mini.png");
const SIZE: Vec2 = vec2(975.0, 1271.0);
/// The drawing's own text and lights.
const LIGHT: [u8; 3] = [35, 255, 255];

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
const METER_LIGHTS: usize = 15;
const COLUMN: f32 = 185.6;

const LOGO: Rect = Rect::from_min_max(pos2(430.0, 70.0), pos2(550.0, 188.0));
/// Printed on the board, whatever the faders control and the language.
const PRINTED: [&str; 4] = ["Mic", "Chat", "Music", "System"];
/// "MINI" in the photo: left, top, width, height.
const PHOTO_MINI: [u32; 4] = [726, 148, 70, 31];
/// The same after the drawing's logo, as large as there and on its foot.
const MINI: Rect = Rect::from_min_max(pos2(687.0, 137.3), pos2(749.0, 164.8));
const NAMES_Y: [f32; 2] = [205.0, 250.0];
const VOLUME_Y: f32 = 862.0;
const BLEEP: Rect = Rect::from_min_max(pos2(217.0, 1036.0), pos2(390.0, 1141.0));
const MIC: Rect = Rect::from_min_max(pos2(588.0, 1036.0), pos2(761.0, 1141.0));

fn mute_button(fader: usize) -> Rect {
    let min = pos2(127.0 + COLUMN * fader as f32, 919.0);
    Rect::from_min_size(min, vec2(166.0, 99.0))
}

fn meter_light(fader: usize, side: usize, place: usize) -> Rect {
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
    let id = egui::Id::unique("goxlr-mini-parts");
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
            let [board, lights, fader] = take_apart(&drawing);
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

/// Whether a button shows its first colour in full.
fn active(state: &str, blink: bool) -> bool {
    state == "MutedToX" || state == "MutedToAll" && blink
}

/// A light beside a fader. All from 0 at the bottom to 1 at the top: its
/// place, where the fader is, how far up the sound goes.
fn meter_colour(style: &str, place: f32, fader: f32, sound: f32, both: [Color32; 2]) -> Color32 {
    let [top, bottom] = both;
    let gradient = bottom.lerp_to_gamma(top, place);
    match style {
        "Gradient" => gradient,
        "GradientMeter" if place < sound => gradient,
        "GradientMeter" => DARK,
        "TwoColour" if place < fader => bottom,
        "Meter" if place < sound => bottom,
        _ => top,
    }
}

/// Decibels between no light and all of them [hypothesis: by eye].
const RANGE_DB: f32 = 48.0;

/// How far up the lights go for a sound, after the fader.
fn height(peak: f32, volume: f32) -> f32 {
    let db = 20.0 * (peak * volume).max(1e-6).log10();
    (db / RANGE_DB + 1.0).clamp(0.0, 1.0)
}

/// What the lights of one fader are doing.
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

/// The board as it is now, over its photo in flight.
pub fn over_photo(ui: &mut egui::Ui, g: &mut Goxlr, photo: Rect) {
    draw_at(ui, g, under_photo(photo), false);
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
            Zone::Fader(i) => PRINTED[i],
            Zone::Bleep => tr("Bip", "Bleep"),
            Zone::Mic => tr("Tosse", "Cough"),
        }
    }
}

/// The board as it is now, not to be used but to choose one of its lights;
/// the one clicked.
pub fn choose(ui: &mut egui::Ui, g: &mut Goxlr, size: Vec2, chosen: Option<Zone>) -> Option<Zone> {
    let whole = draw(ui, g, size, false);
    if photo_view::photo_hidden(ui.ctx()) {
        return None;
    }
    let scale = whole.width() / SIZE.x;
    let mut clicked = None;
    for (i, zone) in Zone::ALL.into_iter().enumerate() {
        let r = zone.place();
        let place = Rect::from_min_size(whole.min + r.min.to_vec2() * scale, r.size() * scale);
        let response = ui
            .interact(place, ui.scope_id().with(("zone", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let on = chosen == Some(zone);
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, zone.name()));
        if on {
            lighting::mark(ui, place, 1.0);
        } else if response.hovered() || response.has_focus() {
            lighting::mark(ui, place, 0.5);
        }
        if response.clicked() {
            clicked = Some(zone);
        }
    }
    clicked
}

pub fn ui(ui: &mut egui::Ui, g: &mut Goxlr, size: Vec2) {
    draw(ui, g, size, true);
}

/// `used`: the faders and buttons work. Returns where the board is.
fn draw(ui: &mut egui::Ui, g: &mut Goxlr, size: Vec2, used: bool) -> Rect {
    let (whole, _) = ui.allocate_exact_size(size, Sense::hover());
    photo_view::remember_page_photo(ui.ctx(), photo_on(whole));
    // Its photo is flying here or away from here.
    if !photo_view::photo_hidden(ui.ctx()) {
        draw_at(ui, g, whole, used);
    }
    whole
}

fn draw_at(ui: &mut egui::Ui, g: &mut Goxlr, whole: Rect, used: bool) {
    let Some(parts) = parts(ui.ctx()) else {
        return;
    };
    let scale = whole.width() / SIZE.x;
    let at = |p: Pos2| whole.min + p.to_vec2() * scale;
    let on = |r: Rect| Rect::from_min_max(at(r.min), at(r.max));
    let painter = ui.painter().clone();
    let everything = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(parts.board.id(), whole, everything, Color32::WHITE);
    let shine = |r: Rect, colour: Color32| {
        let uv = Rect::from_min_max(
            (r.min.to_vec2() / SIZE).to_pos2(),
            (r.max.to_vec2() / SIZE).to_pos2(),
        );
        painter.image(parts.lights.id(), on(r), uv, colour);
    };
    let blink = ui.input(|i| i.time).rem_euclid(1.0) < 0.5;
    let mut flashing = false;
    g.follow_lights();
    let Some(animation) = g.clocks.now() else {
        return;
    };
    let mut busy = animation.moves();
    let turning = animation.both();
    let colours = |g: &Goxlr, at: &str| {
        turning.unwrap_or_else(|| {
            ["one", "two"].map(|n| colour(g.text(&format!("{at}/colours/colour_{n}"))))
        })
    };

    let accent = colour(g.text("/lighting/simple/Accent/colour_one"));
    shine(LOGO, animation.logo(accent));
    painter.image(parts.mini.id(), on(MINI), everything, Color32::WHITE);

    for (i, name) in FADERS.into_iter().enumerate() {
        let status = format!("/fader_status/{name}");
        let channel = g.text(&format!("{status}/channel")).to_owned();
        let shown = CHANNELS
            .iter()
            .find(|(key, _, _)| *key == channel)
            .map_or("", |(_, _, en)| *en);
        let left = FADER_X[i] as f32;
        let middle = left + FADER_SIZE[0] as f32 / 2.0;

        // The name: a click changes what the fader controls.
        let place = Rect::from_min_max(
            pos2(middle - COLUMN / 2.0 + 4.0, NAMES_Y[0] - 8.0),
            pos2(middle + COLUMN / 2.0 - 4.0, NAMES_Y[1] + 4.0),
        );
        let mut chosen = None;
        if used {
            let response = ui
                .interact(on(place), ui.scope_id().with(("name", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tr("Scegli il canale", "Choose the channel"));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, shown));
            if response.hovered() {
                painter.rect_filled(on(place), 6.0 * scale, Color32::from_white_alpha(14));
            }
            egui::Popup::menu(&response).show(|ui| {
                for (key, _, en) in CHANNELS {
                    if ui.selectable_label(*key == channel, *en).clicked() {
                        chosen = Some(*key);
                    }
                }
            });
        }
        if let Some(new) = chosen.filter(|new| *new != channel) {
            g.set(&format!("{status}/channel"), json!(new));
            continue;
        }
        // The fader.
        let volume_place = format!("/levels/volumes/{channel}");
        let track = Rect::from_min_max(
            pos2(left - 4.0, TRAVEL[0]),
            pos2(
                left + FADER_SIZE[0] as f32 + 4.0,
                TRAVEL[1] + FADER_SIZE[1] as f32,
            ),
        );
        // The same in flight and on the page, so the lights go on as they were.
        let id = egui::Id::unique(("goxlr-fader", i));
        let mut level = g.number(&volume_place) as f32 / 255.0;
        if used {
            let response = ui
                .interact(on(track), id, Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::ResizeVertical);
            if let Some(pointer) = response.interact_pointer_pos()
                && (response.dragged() || response.clicked())
            {
                let y = (pointer.y - whole.top()) / scale;
                let new = volume((volume_at(y) * 100.0).round() as i64);
                if new != g.number(&volume_place) {
                    g.set(&volume_place, json!(new));
                }
                level = new as f32 / 255.0;
            }
            response
                .widget_info(|| egui::WidgetInfo::slider(true, f64::from(level) * 100.0, shown));
        }
        // Short: only to join the steps of a quick movement.
        let level = ui
            .ctx()
            .animate_value_with_time(id.with(&channel), level, 0.05);

        let state = g.text(&format!("{status}/mute_state")).to_owned();
        let silent = match state.as_str() {
            "MutedToAll" => true,
            "MutedToX" => g.text(&format!("{status}/mute_type")) == "All",
            _ => false,
        };
        // Moved by hand on the board or here, it is the same.
        let sound = settings::channel(&channel).map_or(0.0, |c| g.worker.levels.get(c));
        let sound = if silent { 0.0 } else { height(sound, level) };
        let now = ui.input(|i| i.time);
        let id = id.with("meter");
        let mut meter = ui.data(|d| d.get_temp::<Meter>(id)).unwrap_or_default();
        meter.follow(sound, level, now);
        ui.data_mut(|d| d.insert_temp(id, meter));
        busy |= meter.height > 0.0;
        let light = format!("/lighting/faders/{name}");
        let both = colours(g, &light);
        // The stopped board shows all the fader, sound or not.
        let style = if g.clocks.is_still() {
            "TwoColour"
        } else {
            g.text(&format!("{light}/style"))
        };
        let lit = if style.contains("Meter") {
            meter.height
        } else {
            level
        };
        for place in 0..METER_LIGHTS {
            // The middle of the light, from the bottom.
            let y = 1.0 - (place as f32 + 0.5) / METER_LIGHTS as f32;
            let own = if silent && !animation.covers_mute() {
                DARK
            } else {
                meter_colour(style, y, level, meter.height, both)
            };
            let colour = animation.light(i, y, y < lit, own);
            for side in 0..2 {
                shine(meter_light(i, side, place).expand(1.0), colour);
            }
        }
        let fader = Rect::from_min_size(
            pos2(left, fader_top(level)),
            vec2(FADER_SIZE[0] as f32, FADER_SIZE[1] as f32),
        );
        painter.image(parts.fader.id(), on(fader), everything, Color32::WHITE);
        // What it controls, when it is not what the board says.
        let mut reading = format!("{}%", percent((level * 255.0).round() as i64));
        if channel != PRINTED[i] {
            reading = format!("{shown} {reading}");
        }
        painter.text(
            at(pos2(middle, VOLUME_Y)),
            Align2::CENTER_CENTER,
            reading,
            FontId::proportional((23.0 * scale).max(9.0)),
            Color32::from_gray(150),
        );

        let button = format!("/lighting/buttons/Fader{}Mute", i + 1);
        let style = g.text(&format!("{button}/off_style"));
        let light = button_colour(style, &state, colours(g, &button), blink);
        shine(
            mute_button(i),
            animation.button(i, active(&state, blink), light),
        );
        flashing |= state == "MutedToAll";
        if used && press(ui, on(mute_button(i)), i, &state, shown) {
            let new = toggled(&state);
            g.set(&format!("{status}/mute_state"), json!(new));
        }
    }

    let bleep = "/lighting/buttons/Bleep";
    let style = g.text(&format!("{bleep}/off_style"));
    let light = button_colour(style, "", colours(g, bleep), blink);
    shine(BLEEP, animation.button(4, false, light));
    let mic = "/lighting/buttons/Cough";
    let state = g.text("/cough_button/state").to_owned();
    let style = g.text(&format!("{mic}/off_style"));
    let light = button_colour(style, &state, colours(g, mic), blink);
    shine(MIC, animation.button(5, active(&state, blink), light));
    flashing |= state == "MutedToAll";
    // A button that mutes while held is only for the finger.
    if used
        && g.on("/cough_button/is_toggle")
        && press(ui, on(MIC), 9, &state, tr("Microfono", "Microphone"))
    {
        g.set("/cough_button/state", json!(toggled(&state)));
    }
    // A sound may start at any moment, and nothing else would say it.
    let next = if busy {
        33
    } else if flashing {
        100
    } else {
        150
    };
    ui.ctx().request_repaint_after(Duration::from_millis(next));
}

/// As a short press of the button on the board.
fn toggled(state: &str) -> &'static str {
    if state == "Unmuted" {
        "MutedToX"
    } else {
        "Unmuted"
    }
}

fn press(ui: &mut egui::Ui, place: Rect, id: usize, state: &str, name: &str) -> bool {
    let muted = state != "Unmuted";
    let action = if muted {
        tr!("Riattiva: {name}", "Unmute: {name}")
    } else {
        tr!("Silenzia: {name}", "Mute: {name}")
    };
    let response = ui
        .interact(place, ui.scope_id().with(("mute", id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(RichText::new(&action));
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, muted, &action));
    response.clicked()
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
    fn the_lights_follow_sound_and_fader() {
        assert_eq!((height(0.0, 1.0), height(1.0, 1.0)), (0.0, 1.0));
        assert!(height(0.5, 0.3) < height(0.5, 0.9), "a fader up is louder");

        let mut meter = Meter::default();
        meter.follow(0.0, 0.5, 1.0);
        assert_eq!(meter.height, 0.0, "opening the page moves nothing");
        meter.follow(0.0, 0.8, 1.1);
        assert_eq!(meter.height, 0.8, "moved in silence");
        meter.follow(0.3, 0.9, 1.2);
        assert!(meter.height < 0.8, "with a sound, the sound");
        for i in 0..40 {
            meter.follow(0.0, 0.9, 2.0 + f64::from(i) * 0.05);
        }
        assert_eq!(meter.height, 0.0);
    }

    #[test]
    fn the_photo_lands_on_the_board() {
        let whole = Rect::from_min_size(pos2(40.0, 90.0), fit(vec2(700.0, 800.0)));
        let back = under_photo(photo_on(whole));
        assert!((back.min - whole.min).length() < 0.01);
        assert!((back.max - whole.max).length() < 0.01);
    }

    #[test]
    fn each_style_has_its_lights() {
        let both = [Color32::WHITE, Color32::RED];
        let show = |style, place| meter_colour(style, place, 0.7, 0.4, both);
        assert_eq!((show("Meter", 0.1), show("Meter", 0.6)), (both[1], both[0]));
        assert_eq!(
            (show("TwoColour", 0.6), show("TwoColour", 0.9)),
            (both[1], both[0])
        );
        assert_ne!(show("GradientMeter", 0.1), DARK);
        assert_eq!(show("GradientMeter", 0.6), DARK);
        assert_ne!(show("Gradient", 0.6), DARK);
    }
}
