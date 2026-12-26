//! The lighting page, arranged as in GoXLR Utility: three groups (the whole
//! board, faders, cough and bleep), lists to pick from and colour wheels.
//! The board drawn above them shows what is being changed, and a click on
//! it picks it.

use super::pages::FADERS;
use super::picture::{self, Zone};
use super::utility_look::{BETWEEN, COLUMN, EDGE, GAP, PANEL_HEIGHT, SLIDERS, Sheet, WIDE};
use super::{Goxlr, settings};
use crate::theme::palette;
use eframe::egui::{self, Color32, CursorIcon, Rect, Stroke, Vec2, vec2};
use hub_i18n::tr;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Global,
    Mixer,
    Cough,
}

#[derive(Default)]
pub struct Lighting {
    tab: Tab,
    /// In the first group: the board's own light, not everything.
    accent: bool,
    fader: usize,
    /// In the last group: the microphone's button, not the bleep.
    cough: bool,
    /// The lights as they were before one colour was given to all.
    before: Vec<(String, Value)>,
}

impl Lighting {
    fn zone(&self) -> Option<Zone> {
        match self.tab {
            Tab::Global => self.accent.then_some(Zone::Logo),
            Tab::Mixer => Some(Zone::Fader(self.fader)),
            Tab::Cough if self.cough => Some(Zone::Mic),
            Tab::Cough => Some(Zone::Bleep),
        }
    }

