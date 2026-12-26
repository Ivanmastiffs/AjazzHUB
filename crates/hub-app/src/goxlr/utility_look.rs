//! The parts of GoXLR Utility's pages, drawn as goxlr-ui does (see NOTICE):
//! its measures and typeface, in the colours of the app. Everything is placed on a [`Sheet`],
//! which is as large as there and shrinks where there is no room.

use super::lighting::{direction, on_wheel, place_on_wheel, typed};
use super::pages::{parse_colour, percent, volume};
use crate::theme::{self, Palette, palette};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Vec2, pos2, vec2,
};
use hub_i18n::tr;

pub const PANEL_HEIGHT: f32 = 293.0;
/// Around the columns of a panel, between two of them, between panels.
pub const EDGE: f32 = 24.0;
pub const GAP: f32 = 6.0;
pub const BETWEEN: f32 = 14.0;
/// A list or a wheel, and a list of longer words.
pub const COLUMN: f32 = 200.0;
pub const WIDE: f32 = 280.0;
pub const SLIDERS: f32 = 184.0;
/// A volume of the mixer.
pub const VOLUME: f32 = 92.0;
const HEAD: f32 = 49.0;
const TOP: f32 = 83.0;
const BOTTOM: f32 = 269.0;
const ITEM: f32 = 30.0;
const TEXT: f32 = 40.0 / 3.0;

/// Where the first of `count` items is in its column, and from one to the
/// next: five are closer, to be all in sight (GoXLR Utility scrolls them).
fn rows(count: usize, titled: bool) -> (f32, f32) {
    match (count, titled) {
        (5.., _) => (TOP + 4.0, 36.0),
        (_, true) => (95.0, 38.4),
        (_, false) => (81.0, 38.4),
    }
}

/// A page that is `size` large on GoXLR Utility.
pub struct Sheet<'a> {
    ui: &'a mut egui::Ui,
    origin: Pos2,
    scale: f32,
    p: &'static Palette,
}

impl<'a> Sheet<'a> {
    pub fn new(ui: &'a mut egui::Ui, size: Vec2) -> Self {
        let room = ui.available_width();
        let scale = (room / size.x).min(1.0);
        let (rect, _) = ui.allocate_exact_size(vec2(room, size.y * scale), Sense::hover());
        let origin = pos2(rect.center().x - size.x * scale / 2.0, rect.top());
        let p = palette(ui);
        Self {
            ui,
            origin,
            scale,
            p,
        }
    }

    /// What cannot be used now.
    fn half(&self, colour: Color32) -> Color32 {
        colour.lerp_to_gamma(self.p.canvas, 0.5)
    }

    /// The colours of something to click.
    fn paint_of(&self, on: bool, response: &Response) -> (Color32, Color32) {
        if on {
            (self.p.accent, self.p.on_accent)
        } else if response.hovered() {
            (self.p.hover, self.p.text)
        } else {
            (self.p.raised, self.p.text)
        }
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(
            self.origin + vec2(x, y) * self.scale,
            vec2(w, h) * self.scale,
        )
    }

    fn text(&self, at: Pos2, align: Align2, text: &str, colour: Color32) {
        let font = theme::league(TEXT * self.scale);
        self.ui.painter().text(at, align, text, font, colour);
    }

    fn centred(&self, x: f32, y: f32, text: &str, colour: Color32) {
        let at = self.rect(x, y, 0.0, 0.0).min;
        self.text(at, Align2::CENTER_CENTER, &text.to_uppercase(), colour);
    }

    fn area(
        &self,
        rect: Rect,
        id: impl egui::AsIdSalt,
        role: egui::Role,
        on: bool,
        name: &str,
    ) -> Response {
        let response = self
            .ui
            .interact(rect, self.ui.scope_id().with(id), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::selected(role, true, on, name));
        response
    }

    fn focus(&self, response: &Response) {
        if response.has_focus() {
            self.ui.painter().rect_stroke(
                response.rect,
                0.0,
                Stroke::new(1.5, Color32::WHITE),
                StrokeKind::Inside,
            );
        }
    }

