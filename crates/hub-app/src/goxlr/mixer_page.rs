//! The Mixer page: the drawn board on the left, every volume on the right,
//! and under them what the chosen track does: its fader and the button
//! below it. A track is chosen on the board or by its name. Muting is left
//! to the buttons of the real board: the page only sets what they do.

use super::Goxlr;
use super::pages::{
    CHANNELS, FADERS, MUTE, Name, Names, available, choice, label, parse_colour, percent, range,
    volume,
};
use super::picture::{self, Zone};
use crate::configurator::layout;
use crate::theme::{self, palette};
use crate::ui_kit as kit;
use eframe::egui::{self, CursorIcon, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_i18n::tr;
use serde_json::json;

/// Names and order of GoXLR Utility.
const INPUTS: Names = &[
    ("Mic", "Mic", "Mic"),
    ("Chat", "Chat", "Chat"),
    ("Music", "Musica", "Music"),
    ("Game", "Gioco", "Game"),
    ("Console", "Console", "Console"),
    ("LineIn", "Line In", "Line In"),
    ("System", "Sistema", "System"),
    ("Sample", "Campioni", "Samples"),
];
const OUTPUTS: Names = &[
    ("LineOut", "Line Out", "Line Out"),
    ("Headphones", "Cuffie", "Headphones"),
    ("MicMonitor", "Ascolto mic", "Mic monitor"),
];

const FADER_STYLES: Names = &[
    ("TwoColour", "Due colori", "Two colours"),
    ("Gradient", "Gradiente", "Gradient"),
    ("Meter", "Livello", "Meter"),
    ("GradientMeter", "Livello con gradiente", "Gradient meter"),
];
const OFF_STYLES: Names = &[
    ("Dimmed", "Attivo attenuato", "Dimmed active"),
    ("Colour2", "Inattivo", "Inactive"),
    ("DimmedColour2", "Inattivo attenuato", "Dimmed inactive"),
];

/// What the editor is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Track {
    /// A part of the board; for a fader, whatever it controls.
    Board(Zone),
    /// A channel no fader controls.
    Loose(&'static str),
}

pub struct MixerPage {
    track: Track,
}

impl Default for MixerPage {
    fn default() -> Self {
        Self {
            track: Track::Board(Zone::Fader(0)),
        }
    }
}

/// What `channel` is called on the board, where a long name has no room.
pub(super) fn short_name(channel: &str) -> &'static str {
    let names = if channel == "MicMonitor" {
        OUTPUTS
    } else {
        CHANNELS
    };
    label(names, channel)
}

/// The fader that controls `channel`.
fn fader_of(g: &Goxlr, channel: &str) -> Option<usize> {
    FADERS
        .iter()
        .position(|f| g.text(&format!("/fader_status/{f}/channel")) == channel)
}

/// The board on the left and its controls on the right, or below it in a
/// narrow window. `draw` gets the size of the board, then `None` for the
/// controls, which come in from the right edge and leave there, as the
/// panels of the other devices.
pub(super) fn split(ui: &mut egui::Ui, mut draw: impl FnMut(&mut egui::Ui, Option<Vec2>)) {
    const BETWEEN: f32 = 20.0;
    /// What the volumes need beside the board.
    const CONTROLS: f32 = 640.0;
    let space = ui.available_size();
    if space.x < CONTROLS + BETWEEN + 220.0 {
        let size = picture::fit(vec2(space.x, 420.0));
        ui.vertical_centered(|ui| draw(ui, Some(size)));
        ui.add_space(12.0);
        draw(ui, None);
        return;
    }
    let widest = (space.x * 0.42).min(space.x - CONTROLS - BETWEEN);
    let size = picture::fit(vec2(widest, (space.y - 8.0).clamp(240.0, 760.0)));
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        draw(ui, Some(size));
        ui.add_space(BETWEEN);
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            vec2(width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing = ui.ctx().global_style().spacing.item_spacing;
                ui.set_width(width);
                let edge = ui.ctx().content_rect().right();
                let far = (edge - ui.max_rect().left()).max(0.0);
                let out = vec2(layout::panel_out(ui.ctx()) * far, 0.0);
                let moved = egui::emath::TSTransform::from_translation(out);
                ui.with_visual_transform(moved, |ui| draw(ui, None));
            },
        );
    });
}

impl MixerPage {
    pub fn ui(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        // A profile may have put it on a fader, or taken it away.
        if let Track::Loose(channel) = self.track
            && let Some(i) = fader_of(g, channel)
        {
            self.track = Track::Board(Zone::Fader(i));
        }
        split(ui, |ui, board| match board {
            Some(size) => self.board(ui, g, size),
            None => self.controls(ui, g),
        });
    }