    fn pick(&mut self, zone: Zone) {
        match zone {
            Zone::Logo => (self.tab, self.accent) = (Tab::Global, true),
            Zone::Fader(i) => (self.tab, self.fader) = (Tab::Mixer, i),
            Zone::Bleep => (self.tab, self.cough) = (Tab::Cough, false),
            Zone::Mic => (self.tab, self.cough) = (Tab::Cough, true),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        // The tabs, and the buttons under the panels.
        const MORE: f32 = 114.0;
        // As in GoXLR Utility: the board above, its lights below.
        let tab = self.tab;
        let sizes = Sizes::for_room(ui.available_width());
        let width = match tab {
            Tab::Global => GLOBAL,
            Tab::Mixer => sizes.mixer(),
            Tab::Cough => COUGH,
        };
        let space = ui.available_size();
        // The same for the three groups, so the board stays where it is.
        let height = (space.y - PANEL_HEIGHT - MORE).clamp(240.0, 620.0);
        let board = picture::fit(vec2(space.x, height));
        let zone = self.zone();
        let mut picked = None;
        ui.vertical_centered(|ui| picked = picture::choose(ui, g, board, zone));
        ui.add_space(8.0);
        // On their own: they stay where they are from one group to another.
        Sheet::new(ui, vec2(TABS, 27.0)).tabs(
            TABS / 2.0,
            &mut self.tab,
            &[
                (Tab::Global, tr("Globale", "Global")),
                (Tab::Mixer, "Mixer"),
                (Tab::Cough, tr("Tosse", "Cough")),
            ],
        );
        ui.add_space(7.0);
        if tab == Tab::Global && g.clocks.is_still() {
            ui.vertical_centered(|ui| alike(ui, g));
            return;
        }
        let mut sheet = Sheet::new(ui, vec2(width, PANEL_HEIGHT));
        match tab {
            Tab::Global => self.global(&mut sheet, g),
            Tab::Mixer => self.mixer(&mut sheet, g, &sizes),
            Tab::Cough => self.cough(&mut sheet, g),
        }
        ui.add_space(8.0);
        if tab == Tab::Global {
            self.more(ui, g);
        }
        if let Some(zone) = picked {
            self.pick(zone);
        }
    }

    fn global(&mut self, s: &mut Sheet, g: &mut Goxlr) {
        let width = panel_width(&[COLUMN, COLUMN]);
        s.panel(0.0, 0.0, width, tr("Aree", "Areas"));
        let options = [
            (false, tr("Globale", "Global")),
            (true, tr("Accenti", "Accent")),
        ];
        let area = tr("Area", "Area");
        s.list([EDGE, 0.0, COLUMN], area, &mut self.accent, &options);

        let name = if self.accent { "Accent" } else { "Global" };
        let at = format!("/lighting/simple/{name}/colour_one");
        let old = g.text(&at).to_owned();
        let place = [EDGE + COLUMN + GAP, 0.0, COLUMN];
        if let Some(new) = s.wheel(place, name, tr("Colore", "Colour"), &old) {
            if self.accent {
                g.set(&at, json!(new));
            } else {
                let changes = g
                    .settings
                    .as_ref()
                    .map(|all| settings::one_colour(all, &new))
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
        animations(s, g, width + BETWEEN);
    }

    fn mixer(&mut self, s: &mut Sheet, g: &mut Goxlr, z: &Sizes) {
        let first = z.panel(&[z.list]);
        s.panel(0.0, 0.0, first, "Fader");
        let names = [1, 2, 3, 4].map(|n| tr!("Canale {n}", "Channel {n}"));
        let options: Vec<_> = (0..).zip(names.iter().map(String::as_str)).collect();
        s.list([z.edge, 0.0, z.list], "", &mut self.fader, &options);

        let i = self.fader;
        let at = format!("/lighting/faders/{}", FADERS[i]);
        let left = first + BETWEEN;
        let width = z.panel(&[z.list, z.wheel, z.wheel]);
        s.panel(left, 0.0, width, "Fader");
        if s.apply_to_all(left + width - z.edge, 0.0, "fader") {
            copy_to_all(g, &at, &FADERS.map(|f| format!("/lighting/faders/{f}")));
        }
        let place = format!("{at}/style");
        let style = g.text(&place).to_owned();
        // Each on or off by itself.
        let mut on = [style.starts_with("Gradient"), style.ends_with("Meter")];
        let names = [(on[0], tr("Gradiente", "Gradient")), (on[1], "Meter")];
        let mut x = left + z.edge;
        if let Some(n) = s.switches([x, 0.0, z.list], tr("Stile", "Style"), &names) {
            on[n] = !on[n];
            g.set(&place, json!(style_of(on[0], on[1])));
        }
        x += z.list + GAP;
        for (key, name) in [
            ("colour_two", tr("Colore Inizio", "Bottom Colour")),
            ("colour_one", tr("Colore Fine", "Top Colour")),
        ] {
            wheel_at(
                s,
                g,
                [x, 0.0, z.wheel],
                name,
                &format!("{at}/colours/{key}"),
            );
            x += z.wheel + GAP;
        }

        let mute = |i: usize| format!("/lighting/buttons/Fader{}Mute", i + 1);
        let left = left + width + BETWEEN;
        let width = z.panel(&[z.wheel, WIDE, z.wheel]);
        s.panel(left, 0.0, width, tr("Muto", "Mute"));
        if s.apply_to_all(left + width - z.edge, 0.0, "mute") {
            copy_to_all(g, &mute(i), &[0, 1, 2, 3].map(mute));
        }
        button_lights(s, g, left + z.edge, z.wheel, &mute(i));
    }
    fn cough(&mut self, s: &mut Sheet, g: &mut Goxlr) {
        s.panel(
            0.0,
            0.0,
            COUGH,
            tr("Tasti Tosse/Bip", "Cough/Bleep Buttons"),
        );
        let options = [(false, tr("Bip", "Bleep")), (true, tr("Tosse", "Cough"))];
        let title = tr("Tasti", "Buttons");
        s.list([EDGE, 0.0, COLUMN], title, &mut self.cough, &options);
        let button = if self.cough { "Cough" } else { "Bleep" };
        let at = format!("/lighting/buttons/{button}");
        button_lights(s, g, EDGE + COLUMN + GAP, COLUMN, &at);
    }

    /// What GoXLR Utility does not have.
    fn more(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        ui.vertical_centered(|ui| {
            if g.clocks
                .now()
                .is_some_and(|a| a.turns() || a.drops().is_some())
                && ui
                    .button(tr("A tempo con il mixer", "In time with the mixer"))
                    .on_hover_text(tr(
                        "Ferma le luci del mixer: rendi uguale il disegno e ripartono insieme.",
                        "Stops the mixer's lights: make the drawing alike and they go on together.",
                    ))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
            {
                g.hold();
            }
            if !self.before.is_empty()
                && ui
                    .button(tr("Torna ai colori di prima", "Back to the colours before"))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
            {
                for (at, value) in self.before.drain(..) {
                    g.set(&at, value);
                }
            }
        });
    }
}

/// With the board stopped: the drawing is made alike, without haste.
fn alike(ui: &mut egui::Ui, g: &mut Goxlr) {
    g.held = std::time::Instant::now();
    let Some(now) = g.clocks.now() else {
        return;
    };
    ui.add_space(24.0);
    ui.label(tr(
        "Il mixer è fermo: sposta i cursori finché il disegno è uguale, poi premi Fatto.",
        "The mixer has stopped: move the sliders until the drawing is alike, then press Done.",
    ));
    ui.add_space(24.0);
    let strips = f32::from(u8::from(now.turns()) + u8::from(now.drops().is_some()));
    ui.horizontal(|ui| {
        let width = strips * (STRIP + 24.0) + 80.0;
        ui.spacing_mut().item_spacing.x = 24.0;
        ui.add_space(((ui.available_width() - width) / 2.0 - 24.0).max(0.0));
        if now.turns() {
            let name = tr("Colore della X", "Colour of the X");
            let hue = |x: f32| super::animation::wheel(x.into());
            if let Some(new) = strip(ui, name, now.logo_hue(), hue) {
                g.clocks.set_logo(new);
            }
        }
        if let Some(fallen) = now.drops() {
            let name = if now.rises() {
                tr("Luce che sale", "Rising light")
            } else {
                tr("Luce che scende", "Falling light")
            };
            let light = |x: f32| Color32::from_gray((30.0 + 190.0 * x) as u8);
            if let Some(new) = strip(ui, name, fallen, light) {
                g.clocks.set_fallen(new);
            }
        }
        if ui
            .button(tr("Fatto", "Done"))
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            g.let_go();
        }
    });
}

const STRIP: f32 = 320.0;

/// A slider from 0 to 1 that shows what it chooses from.
fn strip(
    ui: &mut egui::Ui,
    name: &str,
    value: f64,
    colour: impl Fn(f32) -> Color32,
) -> Option<f64> {
    const STEPS: usize = 80;
    ui.vertical(|ui| {
        ui.label(name);
        let (place, response) =
            ui.allocate_exact_size(vec2(STRIP, 22.0), egui::Sense::click_and_drag());
        let response = response.on_hover_cursor(CursorIcon::ResizeHorizontal);
        response.widget_info(|| egui::WidgetInfo::slider(true, value, name));
        let at = |x: f32| place.left() + x * STRIP;
        for step in 0..STEPS {
            let [from, to] = [step, step + 1].map(|n| n as f32 / STEPS as f32);
            let piece = Rect::from_x_y_ranges(at(from)..=at(to), place.y_range());
            ui.painter().rect_filled(piece, 0.0, colour(from));
        }
        let handle = Rect::from_center_size(
            egui::pos2(at(value as f32), place.center().y),
            vec2(8.0, 30.0),
        );
        let edge = Stroke::new(2.0, Color32::BLACK);
        let inside = egui::StrokeKind::Inside;
        ui.painter().rect(handle, 3.0, Color32::WHITE, edge, inside);
        let pointer = response.interact_pointer_pos()?;
        let new = (pointer.x - place.left()) / STRIP;
        Some(f64::from(new.clamp(0.0, 0.9999)))
    })
    .inner
}

/// How wide the tabs and the groups are.
const TABS: f32 = 306.0;
const GLOBAL: f32 = 3.0 * COLUMN + SLIDERS + GAP + 4.0 * EDGE + 2.0 * BETWEEN;
const COUGH: f32 = 3.0 * COLUMN + WIDE + 3.0 * GAP + 2.0 * EDGE;

/// The columns of the faders: as in GoXLR Utility where there is room, and
/// down to what their words need, so that the words stay as large.
struct Sizes {
    edge: f32,
    list: f32,
    wheel: f32,
}

impl Sizes {
    const FULL: Self = Self {
        edge: EDGE,
        list: COLUMN,
        wheel: COLUMN,
    };
    const LEAST: Self = Self {
        edge: 12.0,
        list: 110.0,
        wheel: 146.0,
    };

    fn for_room(room: f32) -> Self {
        let (least, full) = (Self::LEAST, Self::FULL);
        let wide = (room - least.mixer()) / (full.mixer() - least.mixer());
        let between = |a: f32, b: f32| a + (b - a) * wide.clamp(0.0, 1.0);
        Self {
            edge: between(least.edge, full.edge),
            list: between(least.list, full.list),
            wheel: between(least.wheel, full.wheel),
        }
    }

    fn panel(&self, columns: &[f32]) -> f32 {
        panel_width(columns) + 2.0 * (self.edge - EDGE)
    }

    fn mixer(&self) -> f32 {
        self.panel(&[self.list])
            + self.panel(&[self.list, self.wheel, self.wheel])
            + self.panel(&[self.wheel, WIDE, self.wheel])
            + 2.0 * BETWEEN
    }
}

fn panel_width(columns: &[f32]) -> f32 {
    columns.iter().sum::<f32>() + GAP * (columns.len() - 1) as f32 + 2.0 * EDGE
}
fn animations(s: &mut Sheet, g: &mut Goxlr, left: f32) {
    const AT: &str = "/lighting/animation";
    s.panel(left, 0.0, GLOBAL - left, tr("Animazioni", "Animations"));
    let old = g.text(&format!("{AT}/mode")).to_owned();
    let mut mode = old.as_str();
    // Ripple is only for the full-size GoXLR.
    let options = [
        ("None", tr("Nessuna", "None")),
        ("RetroRainbow", tr("Arcobaleno Retró", "Rainbow Retro")),
        ("RainbowBright", tr("Arcobaleno Chiaro", "Rainbow Bright")),
        ("RainbowDark", tr("Arcobaleno Scuro", "Rainbow Dark")),
        ("Simple", tr("Semplice", "Simple")),
    ];
    let title = tr("Modalità Animazione", "Animation Mode");
    if s.list([left + EDGE, 0.0, COLUMN], title, &mut mode, &options) {
        g.set(&format!("{AT}/mode"), json!(mode));
    }

    let x = left + EDGE + COLUMN + BETWEEN;
    let rainbow = matches!(mode, "RainbowBright" | "RainbowDark");
    for (n, used, down) in [(1, mode != "None", 55.0), (2, rainbow, 121.0)] {
        let at = format!("{AT}/mod{n}");
        let name = tr!("Gradiente Mod {n}", "Gradient Mod {n}");
        if let Some(new) = s.slider([x, down], &name, g.number(&at), used) {
            g.set(&at, json!(new));
        }
    }
    let at = format!("{AT}/waterfall_direction");
    let used = rainbow || mode == "Simple";
    let old = g.text(&at).to_owned();
    if let Some(new) = s.waterfall([x, 187.0], &old, used) {
        g.set(&at, json!(new));
    }
}

/// Active colour, what it does when inactive, inactive colour of the button
/// whose lights are `at`.
fn button_lights(s: &mut Sheet, g: &mut Goxlr, x: f32, wheel: f32, at: &str) {
    let colour = |n| format!("{at}/colours/colour_{n}");
    let place = [x, 0.0, wheel];
    wheel_at(s, g, place, tr("Attivo", "Active"), &colour("one"));

    let place = format!("{at}/off_style");
    let old = g.text(&place).to_owned();
    let mut style = old.as_str();
    let options = [
        (
            "Dimmed",
            tr("Riduci Luminosità Colore Attivo", "Dim Active Colour"),
        ),
        ("Colour2", tr("Colore Inattivo", "Inactive Colour")),
        (
            "DimmedColour2",
            tr("Riduci Luminosità Colore Inattivo", "Dim Inactive Colour"),
        ),
    ];
    let x = x + wheel + GAP;
    let title = tr("Opzione Inattiva", "Inactive Option");
    if s.list([x, 0.0, WIDE], title, &mut style, &options) {
        g.set(&place, json!(style));
    }
    let name = tr("Inattivo", "Inactive");
    let place = [x + WIDE + GAP, 0.0, wheel];
    wheel_at(s, g, place, name, &colour("two"));
}

fn wheel_at(s: &mut Sheet, g: &mut Goxlr, place: [f32; 3], name: &str, at: &str) {
    let old = g.text(at).to_owned();
    if let Some(new) = s.wheel(place, at, name, &old) {
        g.set(at, json!(new));
    }
}

fn style_of(gradient: bool, meter: bool) -> &'static str {
    match (gradient, meter) {
        (true, true) => "GradientMeter",
        (true, false) => "Gradient",
        (false, true) => "Meter",
        (false, false) => "TwoColour",
    }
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
        for to in all.iter().filter(|to| *to != from) {
            g.set(&format!("{to}/{key}"), value.clone());
        }
    }
}

