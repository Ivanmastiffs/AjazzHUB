//! The two volumes of the headset side by side: the app's own slider,
//! upright.

use super::{Level, Side};
use crate::theme::{self, palette};
use crate::ui_kit as kit;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2,
    pos2, vec2,
};
use hub_i18n::tr;

/// Heights above and below the fader.
const HEAD: f32 = 132.0;
const FOOT: f32 = 62.0;
const BUTTON: f32 = 42.0;
/// The slider itself: no shorter than this.
const SHORTEST: f32 = 120.0;
/// Of the wheel of the mouse, percent.
const WHEEL: i32 = 4;

/// How tall the faders are in a panel with this much room.
pub fn height(room: f32) -> f32 {
    room.clamp(HEAD + SHORTEST + FOOT, 760.0)
}

/// One volume in `area`; the new level if the user changed it, `None` also
/// for a side Windows does not offer.
pub fn fader(ui: &mut egui::Ui, area: Rect, side: Side, level: Option<Level>) -> Option<Level> {
    let p = palette(ui);
    let x = area.center().x;
    let top = area.top();
    let name = match side {
        Side::Speakers => tr("Altoparlanti", "Speakers"),
        Side::Microphone => tr("Microfono", "Microphone"),
    };
    let live = level.is_some_and(|l| !l.muted);

    let badge = pos2(x, top + 24.0);
    let (disc, ink) = if live {
        (p.accent_soft, p.accent)
    } else {
        (p.raised, p.text_muted)
    };
    ui.painter().circle_filled(badge, 22.0, disc);
    icon(ui.painter(), badge, 22.0, side, ink);
    let words = |y: f32, text: &str, font, color| {
        ui.painter()
            .text(pos2(x, top + y), Align2::CENTER_CENTER, text, font, color);
    };
    words(64.0, name, theme::semibold(14.0), p.text_secondary);

    let Some(level) = level else {
        let why = tr("Non disponibile", "Not available");
        words(100.0, why, egui::FontId::proportional(12.5), p.text_muted);
        return None;
    };
    let mut new = level;

    // As wide as egui makes it: any wider and it would not be centred.
    let half = ui.spacing().interact_size.y / 2.0;
    let body = Rect::from_min_max(
        pos2(x - half, top + HEAD),
        pos2(x + half, area.bottom() - FOOT),
    );
    let place = egui::UiBuilder::new()
        .id_salt(("headset-volume", side))
        .max_rect(body)
        .layout(egui::Layout::top_down(egui::Align::Center));
    let response = ui
        .scope_builder(place, |ui| {
            ui.spacing_mut().slider_width = body.height();
            let slider = egui::Slider::new(&mut new.percent, 0..=100)
                .vertical()
                .show_value(false);
            if level.muted {
                ui.visuals_mut().selection.bg_fill = p.text_muted;
                ui.add(slider)
            } else {
                kit::slider(ui, slider)
            }
        })
        .inner
        .on_hover_cursor(CursorIcon::PointingHand);
    if ui.rect_contains_pointer(body) {
        // The page stays where it is.
        let turned = ui.input_mut(|i| {
            i.smooth_scroll_delta = Vec2::ZERO;
            let turn = |event: &egui::Event| match event {
                egui::Event::MouseWheel { delta, .. } if delta.y > 0.0 => WHEEL,
                egui::Event::MouseWheel { delta, .. } if delta.y < 0.0 => -WHEEL,
                _ => 0,
            };
            i.events.iter().map(turn).sum::<i32>()
        });
        new.percent = (i32::from(new.percent) + turned).clamp(0, 100) as u8;
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(new.percent), name));
    let button = Rect::from_min_max(
        pos2(area.left(), area.bottom() - BUTTON),
        area.right_bottom(),
    );
    if mute(ui, button, side, new.muted) {
        new.muted = !new.muted;
    }

    let number = format!("{}%", new.percent);
    let ink = if new.muted { p.text_muted } else { p.text };
    ui.painter().text(
        pos2(x, top + 100.0),
        Align2::CENTER_CENTER,
        number,
        theme::semibold(30.0),
        ink,
    );
    (new != level).then_some(new)
}

