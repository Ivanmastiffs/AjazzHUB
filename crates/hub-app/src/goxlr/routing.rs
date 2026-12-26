//! The routing table: the inputs across, the outputs down, a tick where one
//! hears the other. The line under it says in words what the mouse is on.

use super::pages::{INPUTS, Name, Names, OUTPUTS, available, label, percent, volume, wide_slider};
use super::{Goxlr, icons};
use crate::theme::{self, palette};
use crate::ui_kit as kit;
use eframe::egui::{self, Align2, CursorIcon, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use hub_i18n::tr;
use serde_json::json;

const MONITOR: &str = "/levels/output_monitor";
const RECORDING: &str = "/settings/vod_mode";
const CORNER: f32 = 4.0;
const VOLUMES: Names = &[
    ("Headphones", "Volume cuffie", "Headphones volume"),
    ("LineOut", "Volume Line Out", "Line Out volume"),
    ("MicMonitor", "Ascolto del microfono", "Mic monitor"),
];

pub fn ui(ui: &mut egui::Ui, g: &mut Goxlr) {
    let outputs = available(g, OUTPUTS, "");
    kit::panel(ui, |ui| {
        table(ui, g, &outputs);
    });
    kit::panel(ui, |ui| listening(ui, g, &outputs));
}

/// Where the places of the table are.
struct Grid {
    whole: Rect,
    cell: f32,
}

impl Grid {
    /// The bar that says "outputs", and the names beside it.
    const BAR: f32 = 32.0;
    const NAMES: f32 = 150.0;
    const ROW: f32 = 46.0;
    /// The bar that says "inputs", and the names under it.
    const TITLE: f32 = 32.0;
    const HEAD: f32 = 74.0;
    const GAP: f32 = 4.0;

    fn height(rows: usize) -> f32 {
        Self::TITLE + Self::GAP + Self::HEAD + (Self::ROW + Self::GAP) * rows as f32
    }

    fn new(whole: Rect) -> Self {
        let columns = INPUTS.len() as f32;
        let names = Self::BAR + Self::GAP + Self::NAMES;
        let cell = (whole.width() - names) / columns - Self::GAP;
        Self { whole, cell }
    }

    fn left(&self, column: usize) -> f32 {
        let names = Self::BAR + Self::GAP + Self::NAMES + Self::GAP;
        self.whole.left() + names + (self.cell + Self::GAP) * column as f32
    }

    fn top(&self, row: usize) -> f32 {
        let heads = Self::TITLE + Self::GAP + Self::HEAD + Self::GAP;
        self.whole.top() + heads + (Self::ROW + Self::GAP) * row as f32
    }

    fn input(&self, column: usize) -> Rect {
        let min = pos2(
            self.left(column),
            self.whole.top() + Self::TITLE + Self::GAP,
        );
        Rect::from_min_size(min, vec2(self.cell, Self::HEAD))
    }

    fn output(&self, row: usize) -> Rect {
        let min = pos2(self.whole.left() + Self::BAR + Self::GAP, self.top(row));
        Rect::from_min_size(min, vec2(Self::NAMES, Self::ROW))
    }

    fn place(&self, column: usize, row: usize) -> Rect {
        let min = pos2(self.left(column), self.top(row));
        Rect::from_min_size(min, vec2(self.cell, Self::ROW))
    }

    fn inputs(&self) -> Rect {
        let min = pos2(self.left(0), self.whole.top());
        Rect::from_min_max(min, pos2(self.whole.right(), min.y + Self::TITLE))
    }

    fn outputs(&self) -> Rect {
        let min = pos2(self.whole.left(), self.top(0));
        Rect::from_min_max(min, pos2(min.x + Self::BAR, self.whole.bottom()))
    }
}

fn table(ui: &mut egui::Ui, g: &mut Goxlr, outputs: &[Name]) {
    let p = palette(ui);
    let size = vec2(ui.available_width().max(620.0), Grid::height(outputs.len()));
    let (whole, _) = ui.allocate_exact_size(size, Sense::hover());
    let grid = Grid::new(whole);
    let painter = ui.painter().clone();
    let pointer = ui.input(|i| i.pointer.hover_pos());
    // The sounds may change at any moment.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
    let is_on = |r: Rect| pointer.is_some_and(|at| r.expand(Grid::GAP / 2.0).contains(at));
    let mut under = None;
    // The row and the column under the mouse, to be told from the others.
    let over = |column: usize, row: usize| {
        pointer.is_some_and(|at| {
            let r = grid.place(column, row).expand(Grid::GAP / 2.0);
            let last = grid.place(INPUTS.len() - 1, outputs.len() - 1).max;
            let table = Rect::from_min_max(grid.place(0, 0).min, last);
            table.contains(at) && (r.x_range().contains(at.x) || r.y_range().contains(at.y))
        })
    };

    for (row, (output, it, en)) in outputs.iter().enumerate() {
        let output_name = tr(it, en);
        let from = follows(g, output);
        for (column, (input, it, en)) in INPUTS.iter().enumerate() {
            let r = grid.place(column, row);
            if is_on(r) {
                under = Some((column, row));
            }
            if !routable(input, output) {
                painter.rect_filled(r, CORNER, p.raised.gamma_multiply(0.35));
                continue;
            }
            let mut on = reaches(g, input, output);
            // What the headphones copy is not chosen here.
            let free = from.is_none() || follows_stream(g, output);
            let sense = if free { Sense::click() } else { Sense::hover() };
            let id = ui.scope_id().with(("route", column, row));
            let mut response = ui.interact(r, id, sense);
            if free {
                response = response.on_hover_cursor(CursorIcon::PointingHand);
            }
            if response.clicked() {
                on = !on;
                own_ticks(g, output);
                g.set(&place(input, output), json!(on));
            }
            let name = format!("{} → {output_name}", tr(it, en));
            response
                .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, free, on, &name));
            let faint = if free { 1.0 } else { 0.45 };
            let fill = if response.hovered() && free {
                p.hover
            } else if over(column, row) {
                kit::lerp_color(p.raised, p.hover, 0.45)
            } else {
                p.raised
            };
            painter.rect_filled(r, CORNER, fill);
            if response.has_focus() {
                painter.rect_stroke(r, CORNER, Stroke::new(1.5, p.accent), StrokeKind::Inside);
            }
            let c = r.center();
            if on {
                painter.circle_filled(c, 10.0, p.accent.gamma_multiply(faint));
                let tick = [vec2(-4.4, 0.2), vec2(-1.3, 3.3), vec2(4.6, -3.1)].map(|d| c + d);
                painter.line(tick.to_vec(), Stroke::new(2.0, p.on_accent));
            }
        }
    }

    // The names last: those of the place under the mouse stand out.
    let font = theme::semibold((grid.cell / 5.2).clamp(10.5, 14.0));
    let name = |r: Rect, text: &str, lit: bool| {
        painter.rect_filled(r, CORNER, if lit { p.hover } else { p.raised });
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            text,
            font.clone(),
            p.text,
        );
    };
    let icon = |at: egui::Pos2, key: &str, lit: bool| {
        let ink = if lit { p.accent } else { p.text_secondary };
        icons::paint(
            &painter,
            Rect::from_center_size(at, vec2(20.0, 20.0)),
            key,
            ink,
        );
    };
    for (column, (input, it, en)) in INPUTS.iter().enumerate() {
        let lit = under.is_some_and(|(c, _)| c == column);
        let r = grid.input(column);
        painter.rect_filled(r, CORNER, if lit { p.hover } else { p.raised });
        icon(pos2(r.center().x, r.top() + 20.0), input, lit);
        let at = pos2(r.center().x, r.top() + 45.0);
        painter.text(at, Align2::CENTER_CENTER, tr(it, en), font.clone(), p.text);
        if let Some(level) = level(g, input) {
            let bar = Rect::from_min_max(
                pos2(r.left() + 12.0, r.bottom() - 12.0),
                pos2(r.right() - 12.0, r.bottom() - 8.0),
            );
            painter.rect_filled(bar, 2.0, p.border.gamma_multiply(0.9));
            let lit = bar.with_max_x(bar.left() + bar.width() * level);
            painter.rect_filled(lit, 2.0, p.success);
        }
    }
    for (row, (output, it, en)) in outputs.iter().enumerate() {
        let lit = under.is_some_and(|(_, r)| r == row);
        let r = grid.output(row);
        painter.rect_filled(r, CORNER, if lit { p.hover } else { p.raised });
        icon(pos2(r.left() + 22.0, r.center().y), output, lit);
        let at = pos2(r.left() + 42.0, r.center().y);
        painter.text(at, Align2::LEFT_CENTER, tr(it, en), font.clone(), p.text);
    }
    name(grid.inputs(), tr("Ingressi", "Inputs"), false);
    // The outputs' own bar reads upwards.
    let bar = grid.outputs();
    painter.rect_filled(bar, CORNER, p.raised);
    let text = tr("Uscite", "Outputs").to_owned();
    let text = painter.layout_no_wrap(text, font.clone(), p.text);
    let at = bar.center() + vec2(-text.size().y, text.size().x) / 2.0;
    let upwards = egui::epaint::TextShape::new(at, text, p.text);
    painter.add(upwards.with_angle(-std::f32::consts::FRAC_PI_2));

    ui.add_space(6.0);
    let text = match under {
        Some((column, row)) => in_words(g, INPUTS[column], outputs[row]),
        None => tr(
            "Clicca una casella per mandare un ingresso a un'uscita.",
            "Click a box to send an input to an output.",
        )
        .to_owned(),
    };
    ui.label(egui::RichText::new(text).color(p.text_secondary));
}

