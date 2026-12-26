//! The Microphone page: the input with its level, the equaliser drawn as a
//! curve to pull, the gate and the compressor each with what they do to
//! the sound.

use super::pages::{beside, wide_slider};
use super::{Goxlr, icons};
use crate::theme::{self, palette};
use crate::ui_kit as kit;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, pos2,
    vec2,
};
use hub_goxlr::mic::{COMPRESSOR_RATIOS, GATE_TIMES, attenuation};
use hub_goxlr::protocol::Channel;
use hub_i18n::tr;
use serde_json::json;
use std::ops::RangeInclusive;
use std::time::Duration;

const GATE: &str = "/mic_status/noise_gate";
const COMPRESSOR: &str = "/mic_status/compressor";
const EQUALISER: &str = "/mic_status/equaliser_mini";
const BANDS: [&str; 6] = ["90Hz", "250Hz", "500Hz", "1KHz", "3KHz", "8KHz"];
/// Decibels a band can be raised or lowered.
const MOST: i64 = 9;

const RATIOS: [&str; 15] = [
    "1:1", "1.1:1", "1.2:1", "1.4:1", "1.6:1", "1.8:1", "2:1", "2.5:1", "3.2:1", "4:1", "5.6:1",
    "8:1", "16:1", "32:1", "64:1",
];
const COMP_ATTACK: [u16; 20] = [
    0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 16, 18, 20, 23, 26, 30, 35, 40,
];
const COMP_RELEASE: [u16; 20] = [
    0, 15, 25, 35, 45, 55, 65, 75, 85, 100, 115, 140, 170, 230, 340, 680, 1000, 1500, 2000, 3000,
];

/// The page; the kind of microphone chosen now, if any.
pub fn ui(ui: &mut egui::Ui, g: &mut Goxlr) -> Option<&'static str> {
    let mut chosen = None;
    kit::panel(ui, |ui| {
        beside(ui, |ui, first| {
            if first {
                kit::section_title(ui, tr("Microfono", "Microphone"));
                chosen = kinds(ui, g);
            } else {
                kit::section_title(ui, tr("Livello", "Level"));
                let kind = g.text("/mic_status/mic_type").to_owned();
                let at = format!("/mic_status/mic_gains/{kind}");
                number(ui, g, tr("Guadagno", "Gain"), &at, 0..=72, " dB");
                ui.add_space(6.0);
                level(ui, g);
            }
        });
    });
    kit::panel(ui, |ui| equaliser(ui, g));
    super::pages::halves(ui, g, |ui, g, left| {
        kit::panel(ui, |ui| if left { gate(ui, g) } else { compressor(ui, g) });
    });
    kit::panel(ui, |ui| {
        kit::section_title(ui, tr("Riduzione delle sibilanti", "De-esser"));
        let name = tr("Intensità", "Amount");
        number(ui, g, name, "/levels/deess", 0..=100, "%");
    });
    chosen
}

// ------------------------------------------------------------------- input

fn kinds(ui: &mut egui::Ui, g: &Goxlr) -> Option<&'static str> {
    const HEIGHT: f32 = 92.0;
    const GAP: f32 = 8.0;
    let p = palette(ui);
    let now = g.text("/mic_status/mic_type");
    let all = [
        ("Dynamic", tr("Dinamico", "Dynamic"), "XLR"),
        ("Condenser", tr("Condensatore", "Condenser"), "XLR, 48 V"),
        ("Jack", "Jack", tr("3,5 mm", "3.5 mm")),
    ];
    let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let width = (whole.width() - GAP * 2.0) / 3.0;
    let mut chosen = None;
    for (i, (kind, name, plug)) in all.into_iter().enumerate() {
        let min = whole.min + vec2((width + GAP) * i as f32, 0.0);
        let r = Rect::from_min_size(min, vec2(width, HEIGHT));
        let used = now == kind;
        let response = ui
            .interact(r, ui.scope_id().with(("mic-kind", kind)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, used, name));
        if response.clicked() && !used {
            chosen = Some(kind);
        }
        let lit = response.hovered() || response.has_focus();
        let (fill, edge) = match (used, lit) {
            (true, _) => (p.accent_soft, p.accent),
            (false, true) => (p.hover, p.border),
            (false, false) => (p.raised, p.raised),
        };
        let painter = ui.painter();
        painter.rect(r, 8.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
        let ink = if used { p.text } else { p.text_secondary };
        let icon = Rect::from_center_size(pos2(r.center().x, r.top() + 24.0), vec2(22.0, 22.0));
        icons::paint(painter, icon, kind, if used { p.accent } else { ink });
        let text = |y: f32, text: &str, font: FontId, ink: Color32| {
            let at = pos2(r.center().x, r.top() + y);
            painter.text(at, Align2::CENTER_CENTER, text, font, ink);
        };
        text(53.0, name, theme::semibold(13.5), p.text);
        text(72.0, plug, FontId::proportional(12.0), p.text_secondary);
    }
    chosen
}