/// Full brightness: `hue` once around from 0 to 1, `strength` from white to
/// the plain colour.
pub(super) fn on_wheel(hue: f32, strength: f32) -> [u8; 3] {
    [0.0, 4.0, 2.0].map(|shift| {
        let ramp = ((hue * 6.0 + shift).rem_euclid(6.0) - 3.0).abs() - 1.0;
        let full = ramp.clamp(0.0, 1.0);
        ((1.0 - strength + strength * full) * 255.0).round() as u8
    })
}

/// Where a colour is on the wheel, whatever its brightness.
pub(super) fn place_on_wheel(rgb: [u8; 3]) -> (f32, f32) {
    let [r, g, b] = rgb.map(f32::from);
    let most = r.max(g).max(b);
    let range = most - r.min(g).min(b);
    if range <= 0.0 {
        return (0.0, 0.0);
    }
    let sixth = if most == r {
        (g - b) / range
    } else if most == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    ((sixth / 6.0).rem_euclid(1.0), range / most)
}

/// Clockwise from the top.
pub(super) fn direction(hue: f32) -> Vec2 {
    let angle = hue * std::f32::consts::TAU;
    vec2(angle.sin(), -angle.cos())
}

/// A colour typed by the user, with or without `#`.
pub(super) fn typed(text: &str) -> Option<String> {
    let hex = text.trim().trim_start_matches('#');
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_uppercase())
}