/// What the headphones hear, and how loud each output is.
fn listening(ui: &mut egui::Ui, g: &mut Goxlr, outputs: &[Name]) {
    let old = g.text(MONITOR).to_owned();
    let names: Vec<(&str, &str)> = outputs.iter().map(|(k, it, en)| (*k, tr(it, en))).collect();
    let mut now = old.as_str();
    kit::with_label(ui, tr("In cuffia senti", "The headphones play"), |ui| {
        kit::segmented(ui, &mut now, &names);
    });
    if now != old {
        g.set(MONITOR, json!(now));
    }
    ui.add_space(4.0);
    kit::divider(ui);
    ui.add_space(8.0);
    ui.spacing_mut().item_spacing.x = 28.0;
    ui.columns(VOLUMES.len(), |columns| {
        for (ui, (channel, it, en)) in columns.iter_mut().zip(VOLUMES) {
            ui.spacing_mut().item_spacing.x = 8.0;
            let at = format!("/levels/volumes/{channel}");
            let mut v = percent(g.number(&at));
            ui.label(egui::RichText::new(tr(it, en)).color(palette(ui).text_secondary));
            if wide_slider(ui, &mut v, 0..=100, "%") {
                g.set(&at, json!(volume(v)));
            }
        }
    });
}

/// How loud an input is, 0 to 1; not known of those that are not the
/// microphone nor outputs of Windows.
fn level(g: &Goxlr, input: &str) -> Option<f32> {
    use hub_goxlr::protocol::Channel as C;
    let channel = match input {
        "Microphone" => C::Mic,
        "Chat" => C::Chat,
        "Music" => C::Music,
        "Game" => C::Game,
        "System" => C::System,
        "Samples" => C::Sample,
        _ => return None,
    };
    // In decibels, as ears do: 60 of them from end to end.
    let peak = g.worker.levels.get(channel).max(1e-6);
    Some((1.0 + peak.log10() / 3.0).clamp(0.0, 1.0))
}