/// Quietest sound shown, in decibels.
const FLOOR: f32 = -60.0;

/// How loud the microphone is right now.
fn level(ui: &mut egui::Ui, g: &Goxlr) {
    const HEIGHT: f32 = 12.0;
    /// Decibels per second.
    const FALL: f32 = 40.0;
    let p = palette(ui);
    let heard = g.worker.levels.get(Channel::Mic).max(1e-6).log10() * 20.0;
    let now = ui.input(|i| i.time);
    let id = ui.scope_id().with("mic-level");
    // Up at once and down slowly.
    let (last, then) = ui.data(|d| d.get_temp(id)).unwrap_or((FLOOR, now));
    let shown = heard
        .max(last - FALL * (now - then).clamp(0.0, 0.5) as f32)
        .clamp(FLOOR, 0.0);
    ui.data_mut(|d| d.insert_temp(id, (shown, now)));
    ui.ctx().request_repaint_after(Duration::from_millis(33));

    let size = vec2(ui.available_width(), HEIGHT + 18.0);
    let (whole, response) = ui.allocate_exact_size(size, Sense::hover());
    let name = tr("Livello del microfono", "Microphone level");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, name));
    let bar = Rect::from_min_size(whole.min, vec2(whole.width(), HEIGHT));
    let x = |db: f32| egui::remap(db, FLOOR..=0.0, bar.left()..=bar.right());
    let painter = ui.painter();
    painter.rect_filled(bar, 4.0, p.raised);
    for (from, to, colour) in [
        (FLOOR, -12.0, p.success),
        (-12.0, -3.0, p.warning),
        (-3.0, 0.0, p.error),
    ] {
        if shown > from {
            let lit = Rect::from_x_y_ranges(x(from)..=x(shown.min(to)), bar.y_range());
            painter.with_clip_rect(lit).rect_filled(bar, 4.0, colour);
        }
    }
    for db in [-60, -48, -36, -24, -12, 0] {
        let side = match db {
            -60 => Align2::LEFT_TOP,
            0 => Align2::RIGHT_TOP,
            _ => Align2::CENTER_TOP,
        };
        let at = pos2(x(db as f32), bar.bottom() + 3.0);
        let font = FontId::proportional(11.0);
        painter.text(at, side, db.to_string(), font, p.text_muted);
    }
}

// --------------------------------------------------------------- equaliser

fn hertz(f: f32) -> String {
    if f < 1000.0 {
        format!("{f:.0} Hz")
    } else {
        let k = format!("{:.1}", f / 1000.0);
        format!("{} kHz", k.trim_end_matches(".0"))
    }
}

/// Where the bands are in `plot`, from the frequency each one has.
fn band_places(g: &Goxlr, plot: Rect) -> [(f32, f32); 6] {
    BANDS.map(|band| {
        let at = format!("{EQUALISER}/frequency/Equalizer{band}");
        let f = g.value(&at).and_then(|v| v.as_f64()).unwrap_or(1000.0) as f32;
        let f = f.clamp(30.0, 18000.0);
        let part = (f / 30.0).ln() / (18000.0f32 / 30.0).ln();
        (f, plot.left() + part * plot.width())
    })
}

