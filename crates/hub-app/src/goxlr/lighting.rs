//! The lighting page: the drawn board on the left, with its effect moving;
//! on the right the effect of the whole board, then the lights of the part
//! chosen with a click on it.

use super::mixer_page::{beside, colour, fader_light, lights, split, title};
use super::pages::{CHANNELS, FADERS, Names, label, parse_colour, range};
use super::picture::{self, Zone};
use super::{Goxlr, settings};
use crate::theme::palette;
use crate::ui_kit as kit;
use eframe::egui::{self, Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use hub_goxlr::lights::Colour;
use hub_goxlr::show::{DARKER, Eye};
use hub_i18n::tr;
use serde_json::{Value, json};

// Ripple is only for the full-size GoXLR.
const EFFECTS: Names = &[
    ("None", "Colori fissi", "Still colours"),
    ("Simple", "Colori animati", "Moving colours"),
    ("RainbowBright", "Arcobaleno chiaro", "Bright rainbow"),
    ("RainbowDark", "Arcobaleno scuro", "Dark rainbow"),
    ("RetroRainbow", "Arcobaleno retrò", "Retro rainbow"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Still,
    Retro,
    Bright,
    Dark,
    Simple,
}

impl Mode {
    fn of(key: &str) -> Self {
        match key {
            "RetroRainbow" => Mode::Retro,
            "RainbowBright" => Mode::Bright,
            "RainbowDark" => Mode::Dark,
            "Simple" => Mode::Simple,
            _ => Mode::Still,
        }
    }

    /// With a hue for every place.
    fn rainbow(self) -> bool {
        matches!(self, Mode::Bright | Mode::Dark)
    }

    /// It shows the colours chosen for each part.
    fn uses_colours(self) -> bool {
        matches!(self, Mode::Still | Mode::Simple)
    }
}

pub struct Lighting {
    /// The part of the board being changed.
    zone: Zone,
    /// What is chosen for one fader, or one mute button, is for all four.
    faders_alike: bool,
    mutes_alike: bool,
    /// The lights as they were before one colour was given to all.
    before: Vec<(String, Value)>,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            zone: Zone::Fader(0),
            faders_alike: false,
            mutes_alike: false,
            before: Vec::new(),
        }
    }
}

impl Lighting {
    pub fn ui(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        split(ui, |ui, board| match board {
            Some(size) => {
                if let Some(zone) = picture::choose(ui, g, size, Some(self.zone)) {
                    self.zone = zone;
                }
            }
            None => {
                kit::panel(ui, |ui| self.global(ui, g));
                let mode = Mode::of(g.text("/lighting/animation/mode"));
                let covered = (!mode.uses_colours()).then_some(tr(
                    "L'arcobaleno copre questi colori. Per usarli scegli «Colori fissi» o «Colori animati».",
                    "The rainbow covers these colours. To use them choose “Still colours” or “Moving colours”.",
                ));
                kit::panel(ui, |ui| {
                    kit::unavailable(ui, covered, |ui| self.part(ui, g));
                });
            }
        });
    }

    /// The part chosen on the board.
    fn part(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        match self.zone {
            Zone::Fader(i) => {
                let channel = g.text(&format!("/fader_status/{}/channel", FADERS[i]));
                let tag = tr!("Cursore {}", "Fader {}", i + 1);
                title(ui, label(CHANNELS, channel), Some(&tag));
                beside(ui, |ui, first| {
                    if first {
                        kit::section_title(ui, tr("Cursore", "Fader"));
                        let all = FADERS.map(|f| format!("/lighting/faders/{f}"));
                        alike(ui, g, &mut self.faders_alike, i, &all, |ui, g| {
                            fader_light(ui, g, i);
                        });
                    } else {
                        kit::section_title(ui, tr("Tasto muto", "Mute button"));
                        let all = [1, 2, 3, 4].map(|n| format!("/lighting/buttons/Fader{n}Mute"));
                        alike(ui, g, &mut self.mutes_alike, i, &all, |ui, g| {
                            lights(ui, g, &all[i]);
                        });
                    }
                });
            }
            Zone::Logo => {
                title(ui, "Logo", None);
                let at = "/lighting/simple/Accent/colour_one";
                colour(ui, g, tr("Colore", "Colour"), at);
            }
            Zone::Bleep => {
                title(ui, tr("Tasto censura", "Bleep button"), None);
                lights(ui, g, "/lighting/buttons/Bleep");
            }
            Zone::Mic => {
                title(ui, tr("Tasto tosse", "Cough button"), None);
                lights(ui, g, "/lighting/buttons/Cough");
            }
        }
    }

