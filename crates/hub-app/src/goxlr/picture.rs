//! The board drawn on the home screen and on the Mixer and Lighting pages: its faders move with the
//! real ones and can be used with the mouse. As in GoXLR Utility it shows the
//! colours that were chosen, not what the lights are doing.
//!
//! It is GoXLR Utility's own drawing (see NOTICE), taken apart once: the
//! board without faders and lights, one fader, and the lights, which are
//! then tinted in the user's colours. Only "MINI" is not in it: it comes
//! from TC-Helicon's photo. There is no drawing of the white board.

use super::pages::{CHANNELS, FADERS, percent, volume};
use super::{Goxlr, PHOTO_PNG, lighting, texture};
use crate::configurator::photo_view;
use crate::tilt::{Body, Tilt};
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, RichText, Sense, Vec2, pos2, vec2};
use hub_i18n::tr;
use image::{Rgba, RgbaImage};
use serde_json::json;
use std::time::Duration;

const PICTURE_PNG: &[u8] = include_bytes!("../../assets/goxlr/goxlr-mini.png");
const SIZE: Vec2 = vec2(975.0, 1271.0);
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

/// A light beside a fader, as GoXLR Utility shows it: `place` from 1 at the
/// bottom to 15 at the top, `volume` from 0 to 255.
fn meter_colour(style: &str, place: usize, volume: i64, [top, bottom]: [Color32; 2]) -> Color32 {
    let lights = METER_LIGHTS as f32;
    let lit = (place as f32) < (lights / 255.0 * volume as f32 + 0.25).ceil();
    match (style.starts_with("Gradient"), lit) {
        (true, true) => bottom.lerp_to_gamma(top, place as f32 / lights),
        (true, false) => DARK,
        (false, true) => bottom,
        (false, false) => top,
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
    paint(painter, g, whole, tilt, sides);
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
        let over = if used { hands(ui, g, whole) } else { None };
        paint(ui.painter(), g, whole, Tilt::default(), false);
        if let Some(name) = over {
            let round = 6.0 * whole.width() / SIZE.x;
            let light = Color32::from_white_alpha(14);
            ui.painter().rect_filled(name, round, light);
        }
    }
    whole
}

/// The board itself: faders where they are, in the colours chosen.
fn paint(painter: &egui::Painter, g: &Goxlr, whole: Rect, tilt: Tilt, sides: bool) {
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
    let put = |texture: &egui::TextureHandle, r: Rect| {
        let places = [whole, on(r)];
        tilt.image(painter, texture.id(), places, everything, Color32::WHITE);
    };
    let blink = ctx.input(|i| i.time).rem_euclid(1.0) < 0.5;
    let mut flashing = false;
    let colours =
        |at: &str| ["one", "two"].map(|n| colour(g.text(&format!("{at}/colours/colour_{n}"))));

    shine(LOGO, colour(g.text("/lighting/simple/Accent/colour_one")));
    put(&parts.mini, MINI);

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
        for place in 0..METER_LIGHTS {
            let colour = meter_colour(style, METER_LIGHTS - place, lit, both);
            for side in 0..2 {
                shine(meter_light(i, side, place).expand(1.0), colour);
            }
        }
        let size = vec2(FADER_SIZE[0] as f32, FADER_SIZE[1] as f32);
        put(
            &parts.fader,
            Rect::from_min_size(pos2(left, fader_top(level)), size),
        );
        // What it controls, when it is not what the board says.
        let mut reading = format!("{}%", percent(lit));
        if channel != PRINTED[i] {
            reading = format!("{} {reading}", shown(channel));
        }
        let middle = at(pos2(left + size.x / 2.0, VOLUME_Y));
        tilt.text(painter, whole, middle, reading, (23.0 * scale).max(9.0));

        let state = g.text(&format!("{status}/mute_state"));
        let button = format!("/lighting/buttons/Fader{}Mute", i + 1);
        let style = g.text(&format!("{button}/off_style"));
        shine(
            mute_button(i),
            button_colour(style, state, colours(&button), blink),
        );
        flashing |= state == "MutedToAll";
    }

    let state = g.text("/cough_button/state");
    flashing |= state == "MutedToAll";
    for (button, place, state) in [("Bleep", BLEEP, ""), ("Cough", MIC, state)] {
        let button = format!("/lighting/buttons/{button}");
        let style = g.text(&format!("{button}/off_style"));
        shine(place, button_colour(style, state, colours(&button), blink));
    }
    if flashing {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// What a channel is called on the board.
fn shown(channel: &str) -> &'static str {
    CHANNELS
        .iter()
        .find(|(key, _, _)| *key == channel)
        .map_or("", |(_, _, en)| *en)
}