fn gain_y(plot: Rect, gain: f32) -> f32 {
    plot.center().y - gain / MOST as f32 * (plot.height() / 2.0 - 12.0)
}

/// A smooth line through `points`, which never goes past them.
fn smooth(points: &[Pos2]) -> Vec<Pos2> {
    let mut line = Vec::new();
    for pair in points.windows(2) {
        for i in 0..24 {
            let t = i as f32 / 24.0;
            let eased = t * t * (3.0 - 2.0 * t);
            line.push(pos2(
                egui::lerp(pair[0].x..=pair[1].x, t),
                egui::lerp(pair[0].y..=pair[1].y, eased),
            ));
        }
    }
    line.extend(points.last());
    line
}

fn equaliser(ui: &mut egui::Ui, g: &mut Goxlr) {
    let gain_at = |band: &str| format!("{EQUALISER}/gain/Equalizer{band}");
    let flat = BANDS.iter().all(|band| g.number(&gain_at(band)) == 0);
    ui.horizontal(|ui| {
        kit::section_title(ui, tr("Equalizzatore", "Equaliser"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let button = egui::Button::new(tr("Azzera", "Reset"));
            let reset = ui
                .add_enabled(!flat, button)
                .on_hover_cursor(CursorIcon::PointingHand);
            if reset.clicked() {
                for band in BANDS {
                    g.set(&gain_at(band), json!(0));
                }
            }
        });
    });
    let size = vec2(ui.available_width(), 216.0);
    let (whole, _) = ui.allocate_exact_size(size, Sense::hover());
    curve(ui, g, whole);
}