fn place(input: &str, output: &str) -> String {
    format!("/router/{input}/{output}")
}

/// The chat is never sent back to itself.
fn routable(input: &str, output: &str) -> bool {
    !(input == "Chat" && output == "ChatMic")
}

/// The place under the mouse, said in full.
fn in_words(g: &Goxlr, input: Name, output: Name) -> String {
    let (sound, listener) = (tr(input.1, input.2), tr(output.1, output.2));
    if !routable(input.0, output.0) {
        return tr(
            "La chat non può essere rimandata a sé stessa.",
            "The chat cannot be sent back to itself.",
        )
        .to_owned();
    }
    let state = if reaches(g, input.0, output.0) {
        tr("si sente", "heard")
    } else {
        tr("non si sente", "not heard")
    };
    let copied = follows(g, output.0).map_or(String::new(), |from| {
        let from = label(OUTPUTS, from);
        tr!(" (segue: {from})", " (follows: {from})")
    });
    format!("{sound} → {listener}: {state}{copied}")
}

/// The recording can follow the stream: the second mix or, where the
/// firmware has none, the sampler.
fn is_recording(g: &Goxlr, output: &str) -> bool {
    let recording = if g.has_stream2() {
        "StreamMix2"
    } else {
        "Sampler"
    };
    output == recording
}

fn follows_stream(g: &Goxlr, output: &str) -> bool {
    is_recording(g, output) && g.text(RECORDING) == "StreamNoMusic"
}

/// A recording that follows the stream goes on with the same ticks, but as
/// its own.
fn own_ticks(g: &mut Goxlr, output: &str) {
    if follows_stream(g, output) {
        for (input, _, _) in INPUTS {
            let on = reaches(g, input, output);
            g.set(&place(input, output), json!(on));
        }
        g.set(RECORDING, json!("Routable"));
    }
}