    /// The effect of the whole board, with only the settings it uses.
    fn global(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        const AT: &str = "/lighting/animation";
        let tag = tr("Tutto il mixer", "Whole mixer");
        title(ui, tr("Globale", "Global"), Some(tag));
        effects(ui, g);
        ui.add_space(10.0);
        let mode = Mode::of(g.text(&format!("{AT}/mode")));
        if mode == Mode::Still {
            self.one_colour(ui, g);
            return;
        }
        beside(ui, |ui, first| {
            if first {
                let name = match mode {
                    Mode::Simple => tr("Pausa tra i lampeggi dei tasti", "Pause between flashes"),
                    _ => tr("Velocità", "Speed"),
                };
                range(ui, g, name, &format!("{AT}/mod1"), 0..=100, "%");
                if mode == Mode::Simple {
                    self.one_colour(ui, g);
                }
            } else {
                if mode.rainbow() {
                    let name = tr("Differenza di colore", "Colour difference");
                    range(ui, g, name, &format!("{AT}/mod2"), 0..=100, "%");
                }
                if mode != Mode::Retro {
                    waterfall(ui, g, &format!("{AT}/waterfall_direction"));
                }
            }
        });
    }

    fn one_colour(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        let mut rgb = parse_colour(g.text("/lighting/simple/Global/colour_one"));
        let name = tr("Un solo colore per tutto", "One colour for everything");
        let changed = kit::with_label(ui, name, |ui| {
            egui::color_picker::color_edit_button_srgb(ui, &mut rgb)
                .on_hover_cursor(CursorIcon::PointingHand)
                .changed()
        });
        if changed {
            let [red, green, blue] = rgb;
            self.give_to_all(g, &format!("{red:02X}{green:02X}{blue:02X}"));
        }
        if !self.before.is_empty()
            && small_button(
                ui,
                tr("Torna ai colori di prima", "Back to the old colours"),
            )
        {
            for (at, value) in self.before.drain(..) {
                g.set(&at, value);
            }
        }
    }

    fn give_to_all(&mut self, g: &mut Goxlr, hex: &str) {
        let changes = g
            .settings
            .as_ref()
            .map(|all| settings::one_colour(all, hex))
            .unwrap_or_default();
        if self.before.is_empty() {
            self.before = changes
                .iter()
                .filter_map(|(at, _)| Some((at.clone(), g.value(at)?.clone())))
                .collect();
        }
        for (at, value) in changes {
            g.set(&at, value);
        }
    }
}