    fn board(&mut self, ui: &mut egui::Ui, g: &mut Goxlr, size: Vec2) {
        let chosen = match self.track {
            Track::Board(zone) => Some(zone),
            Track::Loose(_) => None,
        };
        if let Some(zone) = picture::mixer(ui, g, size, chosen) {
            self.track = Track::Board(zone);
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        kit::panel(ui, |ui| self.volumes(ui, g));
        kit::panel(ui, |ui| self.editor(ui, g));
    }

    fn volumes(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        const TITLE: f32 = 30.0;
        const HEIGHT: f32 = 236.0;
        /// Between inputs and outputs.
        const APART: f32 = 21.0;
        let width = ui.available_width();
        let (whole, _) = ui.allocate_exact_size(vec2(width, TITLE + HEIGHT), Sense::hover());
        let column = (width - APART) / (INPUTS.len() + OUTPUTS.len()) as f32;
        let p = palette(ui);
        let mut left = whole.left();
        for (title, names) in [
            (tr("Ingressi", "Inputs"), INPUTS),
            (tr("Uscite", "Outputs"), OUTPUTS),
        ] {
            ui.painter().text(
                pos2(left + 4.0, whole.top()),
                egui::Align2::LEFT_TOP,
                title,
                theme::semibold(15.0),
                p.text,
            );
            for name in names {
                let place =
                    Rect::from_min_size(pos2(left, whole.top() + TITLE), vec2(column, HEIGHT));
                self.volume(ui, g, place, name);
                left += column;
            }
            if names == INPUTS {
                let x = left + APART / 2.0;
                ui.painter()
                    .vline(x, whole.y_range(), Stroke::new(1.0, p.border));
                left += APART;
            }
        }
    }

    /// One volume: its name, which chooses the track, slider and percentage.
    fn volume(&mut self, ui: &mut egui::Ui, g: &mut Goxlr, place: Rect, name: &Name) {
        /// Of the wheel of the mouse.
        const STEP: i64 = 10;
        const NAME: f32 = 34.0;
        const VALUE: f32 = 34.0;
        let p = palette(ui);
        let (channel, it, en) = *name;
        let shown = tr(it, en);
        let fader = fader_of(g, channel);
        let this = fader.map_or(Track::Loose(channel), |i| Track::Board(Zone::Fader(i)));
        let chosen = self.track == this;
        let place = place.shrink2(vec2(2.0, 0.0));

        let head = Rect::from_min_size(place.min, vec2(place.width(), NAME));
        let response = ui
            .interact(head, ui.scope_id().with(("track", channel)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, shown));
        if response.clicked() {
            self.track = this;
        }
        if chosen {
            ui.painter().rect(
                place,
                8.0,
                p.accent_soft,
                Stroke::new(1.0, p.accent),
                StrokeKind::Inside,
            );
        } else if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(place, 8.0, p.hover);
        }
        let ink = if chosen { p.text } else { p.text_secondary };
        let mut words = egui::text::LayoutJob::simple(
            shown.to_owned(),
            egui::FontId::proportional(11.5),
            ink,
            place.width(),
        );
        words.halign = egui::Align::Center;
        let words = ui.painter().layout_job(words);
        let at = head.center() - vec2(0.0, words.size().y / 2.0);
        ui.painter().galley(at, words, ink);

        let at = format!("/levels/volumes/{channel}");
        let old = g.number(&at);
        let mut new = old;
        // As wide as egui makes the slider, to have it in the middle.
        let half = ui.spacing().interact_size.y / 2.0;
        let track = Rect::from_min_max(
            pos2(place.center().x - half, head.bottom() + 2.0),
            pos2(place.center().x + half, place.bottom() - VALUE),
        );
        let mut inside = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("volume", channel))
                .max_rect(track)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        inside.spacing_mut().slider_width = track.height();
        let slider = egui::Slider::new(&mut new, 0..=255)
            .vertical()
            .show_value(false);
        let response = kit::slider(&mut inside, slider).on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::slider(true, percent(new) as f64, shown));

        if ui.rect_contains_pointer(place) {
            // The page stays where it is.
            let turned = ui.input_mut(|i| {
                i.smooth_scroll_delta = Vec2::ZERO;
                let turn = |event: &egui::Event| match event {
                    egui::Event::MouseWheel { delta, .. } if delta.y > 0.0 => 1,
                    egui::Event::MouseWheel { delta, .. } if delta.y < 0.0 => -1,
                    _ => 0,
                };
                i.events.iter().map(turn).sum::<i64>()
            });
            new = (new + STEP * turned).clamp(0, 255);
        }

        let foot = Rect::from_min_max(
            pos2(place.left(), place.bottom() - VALUE + 4.0),
            place.max - vec2(0.0, 4.0),
        );
        let mut inside = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("percent", channel))
                .max_rect(foot)
                .layout(egui::Layout::centered_and_justified(
                    egui::Direction::TopDown,
                )),
        );
        inside.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        inside.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
        inside.spacing_mut().button_padding = Vec2::ZERO;
        inside.spacing_mut().interact_size.x = 0.0;
        let mut typed = percent(new);
        let value = egui::DragValue::new(&mut typed).range(0..=100).suffix("%");
        if inside.add(value).changed() {
            new = volume(typed);
        }
        if new != old {
            g.set(&at, json!(new));
        }
    }

    /// The chosen track: its fader on the left, its button on the right.
    fn editor(&mut self, ui: &mut egui::Ui, g: &mut Goxlr) {
        match self.track {
            Track::Board(Zone::Fader(i)) => {
                let status = format!("/fader_status/{}", FADERS[i]);
                let channel = g.text(&format!("{status}/channel")).to_owned();
                title(
                    ui,
                    label(CHANNELS, &channel),
                    Some(&tr!("Cursore {}", "Fader {}", i + 1)),
                );
                beside(ui, |ui, first| {
                    if first {
                        kit::section_title(ui, tr("Cursore", "Fader"));
                        fader(ui, g, i, &channel);
                    } else {
                        kit::section_title(ui, tr("Tasto muto", "Mute button"));
                        target(ui, g, &format!("{status}/mute_type"));
                        if channel == "Chat" {
                            let at = "/settings/vc_mute_also_mute_cm";
                            let mut both = g.on(at);
                            let name = tr("Silenzia anche te in chat", "Mute you in the chat too");
                            if kit::with_label(ui, name, |ui| kit::toggle(ui, &mut both).changed())
                            {
                                g.set(at, json!(both));
                            }
                        }
                        lights(ui, g, &format!("/lighting/buttons/Fader{}Mute", i + 1));
                    }
                });
            }
            Track::Board(Zone::Mic) => {
                title(ui, tr("Tasto tosse", "Cough button"), None);
                beside(ui, |ui, first| {
                    if first {
                        kit::section_title(ui, tr("Funzione", "Function"));
                        let at = "/cough_button/is_toggle";
                        let mut hold = !g.on(at);
                        let name = tr("Solo finché lo tieni premuto", "Only while held");
                        if kit::with_label(ui, name, |ui| kit::toggle(ui, &mut hold).changed()) {
                            g.set(at, json!(!hold));
                        }
                        target(ui, g, "/cough_button/mute_type");
                    } else {
                        kit::section_title(ui, tr("Luce", "Light"));
                        lights(ui, g, "/lighting/buttons/Cough");
                    }
                });
            }
            Track::Board(_) => {
                title(ui, tr("Tasto censura", "Bleep button"), None);
                beside(ui, |ui, first| {
                    if first {
                        kit::section_title(ui, tr("Suono", "Sound"));
                        let name = tr("Volume", "Volume");
                        range(ui, g, name, "/levels/bleep", -34..=0, " dB");
                    } else {
                        kit::section_title(ui, tr("Luce", "Light"));
                        lights(ui, g, "/lighting/buttons/Bleep");
                    }
                });
            }
            Track::Loose(channel) => {
                title(ui, label(CHANNELS, channel), None);
                let mut to = None;
                kit::setting_row(ui, tr("Metti sul cursore", "Put on fader"), "", |ui| {
                    let all = [
                        (Some(0), "1"),
                        (Some(1), "2"),
                        (Some(2), "3"),
                        (Some(3), "4"),
                    ];
                    kit::segmented(ui, &mut to, &all);
                });
                if let Some(i) = to {
                    g.set(
                        &format!("/fader_status/{}/channel", FADERS[i]),
                        json!(channel),
                    );
                    self.track = Track::Board(Zone::Fader(i));
                }
            }
        }
    }
}