fn curve(ui: &mut egui::Ui, g: &mut Goxlr, whole: Rect) {
    const SCALE: f32 = 34.0;
    const NAMES: f32 = 22.0;
    let p = palette(ui);
    let plot = Rect::from_min_max(whole.min + vec2(SCALE, 0.0), whole.max - vec2(0.0, NAMES));
    let painter = ui.painter().clone();
    painter.rect_filled(plot, 8.0, p.raised.gamma_multiply(0.55));
    let small = FontId::proportional(11.0);
    for db in [9, 6, 3, 0, -3, -6, -9] {
        let y = gain_y(plot, db as f32);
        let ink = if db == 0 { p.text_muted } else { p.border };
        painter.hline(plot.x_range(), y, Stroke::new(1.0, ink.gamma_multiply(0.7)));
        let at = pos2(plot.left() - 8.0, y);
        let text = format!("{db:+}").replace("+0", "0");
        painter.text(at, Align2::RIGHT_CENTER, text, small.clone(), p.text_muted);
    }

    let places = band_places(g, plot);
    let mut handles = Vec::new();
    for (i, band) in BANDS.iter().enumerate() {
        let (f, x) = places[i];
        // Everything nearer to this band than to the others.
        let left = i
            .checked_sub(1)
            .map_or(plot.left(), |l| (places[l].1 + x) / 2.0);
        let right = places.get(i + 1).map_or(plot.right(), |r| (r.1 + x) / 2.0);
        let zone = Rect::from_x_y_ranges(left..=right, plot.y_range());
        let id = ui.scope_id().with(("equaliser", *band));
        let response = ui
            .interact(zone, id, Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeVertical);
        let at = format!("{EQUALISER}/gain/Equalizer{band}");
        let old = g.number(&at);
        let mut gain = old;
        if response.double_clicked() {
            gain = 0;
        } else if response.dragged() || response.clicked() {
            response.request_focus();
            if let Some(pos) = response.interact_pointer_pos() {
                let half = plot.height() / 2.0 - 12.0;
                let part = (plot.center().y - pos.y) / half;
                gain = (part * MOST as f32).round() as i64;
            }
        }
        if response.has_focus() {
            let filter = egui::EventFilter {
                vertical_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
            let pressed = |key| ui.input(|i| i.key_pressed(key)) as i64;
            gain += pressed(Key::ArrowUp) - pressed(Key::ArrowDown);
        }
        let gain = gain.clamp(-MOST, MOST);
        // Out of range on the device: left as it is until touched.
        if gain != old.clamp(-MOST, MOST) {
            g.set(&at, json!(gain));
        }
        let name = hertz(f);
        response.widget_info(|| egui::WidgetInfo::slider(true, gain as f64, &name));
        let lit = response.hovered() || response.dragged() || response.has_focus();
        let y = gain_y(plot, gain as f32);
        handles.push((pos2(x, y), gain, lit));
        let below = pos2(x, whole.bottom());
        let ink = if lit { p.text } else { p.text_secondary };
        let font = FontId::proportional(12.0);
        painter.text(below, Align2::CENTER_BOTTOM, name, font, ink);
    }

    let mut points = vec![pos2(plot.left(), handles[0].0.y)];
    points.extend(handles.iter().map(|(at, ..)| *at));
    points.push(pos2(plot.right(), handles[5].0.y));
    let line = smooth(&points);
    fill(
        &painter,
        &line,
        gain_y(plot, 0.0),
        p.accent.gamma_multiply(0.16),
    );
    painter.line(line, Stroke::new(2.0, p.accent));
    for (at, gain, lit) in handles {
        painter.circle(
            at,
            if lit { 7.5 } else { 6.0 },
            p.accent,
            Stroke::new(2.0, p.on_accent),
        );
        if gain != 0 || lit {
            let up = (0..MOST - 1).contains(&gain) || gain < 2 - MOST;
            let (away, side) = if up {
                (-11.0, Align2::CENTER_BOTTOM)
            } else {
                (11.0, Align2::CENTER_TOP)
            };
            let text = format!("{gain:+} dB").replace("+0", "0");
            painter.text(
                at + vec2(0.0, away),
                side,
                text,
                theme::semibold(12.0),
                p.text,
            );
        }
    }
}

/// The space between `line`, which goes from left to right, and `base`.
fn fill(painter: &egui::Painter, line: &[Pos2], base: f32, colour: Color32) {
    let mut mesh = egui::Mesh::default();
    for (i, at) in line.iter().enumerate() {
        mesh.colored_vertex(*at, colour);
        mesh.colored_vertex(pos2(at.x, base), colour);
        if i > 0 {
            let n = 2 * i as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    painter.add(mesh);
}

// ------------------------------------------------------ gate and compressor

/// What comes out for each sound that comes in, both in decibels.
fn response(ui: &mut egui::Ui, threshold: i64, on: bool, out: impl Fn(f32) -> f32) {
    let p = palette(ui);
    let size = vec2(ui.available_width(), 132.0);
    let (plot, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().with_clip_rect(plot);
    painter.rect_filled(plot, 8.0, p.raised.gamma_multiply(0.55));
    let inside = plot.shrink(8.0);
    let at = |x: f32, y: f32| {
        pos2(
            egui::remap(x, FLOOR..=0.0, inside.left()..=inside.right()),
            egui::remap_clamp(y, FLOOR..=0.0, inside.bottom()..=inside.top()),
        )
    };
    // As it would be with nothing done to it.
    let same = [at(FLOOR, FLOOR), at(0.0, 0.0)];
    painter.extend(egui::Shape::dashed_line(
        &same,
        Stroke::new(1.0, p.text_muted),
        4.0,
        4.0,
    ));
    let x = at(threshold as f32, 0.0).x;
    painter.vline(x, plot.y_range(), Stroke::new(1.0, p.text_muted));
    let accent = if on { p.accent } else { p.text_muted };
    let points: Vec<Pos2> = (0..=120)
        .map(|i| FLOOR + i as f32 * 0.5)
        .map(|db| at(db, out(db)))
        .collect();
    fill(
        &painter,
        &points,
        inside.bottom(),
        accent.gamma_multiply(0.14),
    );
    painter.line(points, Stroke::new(2.0, accent));
    ui.add_space(8.0);
}

/// Below the threshold the sound is turned down.
fn gated(db: f32, threshold: f32, down: f32) -> f32 {
    if db < threshold { db + down } else { db }
}

/// Above the threshold it grows less, then everything is raised.
fn compressed(db: f32, threshold: f32, ratio: f32, raise: f32) -> f32 {
    db.min(threshold) + (db - threshold).max(0.0) / ratio + raise
}

fn gate(ui: &mut egui::Ui, g: &mut Goxlr) {
    let of = |key: &str| format!("{GATE}/{key}");
    let mut on = g.on(&of("enabled"));
    ui.horizontal(|ui| {
        kit::section_title(ui, tr("Riduzione del rumore", "Noise gate"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if kit::toggle(ui, &mut on).changed() {
                g.set(&of("enabled"), json!(on));
            }
        });
    });
    let threshold = g.number(&of("threshold"));
    let percent = g.number(&of("attenuation")).clamp(0, 100) as u8;
    let down = f32::from(attenuation(percent));
    response(ui, threshold, on, |db| {
        if on {
            gated(db, threshold as f32, down)
        } else {
            db
        }
    });
    number(
        ui,
        g,
        tr("Soglia", "Threshold"),
        &of("threshold"),
        -59..=0,
        " dB",
    );
    let name = tr("Attenuazione", "Attenuation");
    number(ui, g, name, &of("attenuation"), 0..=100, "%");
    let times = milliseconds(&GATE_TIMES);
    listed(ui, g, tr("Attacco", "Attack"), &of("attack"), &times);
    listed(ui, g, tr("Rilascio", "Release"), &of("release"), &times);
}

fn compressor(ui: &mut egui::Ui, g: &mut Goxlr) {
    let of = |key: &str| format!("{COMPRESSOR}/{key}");
    ui.horizontal(|ui| {
        // As tall as the title of the gate beside it, which has a switch.
        ui.set_min_height(30.0);
        kit::section_title(ui, tr("Compressore", "Compressor"));
    });
    let threshold = g.number(&of("threshold"));
    let place = g.number(&of("ratio")).clamp(0, 14) as usize;
    let raise = g.number(&of("makeup_gain")) as f32;
    response(ui, threshold, true, |db| {
        compressed(db, threshold as f32, COMPRESSOR_RATIOS[place], raise)
    });
    number(
        ui,
        g,
        tr("Soglia", "Threshold"),
        &of("threshold"),
        -40..=0,
        " dB",
    );
    let ratios = RATIOS.map(str::to_owned);
    listed(ui, g, tr("Rapporto", "Ratio"), &of("ratio"), &ratios);
    let times = milliseconds(&COMP_ATTACK);
    listed(ui, g, tr("Attacco", "Attack"), &of("attack"), &times);
    let times = milliseconds(&COMP_RELEASE);
    listed(ui, g, tr("Rilascio", "Release"), &of("release"), &times);
    let name = tr("Guadagno in uscita", "Make-up gain");
    number(ui, g, name, &of("makeup_gain"), -6..=24, " dB");
}

// ------------------------------------------------------------------- rows

fn milliseconds(times: &[u16]) -> Vec<String> {
    times.iter().map(|t| format!("{t} ms")).collect()
}

/// A name and, beside it, its slider.
fn row(ui: &mut egui::Ui, name: &str, slider: impl FnOnce(&mut egui::Ui) -> bool) -> bool {
    const NAME: f32 = 122.0;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(NAME, 26.0), Sense::hover());
        let ink = palette(ui).text_secondary;
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter()
            .text(r.left_center(), Align2::LEFT_CENTER, name, font, ink);
        slider(ui)
    })
    .inner
}

fn number(
    ui: &mut egui::Ui,
    g: &mut Goxlr,
    name: &str,
    at: &str,
    limits: RangeInclusive<i64>,
    unit: &str,
) {
    let mut v = g.number(at);
    if row(ui, name, |ui| wide_slider(ui, &mut v, limits, unit)) {
        g.set(at, json!(v));
    }
}

/// A value kept as its place in `labels`.
fn listed(ui: &mut egui::Ui, g: &mut Goxlr, name: &str, at: &str, labels: &[String]) {
    let mut v = g.number(at);
    let changed = row(ui, name, |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 76.0).max(60.0);
        let slider = egui::Slider::new(&mut v, 0..=labels.len() as i64 - 1)
            .clamping(egui::SliderClamping::Edits)
            .custom_formatter(|n, _| labels.get(n as usize).cloned().unwrap_or_default())
            .custom_parser(|text| place_of(labels, text));
        kit::slider(ui, slider)
            .on_hover_cursor(CursorIcon::PointingHand)
            .changed()
    });
    if changed {
        g.set(at, json!(v));
    }
}