    /// The groups of lights, joined.
    pub fn tabs<T: PartialEq + Copy>(&mut self, middle: f32, value: &mut T, all: &[(T, &str)]) {
        const SIZE: Vec2 = vec2(100.0, 27.0);
        let left = middle - (SIZE.x + 2.0) * all.len() as f32 / 2.0;
        let before = *value;
        for (i, (this, name)) in all.iter().enumerate() {
            let rect = self.rect(left + (SIZE.x + 2.0) * i as f32, 0.0, SIZE.x, SIZE.y);
            let on = before == *this;
            let response = self.area(rect, ("tab", i), egui::Role::Tab, on, name);
            let round = |here: bool| if here { 5 } else { 0 };
            let (first, last) = (round(i == 0), round(i + 1 == all.len()));
            let corners = CornerRadius {
                nw: first,
                sw: first,
                ne: last,
                se: last,
            };
            let (fill, ink) = self.paint_of(on, &response);
            self.ui.painter().rect_filled(rect, corners, fill);
            self.text(rect.center(), Align2::CENTER_CENTER, name, ink);
            self.focus(&response);
            if response.clicked() {
                *value = *this;
            }
        }
    }

    pub fn panel(&mut self, x: f32, y: f32, width: f32, title: &str) {
        let rect = self.rect(x, y, width, PANEL_HEIGHT);
        self.ui.painter().rect_filled(rect, 0.0, self.p.canvas);
        self.centred(x + width / 2.0, y + 30.0, title, self.p.text);
    }

    /// "Applica a Tutti", at the right of a panel's title.
    /// `right` is where the last column ends.
    pub fn apply_to_all(&mut self, right: f32, y: f32, id: &str) -> bool {
        let rect = self.rect(right - 150.0, y + 19.0, 150.0, 23.0);
        let name = tr("Applica a Tutti", "Apply to All");
        let response = self.area(rect, ("all", id), egui::Role::Button, false, name);
        let (fill, ink) = self.paint_of(false, &response);
        self.ui.painter().rect_filled(rect, 0.0, fill);
        self.text(rect.center(), Align2::CENTER_CENTER, name, ink);
        self.focus(&response);
        response.clicked()
    }

    fn column(&mut self, x: f32, y: f32, width: f32, title: &str) {
        // Without a title the band is lower, as over the list of the faders.
        let head = if title.is_empty() { 20.0 } else { TOP - HEAD };
        let body = self.rect(x, y + HEAD, width, BOTTOM - HEAD);
        let band = self.rect(x, y + HEAD, width, head);
        self.ui.painter().rect_filled(body, 0.0, self.p.surface);
        self.ui.painter().rect_filled(band, 0.0, self.p.raised);
        self.centred(x + width / 2.0, y + HEAD + head / 2.0, title, self.p.text);
    }

    fn item(&self, rect: Rect, id: impl egui::AsIdSalt, many: bool, on: bool, name: &str) -> bool {
        let role = if many {
            egui::Role::CheckBox
        } else {
            egui::Role::RadioButton
        };
        let response = self.area(rect, id, role, on, name);
        let (fill, ink) = self.paint_of(on, &response);
        self.ui.painter().rect_filled(rect, 0.0, fill);
        let at = rect.left_center() + vec2(8.0 * self.scale, 0.0);
        self.text(at, Align2::LEFT_CENTER, name, ink);
        self.focus(&response);
        response.clicked()
    }

    /// A list to pick one from; `true` if it changed.
    pub fn list<T: PartialEq + Copy>(
        &mut self,
        [x, y, width]: [f32; 3],
        title: &str,
        value: &mut T,
        options: &[(T, &str)],
    ) -> bool {
        self.column(x, y, width, title);
        let before = *value;
        let (first, step) = rows(options.len(), !title.is_empty());
        for (i, (this, name)) in options.iter().enumerate() {
            let rect = self.rect(x + 5.0, y + first + step * i as f32, width - 10.0, ITEM);
            if self.item(rect, ("list", x as i32, i), false, before == *this, name) {
                *value = *this;
            }
        }
        *value != before
    }

    /// Choices that are on or off each by itself; the one clicked.
    pub fn switches(
        &mut self,
        [x, y, width]: [f32; 3],
        title: &str,
        all: &[(bool, &str)],
    ) -> Option<usize> {
        self.column(x, y, width, title);
        let (first, step) = rows(all.len(), true);
        let mut clicked = None;
        for (i, (on, name)) in all.iter().enumerate() {
            let rect = self.rect(x + 5.0, y + first + step * i as f32, width - 10.0, ITEM);
            if self.item(rect, ("switch", x as i32, i), true, *on, name) {
                clicked = Some(i);
            }
        }
        clicked
    }