pub(super) fn title(ui: &mut egui::Ui, name: &str, tag: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(name)
                .font(theme::semibold(18.0))
                .color(palette(ui).text),
        );
        if let Some(tag) = tag {
            kit::tag(ui, tag);
        }
    });
    ui.add_space(8.0);
}

/// Two columns, or one under the other; `draw` gets `true` for the first.
pub(super) fn beside(ui: &mut egui::Ui, mut draw: impl FnMut(&mut egui::Ui, bool)) {
    if ui.available_width() < 460.0 {
        draw(ui, true);
        ui.add_space(8.0);
        draw(ui, false);
    } else {
        ui.spacing_mut().item_spacing.x = 28.0;
        ui.columns(2, |c| {
            for (i, ui) in c.iter_mut().enumerate() {
                ui.spacing_mut().item_spacing.x = 8.0;
                draw(ui, i == 0);
            }
        });
    }
}

fn fader(ui: &mut egui::Ui, g: &mut Goxlr, i: usize, channel: &str) {
    pick(
        ui,
        g,
        tr("Canale", "Channel"),
        &format!("/fader_status/{}/channel", FADERS[i]),
        CHANNELS,
        channel,
    );
    fader_light(ui, g, i);
}

/// The lights beside fader `i`.
pub(super) fn fader_light(ui: &mut egui::Ui, g: &mut Goxlr, i: usize) {
    let light = format!("/lighting/faders/{}", FADERS[i]);
    let at = format!("{light}/style");
    let style = g.text(&at).to_owned();
    pick(ui, g, tr("Luce", "Light"), &at, FADER_STYLES, &style);
    let top = format!("{light}/colours/colour_one");
    colour(ui, g, tr("Colore in alto", "Top colour"), &top);
    let bottom = format!("{light}/colours/colour_two");
    colour(ui, g, tr("Colore in basso", "Bottom colour"), &bottom);
}