/// The mute button; true when pressed.
fn mute(ui: &mut egui::Ui, rect: Rect, side: Side, muted: bool) -> bool {
    let p = palette(ui);
    let id = ui.scope_id().with(("headset-mute", side));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let words = if muted {
        tr("Silenziato", "Muted")
    } else {
        tr("Silenzia", "Mute")
    };
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, muted, words));
    let t = ui
        .ctx()
        .animate_bool_with_time(id, muted, theme::anim(0.12));
    let idle = if response.hovered() {
        p.hover
    } else {
        p.raised
    };
    let ink = kit::lerp_color(p.text_secondary, p.on_accent, t);
    let painter = ui.painter();
    painter.rect(
        rect,
        12.0,
        kit::lerp_color(idle, p.accent, t),
        Stroke::new(
            1.0,
            if response.has_focus() {
                p.text
            } else {
                p.border
            },
        ),
        StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(words.to_owned(), egui::FontId::proportional(13.0), ink);
    let width = 18.0 + 7.0 + galley.size().x;
    let left = rect.center().x - width / 2.0;
    let sign = pos2(left + 9.0, rect.center().y);
    icon(painter, sign, 18.0, side, ink);
    painter.line_segment(
        [sign - Vec2::splat(7.0), sign + Vec2::splat(7.0)],
        Stroke::new(1.6, ink),
    );
    painter.galley(
        pos2(left + 25.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    response.clicked()
}

/// A wide button; `filled` (0..1) shows how far something is behind its
/// words. True when pressed.
pub fn action(
    ui: &mut egui::Ui,
    rect: Rect,
    side: Option<Side>,
    words: &str,
    filled: Option<f32>,
    enabled: bool,
    what: &str,
) -> bool {
    let p = palette(ui);
    let id = ui.scope_id().with(("headset-action", side));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let mut response = ui.interact(rect, id, sense).on_hover_text(what);
    if enabled {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, words));
    let ink = match filled {
        Some(_) => p.text,
        None if enabled => p.text_secondary,
        None => p.text_muted,
    };
    let painter = ui.painter();
    let fill = if enabled && response.hovered() {
        p.hover
    } else {
        p.raised
    };
    painter.rect_filled(rect, 12.0, fill);
    if let Some(part) = filled {
        // The same round shape, seen only up to there.
        let mut seen = rect;
        seen.max.x = rect.left() + rect.width() * part.clamp(0.0, 1.0);
        painter
            .with_clip_rect(seen.intersect(painter.clip_rect()))
            .rect_filled(rect, 12.0, p.accent);
    }
    let edge = if response.has_focus() {
        p.text
    } else {
        p.border
    };
    painter.rect_stroke(rect, 12.0, Stroke::new(1.0, edge), StrokeKind::Inside);
    let galley = painter.layout_no_wrap(words.to_owned(), egui::FontId::proportional(13.0), ink);
    let sign = if side.is_some() { 26.0 } else { 0.0 };
    let left = rect.center().x - (sign + galley.size().x) / 2.0;
    if let Some(side) = side {
        icon(painter, pos2(left + 9.0, rect.center().y), 18.0, side, ink);
    }
    let at = pos2(left + sign, rect.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, ink);
    response.clicked()
}

/// A loudspeaker or a microphone, `size` wide.
fn icon(painter: &Painter, centre: Pos2, size: f32, side: Side, color: Color32) {
    let s = size / 18.0;
    let at = |x: f32, y: f32| centre + vec2(x - 9.0, y - 9.0) * s;
    let stroke = Stroke::new(1.5 * s, color);
    // Part of a circle, from one angle to another (degrees, clockwise).
    let arc = |middle: Pos2, radius: f32, from: f32, to: f32| {
        let points = (0..=12)
            .map(|k| {
                let angle = egui::lerp(from..=to, k as f32 / 12.0).to_radians();
                middle + Vec2::angled(angle) * radius * s
            })
            .collect();
        painter.add(Shape::line(points, stroke));
    };
    match side {
        Side::Speakers => {
            painter.rect_filled(Rect::from_min_max(at(1.5, 6.4), at(5.6, 11.6)), s, color);
            painter.add(Shape::convex_polygon(
                vec![at(5.0, 6.4), at(9.2, 2.8), at(9.2, 15.2), at(5.0, 11.6)],
                color,
                Stroke::NONE,
            ));
            arc(at(9.0, 9.0), 3.4, -45.0, 45.0);
            arc(at(9.0, 9.0), 6.8, -48.0, 48.0);
        }
        Side::Microphone => {
            painter.rect_filled(
                Rect::from_min_max(at(6.4, 1.2), at(11.6, 10.4)),
                2.6 * s,
                color,
            );
            arc(at(9.0, 7.8), 5.2, 0.0, 180.0);
            painter.line_segment([at(9.0, 13.0), at(9.0, 16.2)], stroke);
            painter.line_segment([at(6.0, 16.2), at(12.0, 16.2)], stroke);
        }
    }
}