    /// The wheel with the colour in use and its code; the new colour, if any.
    pub fn wheel(
        &mut self,
        [x, y, width]: [f32; 3],
        id: &str,
        title: &str,
        hex: &str,
    ) -> Option<String> {
        const RADIUS: f32 = 60.0;
        const HEIGHT: f32 = 34.0;
        self.column(x, y, width, title);
        let old = parse_colour(hex);
        let mut new = None;
        let place = self.rect(
            x + width / 2.0 - RADIUS,
            y + 157.0 - RADIUS,
            2.0 * RADIUS,
            2.0 * RADIUS,
        );
        let response = self
            .ui
            .interact(
                place,
                self.ui.scope_id().with(("wheel", id)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Crosshair);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, title));
        let (centre, radius) = (place.center(), RADIUS * self.scale);
        if let Some(pointer) = response.interact_pointer_pos()
            && (response.clicked() || response.dragged())
        {
            let from = pointer - centre;
            let hue = from.x.atan2(-from.y) / std::f32::consts::TAU;
            let strength = (from.length() / radius).min(1.0);
            let [r, g, b] = on_wheel(hue.rem_euclid(1.0), strength);
            new = Some(format!("{r:02X}{g:02X}{b:02X}"));
        }
        self.paint_wheel(centre, radius);
        let [r, g, b] = old;
        let own = Color32::from_rgb(r, g, b);
        // At rest there is no mark, as there; it helps while choosing.
        if response.dragged() || response.hovered() || response.has_focus() {
            let (hue, strength) = place_on_wheel(old);
            let mark = centre + direction(hue) * strength * radius;
            let painter = self.ui.painter();
            painter.circle(mark, 5.0, own, Stroke::new(2.0, Color32::WHITE));
            painter.circle_stroke(mark, 6.5, Stroke::new(1.0, Color32::from_black_alpha(160)));
        }

