//! Presents an element of a photo when the pointer is on it, as in a product
//! presentation: its outline draws itself, a line comes out of it and forms
//! a box with its name and what it does.

use super::photo_view::{Mapping, fill_polygon};
use super::profile::{Element, Shape};
use crate::theme::{SEMIBOLD, palette};
use eframe::egui::{
    self, Color32, FontFamily, FontId, Id, LayerId, Order, Painter, Pos2, Rect, Shape as Drawn,
    Stroke, Vec2, pos2, vec2,
};

/// Seconds to come out, and to go back.
pub const IN: f32 = 0.8;
pub const OUT: f32 = 0.22;

/// The line: aslant out of the element, then level to the box.
const ASLANT: Vec2 = vec2(26.0, 26.0);
const LEVEL: f32 = 16.0;
/// Between the picture and a box above it.
const ABOVE: f32 = 12.0;
const PADDING: Vec2 = vec2(14.0, 9.0);
/// Between the two lines of text.
const LINES: f32 = 3.0;

/// What the box says under the name of an element.
pub struct Says {
    pub does: String,
    /// It is not what it does out of the box: told in the accent colour.
    pub changed: bool,
}

pub struct Callout<'a> {
    /// Where the boxes can be.
    pub area: Rect,
    pub says: &'a dyn Fn(&Element) -> Option<Says>,
}