/// The effects side by side, each with its colours.
fn effects(ui: &mut egui::Ui, g: &mut Goxlr) {
    const HEIGHT: f32 = 62.0;
    const GAP: f32 = 8.0;
    const AT: &str = "/lighting/animation/mode";
    let p = palette(ui);
    let now = Mode::of(g.text(AT));
    let phase = g.lights_now().map(|(_, phase)| phase).unwrap_or_default();
    let hue = phase.hue;
    let screen = |Colour([r, g, b]): Colour| Color32::from_rgb(r, g, b);
    let wheel = |hue: f64| screen(Eye::Screen.wheel(hue));
    let dim = |colour: Color32, light: f64| {
        let [r, g, b, _] = colour.to_array();
        screen(Eye::Screen.dim(Colour([r, g, b]), light))
    };
    // Of the two of each fader, the one that shows more.
    let own = FADERS.map(|f| {
        let [one, two] = ["one", "two"].map(|n| {
            let [r, g, b] =
                parse_colour(g.text(&format!("/lighting/faders/{f}/colours/colour_{n}")));
            Color32::from_rgb(r, g, b)
        });
        if one.intensity() >= two.intensity() {
            one
        } else {
            two
        }
    });
    let width = ui.available_width();
    let (whole, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
    let each = (width - GAP * (EFFECTS.len() - 1) as f32) / EFFECTS.len() as f32;
    for (i, (key, it, en)) in EFFECTS.iter().enumerate() {
        let left = whole.left() + (each + GAP) * i as f32;
        let place = Rect::from_min_size(pos2(left, whole.top()), vec2(each, HEIGHT));
        let mode = Mode::of(key);
        let (on, name) = (mode == now, tr(it, en));
        let response = ui
            .interact(place, ui.scope_id().with(("effect", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
        let fill = if on {
            p.accent_soft
        } else if response.hovered() {
            p.hover
        } else {
            p.raised
        };
        let edge = if on || response.has_focus() {
            p.accent
        } else {
            p.border
        };
        let painter = ui.painter();
        painter.rect(place, 8.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
        let strip = Rect::from_min_size(place.min + vec2(10.0, 10.0), vec2(each - 20.0, 12.0));
        const PIECES: usize = 24;
        for n in 0..PIECES {
            let along = n as f64 / PIECES as f64;
            let mine = own[n * own.len() / PIECES];
            let colour = match mode {
                Mode::Still => mine,
                Mode::Simple => dim(mine, phase.wave(along)),
                Mode::Bright => wheel(hue + along),
                Mode::Dark => dim(wheel(hue + along), DARKER),
                Mode::Retro => wheel(hue + if along < 0.5 { 0.0 } else { 0.5 }),
            };
            let step = strip.width() / PIECES as f32;
            let piece = Rect::from_min_size(
                strip.min + vec2(step * n as f32, 0.0),
                vec2(step + 0.5, strip.height()),
            );
            painter.rect_filled(piece, 0.0, colour);
        }
        let ink = if on { p.text } else { p.text_secondary };
        let mut words = egui::text::LayoutJob::simple(
            name.to_owned(),
            egui::FontId::proportional(12.0),
            ink,
            each - 8.0,
        );
        words.halign = egui::Align::Center;
        let words = painter.layout_job(words);
        let middle = pos2(place.center().x, (strip.bottom() + place.bottom()) / 2.0);
        painter.galley(middle - vec2(0.0, words.size().y / 2.0), words, ink);
        if response.clicked() && !on {
            g.set(AT, json!(key));
        }
    }
}

/// The light that runs along the faders.
fn waterfall(ui: &mut egui::Ui, g: &mut Goxlr, at: &str) {
    let old = g.text(at).to_owned();
    let mut now = old.as_str();
    let options = [
        ("Off", "No"),
        ("Up", tr("Su", "Up")),
        ("Down", tr("Giù", "Down")),
    ];
    let name = tr("Cascata sui cursori", "Waterfall on the faders");
    kit::with_label(ui, name, |ui| kit::segmented(ui, &mut now, &options));
    if now != old {
        g.set(at, json!(now));
    }
}

/// The lights of the `i`th of `all`, drawn by `edit`, and the switch that
/// gives them to the others too, at once and at every change.
fn alike(
    ui: &mut egui::Ui,
    g: &mut Goxlr,
    linked: &mut bool,
    i: usize,
    all: &[String],
    edit: impl FnOnce(&mut egui::Ui, &mut Goxlr),
) {
    // Changed one by one elsewhere (Mixer page, a profile): no more alike.
    // Nothing is copied until the user asks again.
    *linked &= all.iter().all(|at| g.value(at) == g.value(&all[i]));
    edit(ui, g);
    kit::with_label(ui, tr("Uguale per tutti", "Same for all"), |ui| {
        kit::toggle(ui, linked);
    });
    if *linked {
        copy_to_all(g, &all[i], all);
    }
}

/// A secondary action, on the right.
fn small_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add_space(4.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        ui.button(text)
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
    })
    .inner
}

/// Gives the lights at `from` to every place of `all`.
fn copy_to_all(g: &mut Goxlr, from: &str, all: &[String]) {
    for key in [
        "style",
        "off_style",
        "colours/colour_one",
        "colours/colour_two",
    ] {
        let Some(value) = g.value(&format!("{from}/{key}")).cloned() else {
            continue;
        };
        for to in all {
            let to = format!("{to}/{key}");
            if g.value(&to) != Some(&value) {
                g.set(&to, value.clone());
            }
        }
    }
}

/// A chosen part of the drawing.
pub(super) fn mark(ui: &egui::Ui, place: Rect, strength: f32) {
    let accent = palette(ui).accent;
    ui.painter().rect(
        place,
        6.0,
        Color32::WHITE.gamma_multiply(0.12 * strength),
        Stroke::new(1.5, accent.gamma_multiply(strength)),
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::super::keeper::{Board, Worker};
    use super::*;

    fn ours() -> Goxlr {
        let mut g = Goxlr::with(Worker::idle());
        g.adopt(0, Board::Ours { stream2: false }, Some(settings::default()));
        g
    }

    /// Every part of the board is chosen by a click, which changes nothing.
    #[test]
    fn a_click_on_the_board_opens_its_lights() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let (mut g, mut page) = (ours(), Lighting::default());
        let start = g.settings.clone();
        let mut seen = Vec::new();
        for y in (10..470).step_by(23) {
            for x in (4..344).step_by(17) {
                let pos = pos2(x as f32, y as f32);
                let button = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                for event in [
                    egui::Event::PointerMoved(pos),
                    button(true),
                    button(false),
                    egui::Event::PointerGone,
                ] {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(1010.0, 720.0),
                        )),
                        events: vec![event],
                        ..Default::default()
                    };
                    let _ = ctx.run_ui(input, |ui| page.ui(ui, &mut g));
                }
                if !seen.contains(&page.zone) {
                    seen.push(page.zone);
                }
            }
        }
        assert_eq!(seen.len(), 7, "{seen:?}");
        assert_eq!(g.settings, start);
    }

    #[test]
    fn the_colours_before_come_back() {
        let (mut g, mut page) = (ours(), Lighting::default());
        g.set("/lighting/faders/B/colours/colour_one", json!("123456"));
        let start = g.settings.clone();
        page.give_to_all(&mut g, "FF0000");
        page.give_to_all(&mut g, "00FF00");
        assert_ne!(g.settings, start);
        for (at, value) in page.before.drain(..) {
            g.set(&at, value);
        }
        assert_eq!(g.settings, start);
    }

    #[test]
    fn one_fader_gives_its_lights_to_all() {
        let mut g = ours();
        let all = FADERS.map(|f| format!("/lighting/faders/{f}"));
        g.set(&format!("{}/style", all[2]), json!("Gradient"));
        g.set(&format!("{}/colours/colour_two", all[2]), json!("00C8FF"));
        copy_to_all(&mut g, &all[2], &all);
        for at in &all {
            assert_eq!(g.value(at), g.value(&all[2]));
        }
    }

    /// Each effect is chosen by a click on it, and applied at once.
    #[test]
    fn a_click_chooses_the_effect() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut g = ours();
        let mut seen = Vec::new();
        for i in [1, 2, 3, 4, 0] {
            let pos = pos2(100.0 * i as f32 + 60.0, 30.0);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for event in [egui::Event::PointerMoved(pos), button(true), button(false)] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(510.0, 300.0))),
                    events: vec![event],
                    ..Default::default()
                };
                let _ = ctx.run_ui(input, |ui| effects(ui, &mut g));
            }
            seen.push(g.text("/lighting/animation/mode").to_owned());
        }
        let all = [1, 2, 3, 4, 0].map(|i| EFFECTS[i].0);
        assert_eq!(seen, all);
    }

    /// While they are alike every change is for all; a fader changed
    /// elsewhere ends it and keeps its own lights.
    #[test]
    fn alike_faders_follow_each_change() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut g = ours();
        let all = FADERS.map(|f| format!("/lighting/faders/{f}"));
        let place = |i: usize| format!("/lighting/faders/{}/style", FADERS[i]);
        let mut linked = true;
        let frame = |g: &mut Goxlr, linked: &mut bool, new: Option<&str>| {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                alike(ui, g, linked, 1, &all, |_, g| {
                    if let Some(new) = new {
                        g.set(&place(1), json!(new));
                    }
                });
            });
        };
        frame(&mut g, &mut linked, Some("Gradient"));
        assert!(linked && (0..4).all(|i| g.text(&place(i)) == "Gradient"));
        let sent = g.seq;
        frame(&mut g, &mut linked, None);
        assert_eq!(g.seq, sent, "nothing is sent again");
        g.set(&place(3), json!("Meter"));
        frame(&mut g, &mut linked, None);
        assert!(!linked);
        assert_eq!(
            (g.text(&place(0)), g.text(&place(3))),
            ("Gradient", "Meter")
        );
    }
}