fn target(ui: &mut egui::Ui, g: &mut Goxlr, at: &str) {
    let kind = g.text(at).to_owned();
    let names = available(g, MUTE, &kind);
    pick(ui, g, tr("Agisce", "Acts"), at, &names, &kind);
}

/// The light of the button at `at`.
pub(super) fn lights(ui: &mut egui::Ui, g: &mut Goxlr, at: &str) {
    let on = format!("{at}/colours/colour_one");
    colour(ui, g, tr("Colore attivo", "Active colour"), &on);
    let place = format!("{at}/off_style");
    let style = g.text(&place).to_owned();
    let name = tr("Da spento", "When off");
    pick(ui, g, name, &place, OFF_STYLES, &style);
    if style != "Dimmed" {
        let off = format!("{at}/colours/colour_two");
        colour(ui, g, tr("Colore inattivo", "Inactive colour"), &off);
    }
}

pub(super) fn pick(
    ui: &mut egui::Ui,
    g: &mut Goxlr,
    name: &str,
    at: &str,
    all: &[Name],
    now: &str,
) {
    if let Some(new) = kit::with_label(ui, name, |ui| choice(ui, at, now, all)) {
        g.set(at, json!(new));
    }
}

pub(super) fn colour(ui: &mut egui::Ui, g: &mut Goxlr, name: &str, at: &str) {
    let mut rgb = parse_colour(g.text(at));
    let changed = kit::with_label(ui, name, |ui| {
        egui::color_picker::color_edit_button_srgb(ui, &mut rgb)
            .on_hover_cursor(CursorIcon::PointingHand)
            .changed()
    });
    if changed {
        let [r, g_, b] = rgb;
        g.set(at, json!(format!("{r:02X}{g_:02X}{b:02X}")));
    }
}

#[cfg(test)]
mod tests {
    use super::super::keeper::{Board, Worker};
    use super::super::settings;
    use super::*;

    struct Desk {
        ctx: egui::Context,
        g: Goxlr,
        page: MixerPage,
    }

