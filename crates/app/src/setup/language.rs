//! The first screen of the setup: the language, on an arc beside a globe of
//! dots that turns to where it is spoken.

use crate::theme::{self, palette};
use config::Language;
use eframe::egui::{
    self, Color32, FontId, Galley, Painter, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2,
};
use i18n::tr;
use std::sync::Arc;

/// The land as dots, 5 bytes each: latitude and longitude in hundredths of a
/// degree (i16 LE), then 1 in Italy, 2 in the United Kingdom, 0 elsewhere.
/// Made from the coastlines of Natural Earth (see NOTICE).
const LAND: &[u8] = include_bytes!("../../assets/setup/land.bin");
/// Between the lines of dots, in degrees, as in the file.
const STEP: f32 = 2.4;

/// How far apart the languages are on the arc.
const TURN: f32 = 0.24;
/// How long the globe and the arc take to turn (s).
const GLIDE: f32 = 0.55;

/// One line of the arc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    /// The language of Windows.
    System,
    These(Language),
}

const CHOICES: [Choice; 3] = [
    Choice::System,
    Choice::These(Language::English),
    Choice::These(Language::Italian),
];

fn name(language: Language) -> &'static str {
    match language {
        Language::Italian => "Italiano",
        Language::English => "English",
    }
}

/// Where the globe turns to, and the dots lit there.
fn home(language: Language) -> (Vec2, u8) {
    match language {
        Language::Italian => (vec2(12.5, 42.5), 1),
        Language::English => (vec2(-1.5, 53.0), 2),
    }
}

/// The language Windows speaks; English if it is not one of ours.
fn of_windows() -> Language {
    const ITALIAN: u16 = 0x10;
    // SAFETY: plain call. The low ten bits are the language, without the
    // country.
    let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    if id & 0x3FF == ITALIAN {
        Language::Italian
    } else {
        Language::English
    }
}

pub struct Picker {
    chosen: usize,
    system: Language,
    /// How far the user has turned the globe by hand, in degrees.
    dragged: Vec2,
    /// Wheel movement not yet turned into a step.
    wheel: f32,
}

impl Picker {
    pub fn new() -> Self {
        Self {
            chosen: 0,
            system: of_windows(),
            dragged: Vec2::ZERO,
            wheel: 0.0,
        }
    }

    pub fn language(&self) -> Language {
        match CHOICES[self.chosen] {
            Choice::System => self.system,
            Choice::These(language) => language,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let p = palette(ui);
        let area = ui.max_rect();
        let radius = (area.height() * 0.36).min(area.width() * 0.25);
        let centre = pos2(
            area.left() + area.width() * 0.31,
            area.top() + area.height() * 0.46,
        );
        self.keys(ui);

        let globe = Rect::from_center_size(centre, Vec2::splat(radius * 2.0));
        let hand = ui
            .interact(globe, ui.scope_id().with("globe"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        if hand.dragged() {
            self.dragged += hand.drag_delta() * vec2(-1.0, 1.0) * (90.0 / radius);
            self.dragged.y = self.dragged.y.clamp(-60.0, 30.0);
        }
        let ctx = ui.ctx().clone();
        let glide = |what: &str, to: f32| {
            let id = egui::Id::unique(("setup-language", what));
            ctx.animate_value_with_time(id, to, theme::anim(GLIDE))
        };
        let (at, lit) = home(self.language());
        let towards = vec2(
            glide("longitude", at.x + self.dragged.x),
            glide("latitude", at.y + self.dragged.y),
        );
        // Tilted: the place chosen is in the upper half, as on a desk globe.
        paint_globe(ui, centre, radius, towards - vec2(0.0, 24.0), lit, at);

        let turned = glide("arc", self.chosen as f32);
        for i in 0..CHOICES.len() {
            let away = i as f32 - turned;
            if self.line(ui, centre, radius * 1.32, i, away) {
                self.choose(i);
            }
        }

        let words = match (CHOICES[self.chosen], self.language()) {
            (Choice::System, Language::Italian) => "Cygnus parlerà italiano, come Windows.",
            (Choice::System, Language::English) => "Cygnus will speak English.",
            (_, Language::Italian) => "Cygnus parlerà italiano.",
            (_, Language::English) => "Cygnus will speak English.",
        };
        let galley = ui.painter().layout_no_wrap(
            words.to_owned(),
            FontId::proportional(13.5),
            p.text_secondary,
        );
        let (icon, gap) = (13.0, 9.0);
        let left = area.center().x - (icon + gap + galley.size().x) / 2.0;
        let y = area.bottom() - 14.0;
        small_globe(
            ui.painter(),
            pos2(left + icon / 2.0, y),
            icon / 2.0,
            p.text_secondary,
        );
        let at = pos2(left + icon + gap, y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, p.text_secondary);
    }

    fn choose(&mut self, i: usize) {
        self.chosen = i;
        self.dragged = Vec2::ZERO;
    }

    /// Arrows and wheel go along the arc.
    fn keys(&mut self, ui: &egui::Ui) {
        let (up, down, wheel) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.smooth_scroll_delta().y,
            )
        });
        self.wheel += wheel;
        let mut to = self.chosen as isize - isize::from(up) + isize::from(down);
        if self.wheel.abs() >= 40.0 {
            to -= self.wheel.signum() as isize;
            self.wheel = 0.0;
        }
        let to = to.clamp(0, CHOICES.len() as isize - 1) as usize;
        if to != self.chosen {
            self.choose(to);
        }
    }