/// The mouse on the board drawn in `whole`; the name it is on, if any.
fn hands(ui: &mut egui::Ui, g: &mut Goxlr, whole: Rect) -> Option<Rect> {
    let scale = whole.width() / SIZE.x;
    let at = |p: Pos2| whole.min + p.to_vec2() * scale;
    let on = |r: Rect| Rect::from_min_max(at(r.min), at(r.max));
    let mut over = None;
    for (i, name) in FADERS.into_iter().enumerate() {
        let status = format!("/fader_status/{name}");
        let channel = g.text(&format!("{status}/channel")).to_owned();
        let shown = shown(&channel);
        let left = FADER_X[i] as f32;
        let middle = left + FADER_SIZE[0] as f32 / 2.0;

        // The name: a click changes what the fader controls.
        let place = Rect::from_min_max(
            pos2(middle - COLUMN / 2.0 + 4.0, NAMES_Y[0] - 8.0),
            pos2(middle + COLUMN / 2.0 - 4.0, NAMES_Y[1] + 4.0),
        );
        let response = ui
            .interact(on(place), ui.scope_id().with(("name", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tr("Scegli il canale", "Choose the channel"));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, shown));
        if response.hovered() {
            over = Some(on(place));
        }
        let mut chosen = None;
        egui::Popup::menu(&response).show(|ui| {
            for (key, _, en) in CHANNELS {
                if ui.selectable_label(*key == channel, *en).clicked() {
                    chosen = Some(*key);
                }
            }
        });
        if let Some(new) = chosen.filter(|new| *new != channel) {
            g.set(&format!("{status}/channel"), json!(new));
            continue;
        }

        let volume_place = format!("/levels/volumes/{channel}");
        let track = Rect::from_min_max(
            pos2(left - 4.0, TRAVEL[0]),
            pos2(
                left + FADER_SIZE[0] as f32 + 4.0,
                TRAVEL[1] + FADER_SIZE[1] as f32,
            ),
        );
        let id = ui.scope_id().with(("fader", i));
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
        }
        let level = percent(g.number(&volume_place)) as f64;
        response.widget_info(|| egui::WidgetInfo::slider(true, level, shown));

        let state = g.text(&format!("{status}/mute_state")).to_owned();
        if press(ui, on(mute_button(i)), i, &state, shown) {
            let new = toggled(&state);
            g.set(&format!("{status}/mute_state"), json!(new));
        }
    }
    // A button that mutes while held is only for the finger.
    let state = g.text("/cough_button/state").to_owned();
    if g.on("/cough_button/is_toggle")
        && press(ui, on(MIC), 9, &state, tr("Microfono", "Microphone"))
    {
        g.set("/cough_button/state", json!(toggled(&state)));
    }
    over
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
    fn the_photo_lands_on_the_board() {
        let whole = Rect::from_min_size(pos2(40.0, 90.0), fit(vec2(700.0, 800.0)));
        let back = under_photo(photo_on(whole));
        assert!((back.min - whole.min).length() < 0.01);
        assert!((back.max - whole.max).length() < 0.01);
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