        let bar = y + BOTTOM - HEIGHT;
        let band = self.rect(x, bar, width, HEIGHT);
        self.ui.painter().rect_filled(band, 0.0, self.p.raised);
        let swatch = self.rect(x, bar, HEIGHT, HEIGHT);
        self.ui.painter().rect_filled(swatch, 0.0, own);
        let room = self.rect(x + width / 2.0 - 40.0, bar + 4.0, 80.0, HEIGHT - 8.0);
        if let Some(text) = self.field(room, id, &format!("#{hex}"), 7) {
            new = typed(&text).filter(|t| t != hex).or(new.take());
        }
        let cross = self.rect(x + width - HEIGHT, bar, HEIGHT, HEIGHT);
        let name = tr("Spegni questa luce", "Turn this light off");
        let off = self
            .area(cross, ("off", id), egui::Role::Button, false, name)
            .on_hover_text(name);
        let ink = if off.hovered() {
            self.p.accent
        } else {
            self.p.text
        };
        let arm = Vec2::splat(4.5 * self.scale);
        for arm in [arm, vec2(arm.x, -arm.y)] {
            let ends = [cross.center() - arm, cross.center() + arm];
            let line = Stroke::new(2.0 * self.scale, ink);
            self.ui.painter().line_segment(ends, line);
        }
        self.focus(&off);
        if off.clicked() {
            new = Some("000000".to_owned());
        }
        new.filter(|new| new != hex)
    }

    /// Something to type in that shows `shown`; the text, when it is done.
    /// While it is being typed, the text is the user's.
    fn field(&mut self, room: Rect, id: &str, shown: &str, limit: usize) -> Option<String> {
        let field = self.ui.scope_id().with(("field", id));
        let mut text = self
            .ui
            .data(|d| d.get_temp::<String>(field))
            .unwrap_or_else(|| shown.to_owned());
        let edit = egui::TextEdit::singleline(&mut text)
            .id(field.with("edit"))
            .char_limit(limit)
            .font(theme::league(TEXT * self.scale))
            .text_color(self.p.accent)
            .align(Align2::CENTER_CENTER)
            .margin(egui::Margin::ZERO)
            .frame(egui::Frame::NONE);
        // Not `put`, which would move what comes after the sheet.
        let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
        let place = egui::UiBuilder::new().max_rect(room).layout(layout);
        let mut inside = self.ui.new_child(place);
        inside.spacing_mut().interact_size.y = 0.0;
        let response = inside.add(edit);
        let typed = response.lost_focus().then(|| text.clone());
        if response.has_focus() {
            self.ui.data_mut(|d| d.insert_temp(field, text));
        } else {
            self.ui.data_mut(|d| d.remove::<String>(field));
        }
        typed
    }

    /// A volume from 0 to 255, upright, with its name above and the
    /// percentage below; the new one, if any.
    pub fn volume(&mut self, x: f32, id: &str, name: &str, value: i64) -> Option<i64> {
        const LINE: [f32; 2] = [HEAD + 38.0, 130.0];
        const THUMB: f32 = 8.0;
        const HEIGHT: f32 = 37.0;
        /// Of the wheel of the mouse, as there.
        const STEP: i64 = 10;
        let body = self.rect(x, HEAD, VOLUME, BOTTOM - HEAD);
        self.ui.painter().rect_filled(body, 0.0, self.p.surface);
        let middle = x + VOLUME / 2.0;
        self.centred(middle, HEAD + 19.0, name, self.p.text);

        let line = self.rect(middle - 1.5, LINE[0], 3.0, LINE[1]);
        let place = line.expand2(vec2(22.0, 0.0) * self.scale);
        let thumb = THUMB * self.scale;
        let (top, bottom) = (line.top() + thumb, line.bottom() - thumb);
        let sense = Sense::click_and_drag();
        let area = self.ui.scope_id().with(("volume", id));
        let response = self
            .ui
            .interact(place, area, sense)
            .on_hover_cursor(CursorIcon::PointingHand);
        let mut new = value;
        if let Some(pointer) = response.interact_pointer_pos() {
            let up = (bottom - pointer.y) / (bottom - top);
            new = (up.clamp(0.0, 1.0) * 255.0).round() as i64;
        }
        if self.ui.rect_contains_pointer(body) {
            // The page stays where it is.
            let turned = self.ui.input_mut(|i| {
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
        if response.has_focus() {
            let arrows = egui::EventFilter {
                vertical_arrows: true,
                ..Default::default()
            };
            self.ui
                .memory_mut(|m| m.set_focus_lock_filter(area, arrows));
            let step = self.ui.input(|i| {
                i64::from(i.key_pressed(egui::Key::ArrowUp))
                    - i64::from(i.key_pressed(egui::Key::ArrowDown))
            });
            new = (new + step).clamp(0, 255);
        }
        let shown = percent(new);
        response.widget_info(|| egui::WidgetInfo::slider(true, shown as f64, name));

        let at = egui::lerp(bottom..=top, new as f32 / 255.0);
        let painter = self.ui.painter();
        painter.rect_filled(line, 1.5, self.p.hover);
        let below = Rect::from_min_max(pos2(line.left(), at), line.max);
        painter.rect_filled(below, 1.5, self.p.accent);
        painter.circle_filled(pos2(line.center().x, at), thumb, self.p.accent);
        self.focus(&response);

        let band = self.rect(x, BOTTOM - HEIGHT, VOLUME, HEIGHT);
        self.ui.painter().rect_filled(band, 0.0, self.p.raised);
        let room = band.shrink2(vec2(10.0, 6.0) * self.scale);
        if let Some(text) = self.field(room, id, &format!("{shown}%"), 4)
            && let Ok(typed) = text.trim().trim_end_matches('%').trim().parse::<i64>()
            && typed.clamp(0, 100) != shown
        {
            new = volume(typed);
        }
        (new != value).then_some(new)
    }

    fn paint_wheel(&self, centre: Pos2, radius: f32) {
        const STEPS: u32 = 96;
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(centre, Color32::WHITE);
        for i in 0..STEPS {
            let hue = i as f32 / STEPS as f32;
            let [r, g, b] = on_wheel(hue, 1.0);
            let at = centre + direction(hue) * radius;
            mesh.colored_vertex(at, Color32::from_rgb(r, g, b));
            mesh.add_triangle(0, i + 1, (i + 1) % STEPS + 1);
        }
        self.ui.painter().add(mesh);
        // Hides the steps of the rim.
        self.ui
            .painter()
            .circle_stroke(centre, radius, Stroke::new(1.0, self.p.surface));
    }

    /// From 0 to 100, with its name above and the number below.
    pub fn slider(&mut self, [x, y]: [f32; 2], name: &str, value: i64, used: bool) -> Option<i64> {
        let (ink, dot, sense) = if used {
            (self.p.text, self.p.accent, Sense::click_and_drag())
        } else {
            (
                self.half(self.p.text),
                self.half(self.p.accent),
                Sense::hover(),
            )
        };
        let middle = x + SLIDERS / 2.0;
        self.centred(middle, y, name, ink);
        let line = self.rect(x + 8.0, y + 18.5, SLIDERS - 11.0, 3.0);
        self.ui.painter().rect_filled(line, 1.5, self.p.hover);
        let mut new = value;
        let place = line.expand2(vec2(8.0, 7.0) * self.scale);
        let id = self.ui.scope_id().with(("slider", y as i32));
        let mut response = self.ui.interact(place, id, sense);
        if used {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
        }
        if let Some(pointer) = response.interact_pointer_pos() {
            let along = (pointer.x - line.left()) / line.width();
            new = (along * 100.0).round().clamp(0.0, 100.0) as i64;
        }
        if response.has_focus() {
            let arrows = egui::EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            };
            self.ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
            let step = self.ui.input(|i| {
                i64::from(i.key_pressed(egui::Key::ArrowRight))
                    - i64::from(i.key_pressed(egui::Key::ArrowLeft))
            });
            new = (new + step).clamp(0, 100);
        }
        response.widget_info(|| egui::WidgetInfo::slider(used, new as f64, name));
        let at = pos2(
            line.left() + line.width() * new as f32 / 100.0,
            line.center().y,
        );
        self.ui.painter().circle_filled(at, 8.0 * self.scale, dot);
        self.focus(&response);
        self.centred(middle, y + 39.0, &new.to_string(), dot);
        (new != value).then_some(new)
    }

    /// Two arrows and, below, neither; the new choice.
    pub fn waterfall(&mut self, [x, y]: [f32; 2], now: &str, used: bool) -> Option<&'static str> {
        let shade = |on: bool| {
            let colour = if on {
                self.p.accent
            } else {
                self.half(self.p.accent)
            };
            if used { colour } else { self.half(colour) }
        };
        let words = self.p.text;
        let title = tr("Impostazioni Cascata", "Waterfall Settings");
        let ink = if used { words } else { self.half(words) };
        self.centred(x + SLIDERS / 2.0, y, title, ink);
        let mut places = Vec::new();
        for (key, name, middle, flip) in [
            ("Up", tr("Su", "Up"), 46.0, 1.0),
            ("Down", tr("Giù", "Down"), 138.0, -1.0),
        ] {
            let place = self.rect(x + middle - 14.0, y + 18.0, 28.0, 42.0);
            let at = |dx: f32, dy: f32| place.center() + vec2(dx, dy * flip) * self.scale;
            let fill = shade(now == key);
            let head = vec![at(0.0, -19.0), at(12.0, -6.0), at(-12.0, -6.0)];
            let round = Stroke::new(2.0 * self.scale, fill);
            let head = Shape::convex_polygon(head, fill, round);
            self.ui.painter().add(head);
            let body = Rect::from_two_pos(at(-4.5, -6.0), at(4.5, 20.0));
            self.ui.painter().rect_filled(body, 2.0 * self.scale, fill);
            places.push((key, name, place));
        }
        let place = self.rect(x, y + 64.0, SLIDERS, 19.0);
        let name = tr("Disabilitata", "Off");
        self.ui
            .painter()
            .rect_filled(place, 0.0, shade(now == "Off"));
        self.text(place.center(), Align2::CENTER_CENTER, name, Color32::WHITE);
        places.push(("Off", name, place));

        if !used {
            return None;
        }
        let mut chosen = None;
        for (key, name, place) in places {
            let role = egui::Role::RadioButton;
            let response = self.area(place, ("fall", key), role, now == key, name);
            self.focus(&response);
            if response.clicked() && now != key {
                chosen = Some(key);
            }
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_works_all_over_a_volume() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let turn = |y: f32, delta: f32| {
            let mut new = None;
            let wheel = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, delta),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            };
            let to = egui::Event::PointerMoved(pos2(VOLUME / 2.0, y));
            for events in [vec![to.clone()], vec![to], vec![wheel]] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(VOLUME, 600.0))),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run_ui(input, |ui| {
                    new = Sheet::new(ui, vec2(VOLUME, PANEL_HEIGHT)).volume(0.0, "a", "A", 250);
                });
            }
            new
        };
        // The slider, then the number.
        for y in [150.0, BOTTOM - 15.0] {
            assert_eq!((turn(y, 1.0), turn(y, -1.0)), (Some(255), Some(240)), "{y}");
        }
        assert_eq!(turn(500.0, 1.0), None);
    }
    #[test]
    fn every_item_of_a_list_is_in_sight() {
        for (count, titled) in [(2, true), (3, true), (4, false), (5, true)] {
            let (first, step) = rows(count, titled);
            assert!(step > ITEM);
            assert!(first + step * (count - 1) as f32 + ITEM <= BOTTOM - 4.0);
        }
    }
}