/// The label nearest to the number typed.
fn place_of(labels: &[String], typed: &str) -> Option<f64> {
    let number = |text: &str| {
        let text = text.trim().replace(',', ".");
        let end = text.find(|c: char| !c.is_ascii_digit() && c != '.');
        text[..end.unwrap_or(text.len())].parse::<f64>().ok()
    };
    let wanted = number(typed)?;
    let far = |label: &String| number(label).map_or(f64::MAX, |n| (n - wanted).abs());
    let nearest = labels.iter().enumerate();
    let (place, _) = nearest.min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
    Some(place as f64)
}

#[cfg(test)]
mod tests {
    use super::super::keeper::{Board, Worker};
    use super::super::settings;
    use super::*;

    #[test]
    fn a_typed_time_finds_its_place() {
        let times = milliseconds(&COMP_RELEASE);
        assert_eq!(place_of(&times, "0"), Some(0.0));
        assert_eq!(place_of(&times, "1000 ms"), Some(16.0));
        assert_eq!(place_of(&times, "990"), Some(16.0));
        assert_eq!(place_of(&RATIOS.map(str::to_owned), "3,2"), Some(8.0));
        assert_eq!(place_of(&times, "x"), None);
        for (label, ratio) in RATIOS.iter().zip(COMPRESSOR_RATIOS) {
            assert_eq!(*label, format!("{ratio}:1"));
        }
    }