/// A chosen part of the drawing.
pub(super) fn mark(ui: &egui::Ui, place: Rect, strength: f32) {
    let accent = palette(ui).accent;
    ui.painter().rect(
        place,
        6.0,
        Color32::WHITE.gamma_multiply(0.12 * strength),
        Stroke::new(1.5, accent.gamma_multiply(strength)),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_stays_where_it_was_taken() {
        for rgb in [
            [255, 0, 0],
            [255, 0, 246],
            [0, 255, 255],
            [255, 255, 255],
            [238, 224, 255],
            [111, 255, 20],
        ] {
            let (hue, strength) = place_on_wheel(rgb);
            let again = on_wheel(hue, strength);
            for (a, b) in rgb.into_iter().zip(again) {
                assert!(a.abs_diff(b) <= 1, "{rgb:?} {again:?}");
            }
        }
        assert_eq!(place_on_wheel([0, 0, 0]), (0.0, 0.0));
    }

    #[test]
    fn the_wheel_starts_red_and_goes_on_to_yellow() {
        assert_eq!(on_wheel(0.0, 1.0), [255, 0, 0]);
        assert_eq!(on_wheel(1.0 / 6.0, 1.0), [255, 255, 0]);
        assert_eq!(on_wheel(0.5, 1.0), [0, 255, 255]);
        assert_eq!(on_wheel(0.3, 0.0), [255; 3]);
        assert!(direction(0.0).y < 0.0 && direction(0.25).x > 0.0);
    }

    #[test]
    fn only_whole_codes_are_taken() {
        assert_eq!(typed("#ff00f6").as_deref(), Some("FF00F6"));
        assert_eq!(typed(" 6FFF14 ").as_deref(), Some("6FFF14"));
        assert_eq!((typed("#fff"), typed("#+12345")), (None, None));
    }

    #[test]
    fn every_style_has_its_two_switches() {
        for style in ["TwoColour", "Gradient", "Meter", "GradientMeter"] {
            let (gradient, meter) = (style.starts_with("Gradient"), style.ends_with("Meter"));
            assert_eq!(style_of(gradient, meter), style);
        }
    }

    #[test]
    fn the_faders_take_the_room_there_is() {
        for (room, wide) in [(1300.0, 1300.0), (1500.0, 1500.0), (2500.0, 1676.0)] {
            assert!((Sizes::for_room(room).mixer() - wide).abs() < 0.5, "{room}");
        }
        assert!(Sizes::for_room(700.0).mixer() < 1240.0);
    }

    /// The page in a window of 1360 × 900, clicked at `at`.
    fn click(ctx: &egui::Context, page: &mut Lighting, g: &mut Goxlr, at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let steps = [
            vec![egui::Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
            vec![egui::Event::PointerGone],
        ];
        for events in steps {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1360.0, 900.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| page.ui(ui, g));
        }
    }

    #[test]
    fn a_tab_opens_wherever_it_is_clicked() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut g = Goxlr::with(super::super::keeper::Worker::idle());
        let ours = super::super::keeper::Board::Ours { stream2: false };
        g.adopt(0, ours, Some(settings::default()));
        let mut page = Lighting::default();
        let across = |tab: usize| 680.0 - TABS / 2.0 + 50.0 + 102.0 * tab as f32;
        // From below: above them is the board, which opens them too.
        let to = (0..225)
            .rev()
            .map(|step| step as f32 * 4.0)
            .find(|y| {
                page.tab = Tab::Global;
                click(&ctx, &mut page, &mut g, egui::pos2(across(1), *y));
                page.tab == Tab::Mixer
            })
            .expect("the tabs are on the page");
        let all = [Tab::Global, Tab::Mixer, Tab::Cough];
        let mut lost = Vec::new();
        for (i, tab) in all.into_iter().enumerate() {
            for start in all.into_iter().filter(|start| *start != tab) {
                for x in (-45..=45).step_by(5) {
                    for y in (0..=20).step_by(5) {
                        page.tab = start;
                        let at = egui::pos2(across(i) + x as f32, to - y as f32);
                        click(&ctx, &mut page, &mut g, at);
                        if page.tab != tab {
                            lost.push((start, tab, x, y));
                        }
                    }
                }
            }
        }
        assert!(lost.is_empty(), "{} lost: {lost:?}", lost.len());
    }

    #[test]
    fn the_lights_are_made_alike_and_go_on() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut g = Goxlr::with(super::super::keeper::Worker::idle());
        let mut all = settings::default();
        all["lighting"]["animation"]["mode"] = json!("RainbowDark");
        g.adopt(
            0,
            super::super::keeper::Board::Ours { stream2: false },
            Some(all),
        );
        let mut page = Lighting::default();
        let bottom = (0..60).map(|n| 899.0 - 3.0 * n as f32).find(|y| {
            click(&ctx, &mut page, &mut g, egui::pos2(680.0, *y));
            g.clocks.is_still()
        });
        let bottom = bottom.expect("the button is on the page") as i32;
        let logo = |g: &Goxlr| g.clocks.now().unwrap().logo_hue();
        let drops = |g: &Goxlr| g.clocks.now().unwrap().drops().unwrap();
        let mut moved = [false; 2];
        for y in (bottom - 300..bottom).step_by(5) {
            let before = [logo(&g), drops(&g)];
            click(&ctx, &mut page, &mut g, egui::pos2(500.0, y as f32));
            moved[0] |= logo(&g) != before[0];
            click(&ctx, &mut page, &mut g, egui::pos2(800.0, y as f32));
            moved[1] |= drops(&g) != before[1];
        }
        assert_eq!(moved, [true; 2], "both sliders");
        assert!(g.clocks.is_still(), "until the board has gone on");
        g.clocks.go_on(1000.0);
        assert!(!g.clocks.is_still());
    }

    #[test]
    fn a_click_on_the_board_opens_its_lights() {
        let mut page = Lighting::default();
        assert_eq!(page.zone(), None);
        for zone in [Zone::Logo, Zone::Fader(2), Zone::Bleep, Zone::Mic] {
            page.pick(zone);
            assert_eq!(page.zone(), Some(zone));
        }
    }
}