/// The listener that `output` copies, if it does not have its own ticks.
fn follows(g: &Goxlr, output: &str) -> Option<&'static str> {
    if follows_stream(g, output) {
        return Some("BroadcastMix");
    }
    let monitor = g.text(MONITOR);
    let other = OUTPUTS.iter().find(|(key, _, _)| *key == monitor)?.0;
    (output == "Headphones" && other != "Headphones").then_some(other)
}

/// Whether `output` gets `input`, mutes aside.
fn reaches(g: &Goxlr, input: &str, output: &str) -> bool {
    if !routable(input, output) {
        false
    } else if let ("Headphones", Some(other)) = (output, follows(g, output)) {
        // The other may copy too, but never the headphones.
        reaches(g, input, other)
    } else if follows_stream(g, output) {
        input != "Music" && g.on(&place(input, "BroadcastMix"))
    } else {
        g.on(&place(input, output))
    }
}

#[cfg(test)]
mod tests {
    use super::super::keeper::{Board, Worker};
    use super::super::settings;
    use super::*;

    fn ours(stream2: bool) -> Goxlr {
        let mut g = Goxlr::with(Worker::idle());
        g.adopt(0, Board::Ours { stream2 }, Some(settings::default()));
        g
    }

    #[test]
    fn the_chat_cannot_be_sent_to_itself() {
        assert!(!routable("Chat", "ChatMic"));
        assert!(routable("Microphone", "ChatMic"));
    }

    #[test]
    fn a_listener_that_copies_another_shows_the_same() {
        let mut g = ours(false);
        assert!(!reaches(&g, "Microphone", "Headphones"));
        g.set(MONITOR, json!("BroadcastMix"));
        assert_eq!(follows(&g, "Headphones"), Some("BroadcastMix"));
        assert!(reaches(&g, "Microphone", "Headphones"));
        // The recording that follows the stream.
        g.set(RECORDING, json!("StreamNoMusic"));
        assert!(reaches(&g, "Game", "Sampler") && !reaches(&g, "Music", "Sampler"));
        g.set(MONITOR, json!("Sampler"));
        assert!(reaches(&g, "Game", "Headphones") && !reaches(&g, "Music", "Headphones"));
        let g = ours(true);
        assert!(is_recording(&g, "StreamMix2") && !is_recording(&g, "Sampler"));
    }

    #[test]
    fn a_recording_that_follows_the_stream_keeps_what_it_had() {
        let mut g = ours(false);
        g.set(RECORDING, json!("StreamNoMusic"));
        let before: Vec<bool> = INPUTS
            .iter()
            .map(|(i, ..)| reaches(&g, i, "Sampler"))
            .collect();
        own_ticks(&mut g, "Sampler");
        assert_eq!(g.text(RECORDING), "Routable");
        let after: Vec<bool> = INPUTS
            .iter()
            .map(|(i, ..)| reaches(&g, i, "Sampler"))
            .collect();
        assert_eq!(before, after);
        assert!(before.contains(&true));
    }

    /// Every box changes its own route and nothing else; those that copy
    /// another change nothing.
    #[test]
    fn a_click_changes_one_route() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let size = vec2(900.0, 700.0);
        let grid = Grid::new(Rect::from_min_size(egui::Pos2::ZERO, size));
        let click = |g: &mut Goxlr, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for event in [egui::Event::PointerMoved(pos), button(true), button(false)] {
                let input = egui::RawInput {
                    screen_rect: Some(grid.whole),
                    events: vec![event],
                    ..Default::default()
                };
                let _ = ctx.run_ui(input, |ui| table(ui, g, OUTPUTS));
            }
        };
        for copied in [false, true] {
            for (row, (output, _, _)) in OUTPUTS.iter().enumerate() {
                for (column, (input, _, _)) in INPUTS.iter().enumerate() {
                    let mut g = ours(true);
                    if copied {
                        g.set(MONITOR, json!("BroadcastMix"));
                    }
                    let mut expected = g.settings.clone().unwrap();
                    let at = place(input, output);
                    if routable(input, output) && !(copied && *output == "Headphones") {
                        *expected.pointer_mut(&at).unwrap() = json!(!g.on(&at));
                    }
                    click(&mut g, grid.place(column, row).center());
                    assert!(g.settings.as_ref() == Some(&expected), "{at} {copied}");
                }
            }
        }
    }
}