/// How far a part of the animation is, when all of it is at `t`: it starts
/// at `from`, ends at `to`, slow at both ends.
fn part(t: f32, from: f32, to: f32) -> f32 {
    let x = ((t - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Callout<'_> {
    /// `t`: how far the animation is, 0 to 1. `under`: where to draw
    /// the outline, unless the element has it already.
    pub fn paint(
        &self,
        ui: &egui::Ui,
        under: Option<&Painter>,
        m: &Mapping,
        e: &Element,
        others: &[&Element],
        t: f32,
    ) {
        let p = palette(ui);
        let edge = outline(m, e);
        // It stays while the element is selected: under menus and questions.
        let layer = LayerId::new(Order::Middle, Id::unique("photo-callout"));
        let mut over = ui.ctx().layer_painter(layer);
        over.set_opacity(ui.opacity());

        let says = (self.says)(e);
        let name = FontId::new(14.5, FontFamily::Name(SEMIBOLD.into()));
        let name = over.layout_no_wrap(e.label().to_owned(), name, p.text);
        let does = says.map(|s| {
            let color = if s.changed {
                p.accent
            } else {
                p.text_secondary
            };
            let words = crate::ui_kit::shorten(&s.does, 40);
            over.layout_no_wrap(words, FontId::proportional(12.5), color)
        });
        let mut size = name.size();
        if let Some(does) = &does {
            size = vec2(size.x.max(does.size().x), size.y + LINES + does.size().y);
        }
        let others: Vec<Rect> = others.iter().map(|e| m.bounds(e)).collect();
        let size = size + PADDING * 2.0;
        let place = place(&edge, size, self.area, m.image_rect, &others);

        // The outline, from the far side to where the line comes out.
        let traced = part(t, 0.0, 0.42);
        if let Some(painter) = under {
            painter.add(fill_polygon(&edge, p.accent.gamma_multiply(0.12 * traced)));
            around(painter, &edge, place.from, traced, 2.0, p.accent);
        }
        // The line.
        let line = [place.from, place.bend, place.to];
        let line = along(&line, part(t, 0.36, 0.64));
        over.add(Drawn::line(line, Stroke::new(1.5, p.accent)));
        // The box, from where the line reaches it to the far side.
        let shown = part(t, 0.72, 0.94);
        over.rect_filled(place.shown, 6.0, p.surface.gamma_multiply(0.96 * shown));
        let sides = rounded(place.shown, 6.0);
        closing(&over, &sides, place.to, part(t, 0.6, 0.88), 1.5, p.accent);
        // The words, rising a little into place.
        let words = part(t, 0.8, 1.0);
        let at = place.shown.min + PADDING + vec2(0.0, 4.0 * (1.0 - words));
        let under = vec2(0.0, name.size().y + LINES);
        over.multiply_opacity(words);
        over.galley(at, name, p.text);
        if let Some(does) = does {
            over.galley(at + under, does, p.text);
        }
    }
}

/// The outline of an element on the screen.
fn outline(m: &Mapping, e: &Element) -> Vec<Pos2> {
    match e.shape {
        Shape::Polygon(points) => m.polygon(points),
        Shape::Rounded { rect, radius } => {
            rounded(m.rect(&rect), m.width_len(radius).clamp(1.0, 12.0))
        }
        Shape::Circle { cx, cy, r } => {
            let (c, r) = (m.point(cx, cy), m.width_len(r));
            let at = |i: u8| c + r * Vec2::angled(f32::from(i) / 48.0 * std::f32::consts::TAU);
            (0..48).map(at).collect()
        }
    }
}

fn rounded(rect: Rect, radius: f32) -> Vec<Pos2> {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let inner = rect.shrink(r);
    let corners = [
        inner.right_bottom(),
        inner.left_bottom(),
        inner.left_top(),
        inner.right_top(),
    ];
    let mut points = Vec::new();
    for (i, c) in (0u8..).zip(corners) {
        for step in 0u8..=6 {
            let turn = f32::from(i) + f32::from(step) / 6.0;
            points.push(c + r * Vec2::angled(turn * std::f32::consts::FRAC_PI_2));
        }
    }
    points
}

/// Where the line and the box of an element are.
struct Place {
    /// On the outline.
    from: Pos2,
    bend: Pos2,
    /// On the side of the box.
    to: Pos2,
    shown: Rect,
}

/// Away from the middle of the picture and upwards, when there is room and
/// no other element is in the way, even only of the line. Among the keys of
/// a keyboard one always is: then the line goes up to a box above the
/// picture. The box never leaves `area`, unless it is too small for it.
fn place(edge: &[Pos2], size: Vec2, area: Rect, picture: Rect, others: &[Rect]) -> Place {
    let bounds = Rect::from_points(edge);
    let out = if bounds.center().x < picture.center().x {
        -1.0
    } else {
        1.0
    };
    let to_side = |x: f32, y: f32| {
        let towards = |p: &Pos2| p.x * x + p.y * y;
        let from = edge
            .iter()
            .copied()
            .max_by(|a, b| towards(a).total_cmp(&towards(b)))
            .unwrap_or(bounds.center());
        let bend = from + vec2(ASLANT.x * x, ASLANT.y * y);
        let to = bend + vec2(LEVEL * x, 0.0);
        let left = if x > 0.0 { to.x } else { to.x - size.x };
        let shown = Rect::from_min_size(pos2(left, to.y - size.y / 2.0), size);
        Place {
            from,
            bend,
            to,
            shown,
        }
    };
    let ways = [(out, -1.0), (-out, -1.0), (out, 1.0), (-out, 1.0)];
    let fits = |p: &Place| area.contains_rect(p.shown);
    let free = |p: &Place| {
        let line = [p.from, p.bend, p.to];
        let on_line = |o: &Rect| {
            (1u8..=20).any(|i| {
                let so_far = along(&line, f32::from(i) / 20.0);
                so_far.last().is_some_and(|at| o.contains(*at))
            })
        };
        !others.iter().any(|o| o.intersects(p.shown) || on_line(o))
    };
    let above = |x: f32| {
        let from = pos2(bounds.center().x, bounds.top());
        let bend = pos2(from.x, picture.top() - ABOVE - size.y / 2.0);
        let to = bend + vec2(LEVEL * x, 0.0);
        let left = if x > 0.0 { to.x } else { to.x - size.x };
        Place {
            from,
            bend,
            to,
            shown: Rect::from_min_size(pos2(left, bend.y - size.y / 2.0), size),
        }
    };
    let places = || ways.into_iter().map(|(x, y)| to_side(x, y)).filter(fits);
    places()
        .find(free)
        .or_else(|| [out, -out].into_iter().map(above).find(fits))
        .or_else(|| places().next())
        .unwrap_or_else(|| {
            // Nowhere: over the picture, moved inside.
            let mut p = to_side(-out, -1.0);
            let low = (area.max - size).max(area.min);
            let inside = p.shown.min.clamp(area.min, low) - p.shown.min;
            p.shown = p.shown.translate(inside);
            p.to += inside;
            p.bend += inside;
            p
        })
}

fn length(points: &[Pos2]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// The first `share` (0 to 1) of a line.
fn along(points: &[Pos2], share: f32) -> Vec<Pos2> {
    let mut left = length(points) * share;
    let mut done: Vec<Pos2> = points.first().copied().into_iter().collect();
    for w in points.windows(2) {
        let step = w[0].distance(w[1]);
        if step >= left {
            if step > 0.0 {
                done.push(w[0].lerp(w[1], left / step));
            }
            break;
        }
        done.push(w[1]);
        left -= step;
    }
    done
}

/// A closed outline as the two halves that go from `start` to its far side.
fn halves(edge: &[Pos2], start: Pos2) -> [Vec<Pos2>; 2] {
    // Where `start` is on the outline: it can be in the middle of a side.
    let n = edge.len();
    let near = |i: usize| {
        let (a, b) = (edge[i], edge[(i + 1) % n]);
        let d = b - a;
        let share = (start - a).dot(d) / d.length_sq().max(f32::EPSILON);
        a + d * share.clamp(0.0, 1.0)
    };
    let Some(side) = (0..n).min_by(|a, b| {
        let far = |i: usize| near(i).distance_sq(start);
        far(*a).total_cmp(&far(*b))
    }) else {
        return [Vec::new(), Vec::new()];
    };
    let start = near(side);
    let mut round = vec![start];
    round.extend((1..=n).map(|i| edge[(side + i) % n]));
    round.push(start);
    let one = along(&round, 0.5);
    round.reverse();
    [one, along(&round, 0.5)]
}

/// Draws the outline from the far side of `end`, both ways, to `end`.
fn around(painter: &Painter, edge: &[Pos2], end: Pos2, share: f32, width: f32, color: Color32) {
    for mut half in halves(edge, end) {
        half.reverse();
        stroke(painter, &half, share, width, color);
    }
}

/// Draws the outline from `start`, both ways, to the far side.
fn closing(painter: &Painter, edge: &[Pos2], start: Pos2, share: f32, width: f32, color: Color32) {
    for half in halves(edge, start) {
        stroke(painter, &half, share, width, color);
    }
}

fn stroke(painter: &Painter, line: &[Pos2], share: f32, width: f32, color: Color32) {
    if share > 0.0 {
        painter.add(Drawn::line(along(line, share), Stroke::new(width, color)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<Pos2> {
        rounded(
            Rect::from_min_size(pos2(100.0, 100.0), Vec2::splat(20.0)),
            0.0,
        )
    }

    #[test]
    fn a_line_grows_from_its_start_to_its_end() {
        let line = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0)];
        assert_eq!(along(&line, 0.25).last(), Some(&pos2(5.0, 0.0)));
        assert_eq!(along(&line, 0.75).last(), Some(&pos2(10.0, 5.0)));
        assert_eq!(along(&line, 1.0).last(), Some(&pos2(10.0, 10.0)));
    }

    #[test]
    fn the_two_halves_meet_on_the_far_side() {
        let [a, b] = halves(&square(), pos2(120.0, 110.0));
        assert!((length(&a) - 40.0).abs() < 0.01);
        assert!((length(&b) - 40.0).abs() < 0.01);
        assert!(a[0].distance(pos2(120.0, 110.0)) < 0.01);
        for half in [a, b] {
            assert!(half.last().unwrap().distance(pos2(100.0, 110.0)) < 0.01);
        }
    }

    #[test]
    fn the_line_does_not_cross_the_button_beside() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
        let button = Rect::from_min_size(pos2(320.0, 200.0), Vec2::splat(20.0));
        let beside = button.translate(vec2(22.0, -8.0));
        let edge = rounded(button, 4.0);
        let size = vec2(120.0, 50.0);
        assert!(place(&edge, size, area, area, &[]).to.x > button.right());
        let p = place(&edge, size, area, area, &[beside]);
        assert!(p.to.x < button.left());
    }

    /// A key has others all around: its box covers none of them.
    #[test]
    fn the_box_of_a_key_is_above_the_keyboard() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
        let picture = Rect::from_min_max(pos2(0.0, 120.0), pos2(600.0, 280.0));
        let size = vec2(180.0, 50.0);
        let key = |x: u16, y: u16| {
            let at = pos2(f32::from(x) * 24.0, 120.0 + f32::from(y) * 24.0);
            Rect::from_min_size(at, Vec2::splat(22.0))
        };
        let all: Vec<Rect> = (0..25)
            .flat_map(|x| (0..6).map(move |y| key(x, y)))
            .collect();
        for one in &all {
            let others: Vec<Rect> = all.iter().filter(|o| *o != one).copied().collect();
            let p = place(&rounded(*one, 3.0), size, area, picture, &others);
            assert!(area.contains_rect(p.shown));
            assert!(all.iter().all(|k| !k.intersects(p.shown)), "{one:?}");
        }
    }

    /// Wherever the element is, the box is inside and does not cover it.
    #[test]
    fn the_box_has_a_place_beside_every_element() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
        let size = vec2(180.0, 50.0);
        for x in (0u16..=28).map(|i| f32::from(i) * 20.0) {
            for y in (0u16..=18).map(|i| f32::from(i) * 20.0) {
                let button = Rect::from_min_size(pos2(x, y), Vec2::splat(20.0));
                let p = place(&rounded(button, 4.0), size, area, area, &[]);
                assert!(area.contains_rect(p.shown), "{x} {y}");
                assert!(!p.shown.intersects(button), "{x} {y}");
            }
        }
    }
}