    #[test]
    fn the_curves_do_what_the_controls_say() {
        assert_eq!(gated(-20.0, -30.0, -61.0), -20.0);
        assert_eq!(gated(-40.0, -30.0, -10.0), -50.0);
        assert_eq!(compressed(-30.0, -20.0, 4.0, 0.0), -30.0);
        assert_eq!(compressed(-12.0, -20.0, 4.0, 3.0), -15.0);
        assert_eq!(compressed(-12.0, 0.0, 4.0, 0.0), -12.0);
    }

    #[test]
    fn a_press_on_the_curve_moves_only_that_band() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let whole = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 216.0));
        let plot = Rect::from_min_max(pos2(34.0, 0.0), pos2(900.0, 194.0));
        for (i, band) in BANDS.iter().enumerate() {
            let mut g = Goxlr::with(Worker::idle());
            g.adopt(0, Board::Ours { stream2: false }, Some(settings::default()));
            let mut expected = g.settings.clone().unwrap();
            let pos = pos2(band_places(&g, plot)[i].1, gain_y(plot, 5.0));
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for event in [egui::Event::PointerMoved(pos), button(true), button(false)] {
                let input = egui::RawInput {
                    screen_rect: Some(whole),
                    events: vec![event],
                    // Far enough not to be a double click.
                    time: Some(i as f64 * 5.0),
                    ..Default::default()
                };
                let _ = ctx.run_ui(input, |ui| curve(ui, &mut g, whole));
            }
            expected["mic_status"]["equaliser_mini"]["gain"][format!("Equalizer{band}")] = json!(5);
            assert!(g.settings == Some(expected), "{band}");
        }
    }
}