    /// One language, `away` places from the chosen one; whether it was
    /// clicked.
    fn line(&self, ui: &mut egui::Ui, centre: Pos2, radius: f32, i: usize, away: f32) -> bool {
        let p = palette(ui);
        let near = (1.0 - away.abs()).clamp(0.0, 1.0);
        let (words, after) = match CHOICES[i] {
            Choice::System => (
                tr("Come il sistema", "Same as the system"),
                Some(format!(" · {}", name(self.system))),
            ),
            Choice::These(language) => (name(language), None),
        };
        // The one chosen grows; its letters are laid out at one size only.
        let font = if near > 0.5 {
            theme::semibold(18.0)
        } else {
            FontId::proportional(17.0)
        };
        let angle = away * TURN;
        let dim = 1.0 - (away.abs() - 1.0).max(0.0) * 0.35;
        let ink = mix(p.text_muted, p.text, near).gamma_multiply(dim);
        let main = ui
            .painter()
            .layout_no_wrap(words.to_owned(), font.clone(), ink);
        let width = main.size().x;
        let whole = Rect::from_min_size(
            pos2(radius, -main.size().y / 2.0),
            vec2(width, main.size().y),
        );
        let seen = whole.expand2(vec2(10.0, 6.0));
        let turn = egui::emath::Rot2::from_angle(angle);
        let corners = [
            seen.left_top(),
            seen.right_top(),
            seen.left_bottom(),
            seen.right_bottom(),
        ];
        let hit = Rect::from_points(&corners.map(|c| centre + turn * c.to_vec2()));
        let response = ui
            .interact(hit, ui.scope_id().with(("language", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
        let ink = if response.hovered() { p.text } else { ink };

        let mut x = radius;
        let painter = ui.painter().clone();
        let put = |galley: Arc<Galley>, color: Color32, x: f32| {
            let size = galley.size();
            let at = centre + turn * vec2(x, -size.y / 2.0);
            let text = egui::epaint::TextShape::new(at, galley, color)
                .with_override_text_color(color)
                .with_angle(angle);
            painter.add(text);
            size.x
        };
        // The brackets open around the one chosen as it arrives.
        let bracket = p.accent.gamma_multiply(near * near);
        let gap = 7.0 + 8.0 * (1.0 - near);
        let one = |c: &str| ui.painter().layout_no_wrap(c.to_owned(), font.clone(), ink);
        let open = one("[");
        let open_at = x - gap - open.size().x;
        put(open, bracket, open_at);
        x += put(main, ink, x);
        if let Some(after) = after {
            let font = FontId::proportional(15.0);
            let galley = ui.painter().layout_no_wrap(after, font, p.text_secondary);
            x += put(galley, p.text_secondary.gamma_multiply(near), x);
        }
        put(one("]"), bracket, x + gap);
        response.clicked()
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// Where a place is seen, in radii from the centre of the globe, when it is
/// turned to `towards`, and how near it is (1 in the middle, 0 on the edge).
/// None behind.
fn seen(place: Vec2, towards: Vec2) -> Option<(Vec2, f32)> {
    let [lon, lat] = [place.x - towards.x, place.y].map(f32::to_radians);
    let middle = towards.y.to_radians();
    let near = middle.sin() * lat.sin() + middle.cos() * lat.cos() * lon.cos();
    let x = lat.cos() * lon.sin();
    let y = middle.cos() * lat.sin() - middle.sin() * lat.cos() * lon.cos();
    (near > 0.0).then_some((vec2(x, -y), near))
}

fn paint_globe(ui: &egui::Ui, centre: Pos2, radius: f32, towards: Vec2, lit: u8, at: Vec2) {
    let p = palette(ui);
    let painter = ui.painter();
    // A faint light around it, then the globe itself.
    let glow = if ui.visuals().dark_mode { 0.05 } else { 0.035 };
    for i in 0..8 {
        let r = radius * (1.01 + 0.012 * i as f32);
        let faint = p.accent.gamma_multiply(glow * (1.0 - i as f32 / 8.0));
        painter.circle_filled(centre, r, faint);
    }
    painter.circle_filled(centre, radius, mix(p.canvas, p.surface, 0.45));

    let size = radius * STEP.to_radians();
    let dot = |place: Vec2, big: f32, color: Color32| {
        if let Some((v, near)) = seen(place, towards) {
            // Smaller and dimmer towards the edge.
            let r = size * big * (0.55 + 0.45 * near);
            let dim = (0.25 + near * 1.1).min(1.0);
            painter.circle_filled(centre + v * radius, r, color.gamma_multiply(dim));
        }
    };
    let sea = p.text_muted.gamma_multiply(0.16);
    let rows = (180.0 / (STEP * 1.6)).round() as i32;
    for row in 0..rows {
        let lat = -90.0 + (row as f32 + 0.5) * 180.0 / rows as f32;
        let n = (360.0 * lat.to_radians().cos() / (STEP * 1.6))
            .round()
            .max(1.0) as i32;
        for k in 0..n {
            dot(vec2(-180.0 + k as f32 * 360.0 / n as f32, lat), 0.16, sea);
        }
    }
    for d in LAND.as_chunks::<5>().0 {
        let degrees = |a: u8, b: u8| f32::from(i16::from_le_bytes([a, b])) / 100.0;
        let place = vec2(degrees(d[2], d[3]), degrees(d[0], d[1]));
        if d[4] == lit {
            dot(place, 0.42, p.accent);
        } else {
            dot(place, 0.32, p.text_secondary);
        }
    }
    pin(painter, centre, radius, seen(at, towards), p.accent);
}

/// The globe beside the words at the bottom.
fn small_globe(painter: &Painter, centre: Pos2, r: f32, color: Color32) {
    let stroke = Stroke::new(1.1, color);
    painter.circle_stroke(centre, r, stroke);
    painter.add(egui::epaint::EllipseShape::stroke(
        centre,
        vec2(r * 0.45, r),
        stroke,
    ));
    painter.hline(centre.x - r..=centre.x + r, centre.y, stroke);
}

/// The mark on the place chosen, with a ring that widens around it.
fn pin(painter: &Painter, centre: Pos2, radius: f32, at: Option<(Vec2, f32)>, color: Color32) {
    let Some((v, _)) = at else { return };
    let at = centre + v * radius;
    let ring = radius * 0.24;
    painter.circle_stroke(at, ring, Stroke::new(1.0, color.gamma_multiply(0.28)));
    let steps = 24;
    for i in 0..steps {
        // A soft light, brighter in the middle.
        let r = ring * (1.0 - i as f32 / steps as f32);
        painter.circle_filled(at, r, color.gamma_multiply(0.012));
    }
    painter.circle_filled(at, 5.0, color);
    painter.circle_filled(at, 2.0, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_in_the_middle_is_seen_in_the_middle() {
        let place = vec2(12.5, 42.5);
        let (v, near) = seen(place, place).unwrap();
        assert!(v.length() < 1e-4 && (near - 1.0).abs() < 1e-4);
        // North is up, east is on the right, the other side is hidden.
        assert!(seen(place + vec2(0.0, 10.0), place).unwrap().0.y < -0.1);
        assert!(seen(place + vec2(10.0, 0.0), place).unwrap().0.x > 0.1);
        assert_eq!(seen(vec2(-167.5, -42.5), place), None);
    }

    #[test]
    fn both_languages_have_a_place_with_dots() {
        assert_eq!(LAND.len() % 5, 0);
        for language in [Language::Italian, Language::English] {
            let (_, lit) = home(language);
            assert!(LAND.as_chunks::<5>().0.iter().any(|d| d[4] == lit));
        }
    }

    #[test]
    fn arrows_go_along_the_arc_and_stop_at_its_ends() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut picker = Picker::new();
        let press = |picker: &mut Picker, key| {
            let events = [true, false].map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            });
            let input = egui::RawInput {
                events: events.to_vec(),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| picker.ui(ui));
            out.textures_delta.clear();
        };
        assert_eq!(picker.language(), picker.system);
        press(&mut picker, egui::Key::ArrowUp);
        assert_eq!(picker.chosen, 0);
        press(&mut picker, egui::Key::ArrowDown);
        assert_eq!(picker.language(), Language::English);
        for _ in 0..3 {
            press(&mut picker, egui::Key::ArrowDown);
        }
        assert_eq!(picker.language(), Language::Italian);
    }
}