    impl Desk {
        fn new() -> Self {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let mut g = Goxlr::with(Worker::idle());
            g.adopt(0, Board::Ours { stream2: false }, Some(settings::default()));
            Self {
                ctx,
                g,
                page: MixerPage::default(),
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1060.0, 720.0))),
                events,
                ..Default::default()
            };
            let _ = self.ctx.run_ui(input, |ui| self.page.ui(ui, &mut self.g));
        }

        fn press(&mut self, from: egui::Pos2, to: egui::Pos2) {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![egui::Event::PointerMoved(from)]);
            self.frame(vec![button(from, true)]);
            if to != from {
                self.frame(vec![egui::Event::PointerMoved(to)]);
            }
            self.frame(vec![button(to, false)]);
            self.frame(vec![egui::Event::PointerGone]);
        }

        fn levels(&self) -> Vec<i64> {
            [INPUTS, OUTPUTS]
                .concat()
                .iter()
                .map(|(key, _, _)| self.g.number(&format!("/levels/volumes/{key}")))
                .collect()
        }
    }

    /// Every volume of the page is moved by a click on its own slider.
    #[test]
    fn every_volume_has_its_slider() {
        let mut desk = Desk::new();
        let mut moved = [false; 11];
        for x in (440..1060).step_by(6) {
            let before = desk.levels();
            let at = pos2(x as f32, 200.0);
            desk.press(at, at);
            let after = desk.levels();
            let changed: Vec<_> = (0..11).filter(|i| before[*i] != after[*i]).collect();
            assert!(changed.len() <= 1, "{changed:?} at {x}");
            for i in changed {
                moved[i] = true;
            }
        }
        assert!(moved.iter().all(|m| *m), "{moved:?}");
    }

    /// A click on the board chooses a track and changes nothing.
    #[test]
    fn a_click_on_the_board_only_chooses() {
        let mut desk = Desk::new();
        desk.frame(Vec::new());
        let start = desk.g.settings.clone();
        let mut seen = Vec::new();
        for y in (10..700).step_by(23) {
            for x in (4..430).step_by(17) {
                let at = pos2(x as f32, y as f32);
                desk.press(at, at);
                if !seen.contains(&desk.page.track) {
                    seen.push(desk.page.track);
                }
            }
        }
        assert_eq!(desk.g.settings, start);
        assert_eq!(seen.len(), 6, "{seen:?}");
    }

    /// The drawn fader follows the mouse from where it is, without a jump.
    #[test]
    fn a_drag_on_the_board_moves_the_volume() {
        let mut desk = Desk::new();
        desk.frame(Vec::new());
        let size = picture::fit(vec2(1060.0 * 0.42, 712.0));
        let from = pos2(size.x * 0.4, size.y * 0.5);
        desk.press(from, from - vec2(0.0, 30.0));
        assert_eq!(desk.page.track, Track::Board(Zone::Fader(1)));
        let chat = desk.g.number("/levels/volumes/Chat");
        assert!((150..200).contains(&chat), "{chat}");
        assert_eq!(desk.g.number("/levels/volumes/Mic"), 255);
    }

    #[test]
    fn a_track_put_on_a_fader_is_found_there() {
        let mut desk = Desk::new();
        desk.page.track = Track::Loose("Game");
        desk.frame(Vec::new());
        assert_eq!(desk.page.track, Track::Loose("Game"));
        desk.g.set("/fader_status/C/channel", json!("Game"));
        desk.frame(Vec::new());
        assert_eq!(desk.page.track, Track::Board(Zone::Fader(2)));
    }

    #[test]
    fn the_wheel_works_all_over_a_volume() {
        let mut desk = Desk::new();
        // On the name, the slider and the number.
        for y in [65.0, 180.0, 270.0] {
            for (delta, step) in [(1.0, 10), (-1.0, -10)] {
                let before = desk.levels();
                let to = egui::Event::PointerMoved(pos2(1020.0, y));
                desk.frame(vec![to.clone()]);
                desk.frame(vec![to]);
                desk.frame(vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: vec2(0.0, delta),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                }]);
                let after = desk.levels();
                assert_eq!(after[10] - before[10], step, "{y}");
                assert_eq!(after[..10], before[..10]);
            }
        }
    }

    fn left_of(shape: &egui::Shape, words: &str) -> Option<f32> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos.x),
            egui::Shape::Vec(all) => all.iter().find_map(|s| left_of(s, words)),
            _ => None,
        }
    }

    /// The controls come from the right edge; the board stays.
    #[test]
    fn the_controls_slide_in_as_on_the_other_devices() {
        let mut desk = Desk::new();
        let mut at = |out: f32| {
            layout::set_panel_out(&desk.ctx, out);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1060.0, 720.0))),
                ..Default::default()
            };
            let mut all = desk.ctx.run_ui(input, |ui| desk.page.ui(ui, &mut desk.g));
            all.textures_delta.clear();
            let words = tr("Ingressi", "Inputs");
            let found = all.shapes.iter().find_map(|s| left_of(&s.shape, words));
            found.expect("the volumes are drawn")
        };
        at(0.0);
        let [placed, half, gone] = [0.0, 0.5, 1.0].map(&mut at);
        assert!(placed < half && half < gone && gone >= 1060.0);
        assert!((half - (placed + gone) / 2.0).abs() < 1.0);
    }
}
