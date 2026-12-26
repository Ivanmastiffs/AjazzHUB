//! The routing table, arranged as in GoXLR Utility: the inputs across, the
//! outputs down, a tick where one reaches the other.

use super::Goxlr;
use super::pages::{INPUTS, OUTPUTS, available};
use crate::theme::palette;
use crate::ui_kit as kit;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use hub_i18n::tr;
use serde_json::json;

pub fn ui(ui: &mut egui::Ui, g: &mut Goxlr) {
    kit::panel(ui, |ui| table(ui, g));
}

fn table(ui: &mut egui::Ui, g: &mut Goxlr) {
    const GAP: f32 = 4.0;
    const SIDE: f32 = 28.0;
    const NAMES: f32 = 116.0;
    const ROW: f32 = 36.0;
    let p = palette(ui);
    let outputs = available(g, OUTPUTS, "");
    let columns = INPUTS.len() as f32;
    let width = ui.available_width().max(620.0);
    let cell = (width - SIDE - NAMES - GAP * (columns + 1.0)) / columns;
    let height = (ROW + GAP) * (outputs.len() as f32 + 2.0) - GAP;
    let (whole, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter().clone();
    let font = FontId::proportional(14.0);
    let row = |i: usize| whole.top() + (ROW + GAP) * i as f32;
    let column = |i: usize| whole.left() + SIDE + NAMES + GAP * 2.0 + (cell + GAP) * i as f32;
    let head = |r: Rect, text: &str, fill: Color32| {
        painter.rect_filled(r, 4.0, fill);
        painter.with_clip_rect(r).text(
            r.center(),
            Align2::CENTER_CENTER,
            text,
            font.clone(),
            p.text,
        );
    };

    let across = Rect::from_min_max(pos2(column(0), row(0)), pos2(whole.right(), row(0) + ROW));
    head(across, tr("Ingressi", "Inputs"), p.hover);
    for (x, (_, it, en)) in INPUTS.iter().enumerate() {
        let r = Rect::from_min_size(pos2(column(x), row(1)), vec2(cell, ROW));
        head(r, tr(it, en), p.raised);
    }
    let down = Rect::from_min_max(
        pos2(whole.left(), row(2)),
        pos2(whole.left() + SIDE, whole.bottom()),
    );
    painter.rect_filled(down, 4.0, p.hover);
    let text = painter.layout_no_wrap(tr("Uscite", "Outputs").to_owned(), font.clone(), p.text);
    // Turned a quarter to the left, it goes up from its corner.
    let corner = down.center() + vec2(-text.size().y, text.size().x) / 2.0;
    painter.add(
        egui::epaint::TextShape::new(corner, text, p.text).with_angle(-std::f32::consts::FRAC_PI_2),
    );

    for (y, (output, it, en)) in outputs.iter().enumerate() {
        let output_name = tr(it, en);
        let place = pos2(whole.left() + SIDE + GAP, row(y + 2));
        let r = Rect::from_min_size(place, vec2(NAMES, ROW));
        head(r, output_name, p.raised);
        for (x, (input, it, en)) in INPUTS.iter().enumerate() {
            let r = Rect::from_min_size(pos2(column(x), row(y + 2)), vec2(cell, ROW));
            if !routable(input, output) {
                painter.rect_filled(r, 4.0, p.raised.gamma_multiply(0.35));
                continue;
            }
            let at = format!("/router/{input}/{output}");
            let mut on = g.on(&at);
            let id = ui.scope_id().with(("route", x, y));
            let response = ui
                .interact(r, id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                on = !on;
                g.set(&at, json!(on));
            }
            let name = format!("{} → {output_name}", tr(it, en));
            response
                .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &name));
            let fill = if response.hovered() {
                p.hover
            } else {
                p.raised
            };
            painter.rect_filled(r, 4.0, fill);
            if response.has_focus() {
                painter.rect_stroke(r, 4.0, Stroke::new(1.5, p.accent), StrokeKind::Inside);
            }
            if on {
                let c = r.center();
                painter.circle_filled(c, 9.0, p.accent);
                let tick = [vec2(-4.0, 0.2), vec2(-1.2, 3.0), vec2(4.2, -2.8)].map(|d| c + d);
                painter.line(tick.to_vec(), Stroke::new(2.0, p.on_accent));
            }
        }
    }
}

/// The chat is never sent back to itself.
fn routable(input: &str, output: &str) -> bool {
    !(input == "Chat" && output == "ChatMic")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chat_cannot_be_sent_to_itself() {
        assert!(!routable("Chat", "ChatMic"));
        assert!(routable("Microphone", "ChatMic"));
    }
}
