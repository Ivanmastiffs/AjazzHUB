//! Shared building blocks of every page: page header, cards, setting rows,
//! toggle, primary button, tags, navigation items and line icons.
//! Pages compose these instead of styling widgets themselves.

use crate::configurator::profile::{Element, ElementKind};
use crate::theme::{self, palette};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, Painter, Pos2, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, Vec2,
};
use i18n::tr;

// ---------------------------------------------------------------- layout

/// Page title, the same on every page: the page's name, and on a device
/// page a tag with the device (a green dot while it is connected).
pub fn page_header(ui: &mut egui::Ui, title: &str, device: Option<(&str, bool)>) {
    page_header_with(ui, title, device, |_| {});
}

/// The same, with more after the device's tag.
pub fn page_header_with(
    ui: &mut egui::Ui,
    title: &str,
    device: Option<(&str, bool)>,
    more: impl FnOnce(&mut egui::Ui),
) {
    let p = palette(ui);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(
            RichText::new(title)
                .text_style(theme::title_style())
                .color(p.text),
        );
        if let Some((name, connected)) = device {
            ui.add_space(6.0);
            if connected {
                status_tag(ui, name, p.success);
            } else {
                tag(ui, name);
            }
        }
        more(ui);
    });
    ui.add_space(14.0);
}

/// The reason a whole page is greyed out ([`unavailable_area`]), as a tag
/// on the right of the [`page_header`] row of `page` (the page's content
/// rect). Painted above the page, so it is not greyed out with it.
pub fn page_notice(ui: &egui::Ui, page: Rect, reason: &str) {
    let p = palette(ui);
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("page-notice"),
    ));
    let galley = painter.layout_no_wrap(
        reason.to_owned(),
        egui::TextStyle::Small.resolve(ui.style()),
        p.text_secondary,
    );
    let size = galley.size() + Vec2::new(16.0, 4.0);
    // Centred on the title row: 4 px of space, then a row 32 px high.
    let rect = Rect::from_min_size(
        Pos2::new(
            page.right() - size.x,
            page.top() + 4.0 + (32.0 - size.y) / 2.0,
        ),
        size,
    );
    painter.rect_filled(rect, CornerRadius::same(10), p.raised);
    painter.galley(rect.min + Vec2::new(8.0, 2.0), galley, p.text_secondary);
}

/// Surface card with the standard padding.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = palette(ui);
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Marks the inside of a [`panel`]: `true` until its first part is drawn.
fn panel_flag() -> egui::Id {
    egui::Id::unique("ui-kit-panel-first-part")
}

/// The whole content of a page column as one card: its sections and its
/// action row are parts of it, separated by thin dividers (the page style
/// chosen by the user, 2026-12-17).
pub fn panel<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let id = panel_flag();
    let outer = ui.data(|d| d.get_temp::<bool>(id));
    ui.data_mut(|d| d.insert_temp(id, true));
    let r = card(ui, add);
    ui.data_mut(|d| match outer {
        Some(v) => {
            d.insert_temp(id, v);
        }
        None => d.remove::<bool>(id),
    });
    ui.add_space(10.0);
    r
}

/// Inside a [`panel`]: starts a new part, with a divider unless it is the
/// first. False outside a panel.
fn panel_part(ui: &mut egui::Ui) -> bool {
    let id = panel_flag();
    match ui.data(|d| d.get_temp::<bool>(id)) {
        None => false,
        Some(first) => {
            if first {
                ui.data_mut(|d| d.insert_temp(id, false));
            } else {
                ui.add_space(4.0);
                divider(ui);
                ui.add_space(4.0);
            }
            true
        }
    }
}

/// A titled part of a [`panel`]; outside a panel, a card of its own.
pub fn section<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if panel_part(ui) {
        if !title.is_empty() {
            section_title(ui, title);
        }
        return add(ui);
    }
    let r = card(ui, |ui| {
        if !title.is_empty() {
            section_title(ui, title);
        }
        add(ui)
    });
    ui.add_space(10.0);
    r
}

pub fn section_title(ui: &mut egui::Ui, title: &str) {
    let p = palette(ui);
    ui.label(
        RichText::new(title)
            .text_style(theme::subtitle_style())
            .color(p.text),
    );
    ui.add_space(6.0);
}

/// A name on the left and its control on the right, on one line.
pub fn with_label<R>(
    ui: &mut egui::Ui,
    label: &str,
    control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let color = palette(ui).text_secondary;
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 28.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            let out = control(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(label).color(color)).truncate());
            });
            out
        },
    )
    .inner
}

/// Settings line: title and optional description on the left, control on the right.
pub fn setting_row(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    let p = palette(ui);
    let width = ui.available_width();
    // The control is laid out first, from the right edge; the text takes
    // the space that is left and wraps, so the row never overflows.
    // Without a description the title is centred on the control: the row
    // is as tall as the tallest control (a segmented switch), so the
    // centring has a height to work with.
    let height = if description.is_empty() { 32.0 } else { 0.0 };
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        Layout::right_to_left(if description.is_empty() {
            Align::Center
        } else {
            Align::Min
        }),
        |ui| {
            ui.set_min_width(width);
            control(ui);
            ui.add_space(16.0);
            if description.is_empty() {
                // On the left, centred on the control.
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.label(RichText::new(title).color(p.text));
                });
            } else {
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).color(p.text));
                    ui.label(RichText::new(description).small().color(p.text_secondary));
                });
            }
        },
    );
    if !description.is_empty() {
        ui.add_space(8.0);
    }
}

/// Like [`setting_row`], for wider controls: the label column has a fixed
/// width, so the controls of consecutive rows start on the same line and
/// flow left to right.
/// Thin separator between rows inside a card.
pub fn divider(ui: &mut egui::Ui) {
    let p = palette(ui);
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, p.border);
    ui.add_space(6.0);
}

// --------------------------------------------------------------- panel content

/// Panel header: title and identifying tags.
pub fn header(ui: &mut egui::Ui, title: &str, chips: &[&str]) {
    // In a panel the header is its first part: a divider follows it.
    panel_part(ui);
    let p = palette(ui);
    ui.label(
        RichText::new(title)
            .font(theme::semibold(20.0))
            .color(p.text),
    );
    if !chips.is_empty() {
        ui.add_space(2.0);
        chip_row(ui, chips);
    }
    ui.add_space(12.0);
}

fn chip_row(ui: &mut egui::Ui, chips: &[&str]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for chip in chips {
            tag(ui, chip);
        }
    });
}

/// Header for a physical element of a device.
pub fn element_header(ui: &mut egui::Ui, element: &Element, extra: &[&str]) {
    let chips: Vec<&str> = std::iter::once(element.kind.label())
        .chain(extra.iter().copied())
        .filter(|c| *c != element.label())
        .collect();
    if element.kind == ElementKind::Key {
        // The enlarged preview right below already shows which key it is.
        panel_part(ui);
        chip_row(ui, &chips);
        ui.add_space(10.0);
        return;
    }
    header(ui, element.label(), &chips);
}

/// Small neutral label.
pub fn tag(ui: &mut egui::Ui, text: &str) {
    let p = palette(ui);
    Frame::new()
        .fill(p.raised)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().color(p.text_secondary));
        });
}

/// Label with a coloured status dot.
pub fn status_tag(ui: &mut egui::Ui, text: &str, color: Color32) {
    let p = palette(ui);
    Frame::new()
        .fill(p.raised)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                dot(ui, color);
                ui.label(RichText::new(text).small().color(p.text_secondary));
            });
        });
}

pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

/// "Label    value" line.
pub fn row(ui: &mut egui::Ui, label: &str, value: impl Into<RichText>) {
    let p = palette(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(p.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(value.into().color(p.text));
        });
    });
}

/// `text` in at most `max` characters, on one line.
pub fn shorten(text: &str, max: usize) -> String {
    let text = text.replace(['\n', '\r'], " ");
    if text.chars().count() <= max {
        return text;
    }
    let start: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", start.trim_end())
}

/// The mark of a button that does something else than out of the box.
pub fn changed_dot(painter: &Painter, at: Pos2, r: f32, accent: Color32) {
    painter.circle_filled(at, r + 1.0, Color32::WHITE);
    painter.circle_filled(at, r, accent);
}

/// How many buttons of a mouse were changed, with the mark they have on
/// the pictures: it tells what the mark means.
pub fn changed_row(ui: &mut egui::Ui, changed: usize) {
    let p = palette(ui);
    ui.horizontal(|ui| {
        let words = tr("Pulsanti modificati", "Changed buttons");
        ui.label(RichText::new(words).color(p.text_secondary));
        if changed > 0 {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            changed_dot(ui.painter(), rect.center(), 4.0, p.accent);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(changed.to_string()).color(p.text));
        });
    });
}

/// Middle of the x-height of a galley, from its top: the ink of its first
/// lowercase letter without ascender or descender (a, c, e, m, n, o…).
fn x_height_middle(galley: &egui::Galley) -> Option<f32> {
    galley
        .rows
        .iter()
        .flat_map(|row| row.row.glyphs.iter().map(move |g| (row.pos.y, g)))
        .find(|(_, g)| "acemnorsuvwxz".contains(g.chr))
        .map(|(row_y, g)| row_y + g.pos.y + g.uv_rect.offset.y + g.uv_rect.size.y / 2.0)
}

/// Explanatory caption.
/// A row of a library list (macros, profiles): name, a detail line and an
/// optional tag on the right; the selected row is tinted with a red bar.
pub fn list_row(
    ui: &mut egui::Ui,
    title: &str,
    detail: &str,
    tag: Option<&str>,
    selected: bool,
) -> Response {
    let p = palette(ui);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 46.0), Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        p.accent_soft
    } else if hovered {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    if selected {
        let bar = Rect::from_min_size(
            rect.left_top() + egui::vec2(0.0, 10.0),
            egui::vec2(3.0, rect.height() - 20.0),
        );
        ui.painter().rect_filled(bar, 1.5, p.accent);
    }
    let left = rect.left() + 12.0;
    let mut right = rect.right() - 10.0;
    if let Some(tag) = tag {
        let galley =
            ui.painter()
                .layout_no_wrap(tag.to_owned(), egui::FontId::proportional(11.0), p.accent);
        // Centre on the lowercase letters (x-height), not on the row box nor
        // on all the ink: ascenders (t, i dot) would pull the word down.
        let ink = galley.mesh_bounds;
        let middle_y = x_height_middle(&galley).unwrap_or(ink.center().y);
        let size = egui::vec2(ink.width() + 14.0, 18.0);
        let chip = Rect::from_min_size(
            // Vertically centred in the row.
            egui::pos2(right - size.x, rect.center().y - size.y / 2.0),
            size,
        );
        ui.painter()
            .rect_stroke(chip, 9.0, Stroke::new(1.0, p.accent), StrokeKind::Inside);
        let origin = egui::emath::GuiRounding::round_to_pixels(
            chip.center() - egui::pos2(ink.center().x, middle_y),
            ui.pixels_per_point(),
        );
        ui.painter().galley(origin.to_pos2(), galley, p.accent);
        right = chip.left() - 8.0;
    }
    let clip = Rect::from_min_max(rect.min, egui::pos2(right, rect.max.y));
    let painter = ui.painter().with_clip_rect(clip);
    painter.text(
        egui::pos2(left, rect.top() + 14.0),
        egui::Align2::LEFT_CENTER,
        title,
        crate::theme::semibold(14.0),
        p.text,
    );
    let detail_clip = Rect::from_min_max(rect.min, egui::pos2(rect.right() - 10.0, rect.max.y));
    ui.painter().with_clip_rect(detail_clip).text(
        egui::pos2(left, rect.top() + 32.0),
        egui::Align2::LEFT_CENTER,
        detail,
        egui::FontId::proportional(12.0),
        p.text_secondary,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// The selection of a navigation list on its way to an item: the
/// background glides, the accent bar moves like a drop of water, on a
/// spring: a little longer and thinner while it moves, a short bounce
/// when it arrives.
#[derive(Clone, Copy)]
struct Drop {
    /// Top of the row of the item it is going to.
    to: f32,
    /// Where the bar's row is (its top) and how fast it moves (points/s).
    pos: f32,
    vel: f32,
    /// The drop's own length, on a softer spring of its own: it stretches
    /// as it moves and wobbles when it stops.
    len: f32,
    len_vel: f32,
    /// Direction of the last move: the round head leads, the tail follows.
    dir: f32,
    /// The background, eased from where it was when the item changed.
    from_bg: f32,
    start: f64,
    last: f64,
}

/// Height of the accent bar at rest.
const BAR: f32 = 18.0;

/// Background and accent bar of the selected item of a navigation list,
/// whose row is `target`, painted into the `slot` reserved before the items
/// so it stays under their icons and labels. `id` keeps the motion between
/// frames: a new id starts in place.
pub fn nav_highlight(ui: &egui::Ui, slot: egui::layers::ShapeIdx, id: egui::Id, target: Rect) {
    let p = palette(ui);
    let ctx = ui.ctx();
    let now = ctx.input(|i| i.time);
    let animated = crate::theme::anim(1.0) > 0.0;
    let mut drop = ctx.data(|d| d.get_temp::<Drop>(id)).unwrap_or(Drop {
        to: target.top(),
        pos: target.top(),
        vel: 0.0,
        len: BAR,
        len_vel: 0.0,
        dir: 1.0,
        from_bg: target.top(),
        start: now,
        last: now,
    });
    let slide = f64::from(crate::theme::anim(0.30));
    let bg_at = |d: &Drop, now: f64| {
        let k = if slide <= 0.0 {
            1.0
        } else {
            ((now - d.start) / slide).clamp(0.0, 1.0) as f32
        };
        egui::lerp(d.from_bg..=d.to, ease_out_cubic(k))
    };
    if drop.to != target.top() {
        drop.from_bg = bg_at(&drop, now);
        drop.to = target.top();
        drop.start = now;
    }
    // A slightly underdamped spring for the place, a looser one for the
    // length, stepped in small slices.
    const STIFFNESS: f32 = 230.0;
    let damping = 2.0 * STIFFNESS.sqrt() * 0.9;
    const LEN_STIFFNESS: f32 = 380.0;
    let len_damping = 2.0 * LEN_STIFFNESS.sqrt() * 0.6;
    let mut dt = (now - drop.last).clamp(0.0, 0.1) as f32;
    drop.last = now;
    if animated {
        while dt > 0.0 {
            let h = dt.min(1.0 / 240.0);
            let accel = STIFFNESS * (drop.to - drop.pos) - damping * drop.vel;
            drop.vel += accel * h;
            drop.pos += drop.vel * h;
            let stretch = BAR + (drop.vel.abs() * 0.028).min(24.0);
            let len_accel = LEN_STIFFNESS * (stretch - drop.len) - len_damping * drop.len_vel;
            drop.len_vel += len_accel * h;
            drop.len += drop.len_vel * h;
            dt -= h;
        }
    }
    if drop.vel.abs() > 30.0 {
        drop.dir = drop.vel.signum();
    }
    let settled = (drop.to - drop.pos).abs() < 0.2
        && drop.vel.abs() < 2.0
        && (drop.len - BAR).abs() < 0.15
        && drop.len_vel.abs() < 2.0;
    if settled || !animated {
        drop.pos = drop.to;
        drop.vel = 0.0;
        drop.len = BAR;
        drop.len_vel = 0.0;
    }
    ctx.data_mut(|d| d.insert_temp(id, drop));
    let bg = bg_at(&drop, now);
    if !settled || bg != drop.to {
        ctx.request_repaint();
    }

    // The drop: a round head in front, a tail that tapers behind it while
    // it is stretched, wider when it is squashed (the same amount of
    // accent).
    let len = drop.len.max(8.0);
    let head_w = (3.0 * (BAR / len).sqrt()).clamp(1.8, 4.6);
    let taper = ((len - BAR) / 14.0).clamp(0.0, 1.0) * 0.7;
    let tail_w = head_w * (1.0 - taper);
    let centre = drop.pos + target.height() / 2.0;
    let head = centre + drop.dir * BAR / 2.0;
    let tail = head - drop.dir * len;
    let drop_shape = drop_outline(target.left() + 1.5, tail, head, tail_w, head_w, p.accent);
    let rect = Rect::from_min_size(Pos2::new(target.left(), bg), target.size());
    ui.painter().set(
        slot,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(rect, 8.0, p.raised),
            drop_shape,
        ]),
    );
}

/// A drop along the vertical line `x`, from its tail end to its head end
/// (either way up), `tail_w` and `head_w` wide there, round at both ends.
fn drop_outline(
    x: f32,
    tail: f32,
    head: f32,
    tail_w: f32,
    head_w: f32,
    color: Color32,
) -> egui::Shape {
    use std::f32::consts::PI;
    let dir = if head >= tail { 1.0 } else { -1.0 };
    let (rt, rh) = (tail_w / 2.0, head_w / 2.0);
    // The straight part, between the two round ends.
    let a = tail + dir * rt;
    let b = head - dir * rh;
    let width_at = |u: f32| tail_w + (head_w - tail_w) * u.powf(0.6);
    const SIDE: usize = 8;
    const ARC: usize = 6;
    let mut right = Vec::with_capacity(SIDE + 1);
    for k in 0..=SIDE {
        let u = k as f32 / SIDE as f32;
        right.push((egui::lerp(a..=b, u), width_at(u) / 2.0));
    }
    let mut points = Vec::with_capacity(2 * (SIDE + ARC) + 4);
    for &(y, half) in &right {
        points.push(Pos2::new(x + half, y));
    }
    // Round head: from the right side over the front to the left side.
    for k in 1..ARC {
        let t = k as f32 / ARC as f32 * PI;
        points.push(Pos2::new(x + rh * t.cos(), b + dir * rh * t.sin()));
    }
    for &(y, half) in right.iter().rev() {
        points.push(Pos2::new(x - half, y));
    }
    // Round tail.
    for k in 1..ARC {
        let t = k as f32 / ARC as f32 * PI;
        points.push(Pos2::new(x - rt * t.cos(), a - dir * rt * t.sin()));
    }
    // Clockwise or not, egui wants the points of a convex polygon in order.
    egui::Shape::convex_polygon(points, color, egui::Stroke::NONE)
}

pub fn note(ui: &mut egui::Ui, text: &str) {
    let p = palette(ui);
    ui.label(RichText::new(text).small().color(p.text_muted));
}

/// A function the current connection does not offer: drawn as usual but
/// greyed out and not clickable, with the reason on one line above it.
/// With `reason` = `None` the content is drawn as it is.
pub fn unavailable<R>(
    ui: &mut egui::Ui,
    reason: Option<&str>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let Some(reason) = reason else {
        return add(ui);
    };
    note(ui, reason);
    unavailable_area(ui, add)
}

/// The greyed-out, unclickable part of [`unavailable`], without the note.
pub fn unavailable_area<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let inner = ui.scope(|ui| {
        ui.disable();
        add(ui)
    });
    // Disabled widgets take no click but still set the hand on hover:
    // the plain arrow says there is nothing to click.
    if inner.response.contains_pointer() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
    }
    inner.inner
}

// --------------------------------------------------------------- controls

/// The one accented button of a view.
pub fn primary_button(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    let p = palette(ui);
    egui::Button::new(
        RichText::new(text.to_owned())
            .font(theme::semibold(14.0))
            .color(p.on_accent),
    )
    .fill(p.accent)
    .stroke(Stroke::NONE)
}

/// The content of a page that a small window cannot show whole.
pub fn page_scroll<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt("page")
        .auto_shrink([false, false])
        .show(ui, add)
        .inner
}

/// Confirmation popup over a dimmed window, in the card style: title, one
/// line, "Annulla" and a red action button. `Some(true)` when confirmed,
/// `Some(false)` when cancelled (button, Esc or a click outside), `None`
/// while it waits.
pub fn confirm_dialog(
    ui: &egui::Ui,
    id: &str,
    title: &str,
    message: &str,
    action: &str,
) -> Option<bool> {
    let p = palette(ui);
    let mut answer = None;
    let modal = egui::Modal::new(egui::Id::unique(("confirm-dialog", id)))
        .backdrop_color(Color32::from_black_alpha(150))
        .frame(
            Frame::new()
                .fill(p.surface)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(20)),
        )
        .show(ui.ctx(), |ui| {
            ui.set_width(320.0);
            ui.label(
                RichText::new(title)
                    .font(theme::semibold(16.0))
                    .color(p.text),
            );
            ui.add_space(6.0);
            ui.label(RichText::new(message).color(p.text_secondary));
            ui.add_space(18.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(primary_button(ui, action).min_size(egui::vec2(96.0, 32.0)))
                    .clicked()
                {
                    answer = Some(true);
                }
                if ui
                    .add(
                        egui::Button::new(tr("Annulla", "Cancel")).min_size(egui::vec2(96.0, 32.0)),
                    )
                    .clicked()
                {
                    answer = Some(false);
                }
            });
        });
    if answer.is_none() && modal.should_close() {
        answer = Some(false);
    }
    answer
}

/// The main action of a panel (Avvia, Invia…), on its right: compact,
/// sized to its text with a minimum width, never stretched.
pub fn primary_action(ui: &mut egui::Ui, enabled: bool, text: &str) -> Response {
    action_bar(ui, None, (text, enabled)).1
}

/// The action row at the foot of a panel, right under its last card and
/// without a card of its own: the secondary action (Annulla, Ripristina…)
/// on the left, the main one in red on the right; same height, short text.
/// Returns the secondary and the main button.
pub fn action_bar(
    ui: &mut egui::Ui,
    secondary: Option<(&str, bool)>,
    primary: (&str, bool),
) -> (Option<Response>, Response) {
    action_bar_with(ui, None, secondary, primary)
}

// ------------------------------------------------------------- auto apply

/// Changes go to the device on their own: this long after the last click
/// or key press in the page, with no button held (a slider or a colour
/// being dragged sends once, when let go).
const AUTO_APPLY_DELAY: f64 = 0.45;
/// An edit older than this is not applied any more (a page opened later
/// with changes left over does not write by itself).
const AUTO_APPLY_WINDOW: f64 = 60.0;

fn edit_id() -> egui::Id {
    egui::Id::unique("auto-apply-edit")
}

fn applied_id() -> egui::Id {
    egui::Id::unique("auto-apply-done")
}

/// Records the user's clicks and key presses inside the page area `ui`
/// (not the navigation): what [`auto_apply`] waits for. Call once per frame
/// before the page is drawn.
pub fn note_edits(ui: &egui::Ui) {
    let area = ui.max_rect();
    let edited = ui.input(|i| {
        i.events.iter().any(|e| match e {
            egui::Event::PointerButton {
                pos,
                pressed: false,
                ..
            } => area.contains(*pos),
            egui::Event::Key { pressed: true, .. } | egui::Event::Text(_) => true,
            _ => false,
        })
    });
    if edited {
        let now = ui.input(|i| i.time);
        ui.ctx().data_mut(|d| d.insert_temp(edit_id(), now));
    }
}

/// True once, when the page's changes should go to the device: there are
/// some (`pending`), they can be sent (`ready`), and the user's last edit
/// has settled. A write that fails is tried again on the next edit.
pub fn auto_apply(ui: &egui::Ui, pending: bool, ready: bool) -> bool {
    let ctx = ui.ctx();
    let Some(edit) = ctx.data(|d| d.get_temp::<f64>(edit_id())) else {
        return false;
    };
    let done = ctx.data(|d| d.get_temp::<f64>(applied_id()));
    if !pending || done.is_some_and(|t| t >= edit) {
        return false;
    }
    let (now, held) = ui.input(|i| (i.time, i.pointer.any_down()));
    if now - edit > AUTO_APPLY_WINDOW {
        return false;
    }
    let wait = AUTO_APPLY_DELAY - (now - edit);
    if !ready || held || wait > 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.05)));
        return false;
    }
    ctx.data_mut(|d| d.insert_temp(applied_id(), edit));
    true
}

/// The action row without a main button (changes apply on their own): the
/// status on the left, `secondary` on the right. Nothing when both are
/// empty.
pub fn auto_bar(
    ui: &mut egui::Ui,
    status: Option<&str>,
    secondary: Option<(&str, bool)>,
) -> Option<Response> {
    if status.is_none() && secondary.is_none() {
        return None;
    }
    bar(ui, status, secondary, None).0
}

/// [`action_bar`] with a short status on the left of the row ("Modifiche
/// non applicate."). In a [`panel`] the row is its last part, after a
/// divider; the buttons sit together on the right, the main one last.
pub fn action_bar_with(
    ui: &mut egui::Ui,
    status: Option<&str>,
    secondary: Option<(&str, bool)>,
    primary: (&str, bool),
) -> (Option<Response>, Response) {
    let (second, main) = bar(ui, status, secondary, Some(primary));
    (second, main.expect("main button drawn"))
}

fn bar(
    ui: &mut egui::Ui,
    status: Option<&str>,
    secondary: Option<(&str, bool)>,
    primary: Option<(&str, bool)>,
) -> (Option<Response>, Option<Response>) {
    panel_part(ui);
    let font = theme::semibold(14.0);
    let width_of = |ui: &egui::Ui, t: &str| {
        let w = ui
            .painter()
            .layout_no_wrap(t.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x;
        (w + 36.0).max(120.0)
    };
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::hover());
    let place = |ui: &mut egui::Ui, rect: Rect, button: egui::Button<'static>, on: bool| {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(
            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
        ));
        child.add_enabled(on, button)
    };
    let mut left_of_buttons = row.right() + 8.0;
    let main = primary.map(|(text, enabled)| {
        let w = width_of(ui, text);
        let rect = Rect::from_min_size(egui::pos2(row.right() - w, row.top()), egui::vec2(w, 32.0));
        left_of_buttons = rect.left();
        let main = primary_button(ui, text);
        place(ui, rect, main, enabled)
    });
    let second = secondary.map(|(t, on)| {
        let w = width_of(ui, t);
        let r = Rect::from_min_size(
            egui::pos2(left_of_buttons - 8.0 - w, row.top()),
            egui::vec2(w, row.height()),
        );
        left_of_buttons = r.left();
        place(ui, r, egui::Button::new(t.to_owned()), on)
    });
    if let Some(status) = status {
        let p = palette(ui);
        let clip = Rect::from_min_max(row.min, egui::pos2(left_of_buttons - 12.0, row.max.y));
        ui.painter().with_clip_rect(clip).text(
            egui::pos2(row.left(), row.center().y),
            egui::Align2::LEFT_CENTER,
            status,
            egui::FontId::proportional(13.0),
            p.text_muted,
        );
    }
    (second, main)
}

/// Drop-down menu of mutually exclusive options; true when the choice changed.
pub fn dropdown<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let before = *value;
    let current = options
        .iter()
        .find(|(option, _)| *option == *value)
        .map_or("", |(_, label)| *label);
    egui::ComboBox::from_id_salt(id)
        .height(420.0)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (option, label) in options {
                if combo_item(ui, *value == *option, label).clicked() {
                    *value = *option;
                }
            }
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    *value != before
}

/// One option of a drop-down list: the hand on hover, and the chosen one
/// brought into view when the list opens (the list keeps its scroll
/// between openings, so it could open on other options).
pub fn combo_item(ui: &mut egui::Ui, selected: bool, label: &str) -> Response {
    let response = ui
        .selectable_label(selected, label)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if selected {
        let key = ui.scope_id().with("combo-open");
        let frame = ui.ctx().cumulative_frame_nr();
        let shown_before = ui.ctx().data(|d| d.get_temp::<u64>(key));
        if shown_before.is_none_or(|f| f + 1 < frame) {
            response.scroll_to_me(Some(Align::Center));
        }
        ui.ctx().data_mut(|d| d.insert_temp(key, frame));
    }
    response
}

/// Compact segmented control (mutually exclusive options).
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    let p = palette(ui);
    Frame::new()
        .fill(p.raised)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.spacing_mut().button_padding = egui::vec2(12.0, 3.0);
                // In a right-to-left parent the row is laid out from the
                // right: reverse it so the options still read in order.
                let reversed = ui.layout().prefer_right_to_left();
                let ordered: Vec<_> = if reversed {
                    options.iter().rev().collect()
                } else {
                    options.iter().collect()
                };
                for (option, label) in ordered {
                    let selected = *value == *option;
                    let text = RichText::new(*label).color(if selected {
                        p.text
                    } else {
                        p.text_secondary
                    });
                    let button = egui::Button::new(text)
                        .fill(if selected {
                            p.surface
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if selected {
                            Stroke::new(1.0, p.border)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(6));
                    if ui.add(button).clicked() {
                        *value = *option;
                    }
                }
            });
        });
}

/// Larger segmented switch centred on a point, with a sliding pill under
/// the selected option. Used for the page-level choice under the device
/// photo (layer, lighting mode). Returns the switch's rect.
pub fn pill_switch<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: &str,
    centre: Pos2,
    value: &mut T,
    options: &[(T, &str)],
    unavailable: &[(T, &str)],
) -> Rect {
    const PAD: Vec2 = Vec2::new(18.0, 7.0);
    const INSET: f32 = 3.0;
    let p = palette(ui);
    let font = egui::FontId::proportional(13.5);
    let galleys: Vec<_> = options
        .iter()
        .map(|(_, label)| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), p.text)
        })
        .collect();
    let Some(first) = galleys.first() else {
        return Rect::from_center_size(centre, Vec2::ZERO);
    };
    let segment = Vec2::new(
        galleys.iter().map(|g| g.size().x).fold(0.0, f32::max) + PAD.x * 2.0,
        first.size().y + PAD.y * 2.0,
    );
    let n = options.len() as f32;
    let outer = Rect::from_center_size(
        centre,
        Vec2::new(segment.x * n + INSET * 2.0, segment.y + INSET * 2.0),
    );
    let painter = ui.painter();
    painter.rect(
        outer,
        CornerRadius::same((outer.height() / 2.0) as u8),
        p.surface,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );

    let selected = options.iter().position(|(o, _)| o == value).unwrap_or(0);
    let x = ui.ctx().animate_value_with_time(
        egui::Id::unique((id, "pill-switch")),
        selected as f32,
        crate::theme::anim(0.16),
    );
    let pill = Rect::from_min_size(outer.min + Vec2::new(INSET + x * segment.x, INSET), segment);
    painter.rect(
        pill,
        CornerRadius::same((segment.y / 2.0) as u8),
        p.accent_soft,
        Stroke::new(1.0, p.accent.gamma_multiply(0.55)),
        StrokeKind::Inside,
    );

    for (i, ((option, _), galley)) in options.iter().zip(galleys).enumerate() {
        let rect = Rect::from_min_size(
            outer.min + Vec2::new(INSET + i as f32 * segment.x, INSET),
            segment,
        );
        // An option the connection does not offer: greyed out, no hand,
        // the reason on hover.
        let off = unavailable
            .iter()
            .find(|(o, _)| o == option)
            .map(|(_, r)| *r);
        let response = ui.interact(
            rect,
            egui::Id::unique((id, "pill-switch", i)),
            if off.is_some() {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        if let Some(reason) = off {
            response.on_hover_text(reason);
            ui.painter().galley_with_override_text_color(
                rect.center() - galley.size() / 2.0,
                galley,
                p.text_muted.gamma_multiply(0.45),
            );
            continue;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            *value = *option;
        }
        let color = if *option == *value {
            p.text
        } else if response.hovered() {
            p.text_secondary
        } else {
            p.text_muted
        };
        ui.painter().galley_with_override_text_color(
            rect.center() - galley.size() / 2.0,
            galley,
            color,
        );
    }
    outer
}

/// On/off switch with a short slide animation.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> Response {
    let p = palette(ui);
    let size = egui::vec2(36.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *on, ""));
    if ui.is_rect_visible(rect) {
        let t = ui
            .ctx()
            .animate_bool_with_time(response.id, *on, crate::theme::anim(0.12));
        let off_bg = if response.hovered() {
            p.hover
        } else {
            p.raised
        };
        let bg = lerp_color(off_bg, p.accent, t);
        let radius = rect.height() / 2.0;
        ui.painter().rect(
            rect,
            radius,
            bg,
            Stroke::new(1.0, if t < 0.5 { p.border } else { bg }),
            StrokeKind::Inside,
        );
        let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
        let knob = if t > 0.5 {
            p.on_accent
        } else {
            p.text_secondary
        };
        ui.painter()
            .circle_filled(Pos2::new(x, rect.center().y), radius - 4.0, knob);
    }
    response
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

// --------------------------------------------------------------- navigation

/// Sidebar entry: icon and label; the selected one gets a soft fill and an accent bar.
pub fn nav_item(ui: &mut egui::Ui, icon: Icon, label: &str, selected: bool) -> Response {
    let p = palette(ui);
    let size = egui::vec2(ui.available_width(), 38.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id, response.hovered(), crate::theme::anim(0.12));
    // The selection background is drawn by the caller with
    // [`nav_highlight`], so it can slide from one item to the next; here only
    // the colours fade.
    let sel = ui.ctx().animate_bool_with_time(
        response.id.with("selected"),
        selected,
        crate::theme::anim(0.22),
    );
    let painter = ui.painter();
    let hover_bg = hover * (1.0 - sel);
    if hover_bg > 0.0 {
        painter.rect_filled(rect, 8.0, p.raised.gamma_multiply(hover_bg * 0.7));
    }
    let fg = lerp_color(lerp_color(p.text_secondary, p.text, hover), p.text, sel);
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Vec2::splat(18.0),
    );
    paint_icon(painter, icon_rect, icon, lerp_color(fg, p.accent, sel));
    painter.text(
        Pos2::new(rect.left() + 46.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        if selected {
            theme::semibold(14.0)
        } else {
            egui::FontId::proportional(14.0)
        },
        fg,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

// --------------------------------------------------------------- icons

/// Line icons drawn with one stroke weight, so they share one visual language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Device home (2×2 tiles).
    Devices,
    Keyboard,
    /// A mouse seen from above.
    Mouse,
    /// Pointer settings: a crosshair.
    Pointer,
    /// Colour of the device: a painter's palette.
    Palette,
    /// Macro library: a sequence of steps and a play mark.
    Macro,
    /// Profiles: two stacked cards.
    Profiles,
    Light,
    Sliders,
    ChevronUp,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ArrowLeft,
    ArrowUp,
    ArrowDown,
    ArrowRight,
    Plus,
    Minus,
    /// Fit the whole picture in the view.
    Fit,
    Undo,
    Redo,
    Trash,
    FlipHorizontal,
    FlipVertical,
    Grid,
    Pencil,
    Eraser,
    Bucket,
    Picker,
    /// Appearance: a half-filled circle.
    Contrast,
    Bell,
    /// Diagnostics: a pulse line.
    Pulse,
    Info,
    /// Updates: an arrow down onto a line.
    Download,
    /// Plugins: a plug.
    Plug,
}

/// Draws `icon` inside `rect` (designed on an 18×18 grid).
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width() / 18.0;
    let at = |x: f32, y: f32| rect.min + Vec2::new(x * s, y * s);
    let stroke = Stroke::new(1.5 * s.max(1.0), color);
    match icon {
        Icon::Devices => {
            for (x, y) in [(2.0, 2.0), (10.0, 2.0), (2.0, 10.0), (10.0, 10.0)] {
                painter.rect_stroke(
                    Rect::from_min_max(at(x, y), at(x + 6.0, y + 6.0)),
                    1.6 * s,
                    stroke,
                    StrokeKind::Middle,
                );
            }
        }
        Icon::ChevronUp => {
            painter.line_segment([at(4.0, 11.0), at(9.0, 6.0)], stroke);
            painter.line_segment([at(9.0, 6.0), at(14.0, 11.0)], stroke);
        }
        Icon::ChevronDown => {
            painter.line_segment([at(4.0, 7.0), at(9.0, 12.0)], stroke);
            painter.line_segment([at(9.0, 12.0), at(14.0, 7.0)], stroke);
        }
        Icon::ChevronLeft => {
            painter.line_segment([at(11.0, 4.0), at(6.0, 9.0)], stroke);
            painter.line_segment([at(6.0, 9.0), at(11.0, 14.0)], stroke);
        }
        Icon::ChevronRight => {
            painter.line_segment([at(7.0, 4.0), at(12.0, 9.0)], stroke);
            painter.line_segment([at(12.0, 9.0), at(7.0, 14.0)], stroke);
        }
        Icon::Keyboard => {
            painter.rect_stroke(
                Rect::from_min_max(at(1.5, 4.0), at(16.5, 14.0)),
                2.0 * s,
                stroke,
                StrokeKind::Middle,
            );
            for y in [7.0, 9.8] {
                for x in [4.5, 7.5, 10.5, 13.5] {
                    painter.circle_filled(at(x, y), 0.9 * s, color);
                }
            }
            painter.line_segment([at(6.0, 12.0), at(12.0, 12.0)], stroke);
        }
        Icon::Mouse => {
            painter.rect_stroke(
                Rect::from_min_max(at(4.5, 1.8), at(13.5, 16.2)),
                4.5 * s,
                stroke,
                StrokeKind::Middle,
            );
            painter.line_segment([at(9.0, 1.8), at(9.0, 7.0)], stroke);
            painter.line_segment([at(4.5, 7.0), at(13.5, 7.0)], stroke);
        }
        Icon::Palette => {
            // Solid palette with paint holes and a brush across it: a mask
            // drawn once per size (egui shapes have no holes), tinted here.
            let ctx = painter.ctx();
            let px = (rect.width() * ctx.pixels_per_point()).round().max(8.0) as usize;
            let texture = palette_mask(ctx, px);
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                color,
            );
        }
        Icon::Pointer => {
            let c = at(9.0, 9.0);
            painter.circle_stroke(c, 5.2 * s, stroke);
            painter.circle_filled(c, 1.2 * s, color);
            for (a, b) in [
                ((9.0, 1.2), (9.0, 4.6)),
                ((9.0, 13.4), (9.0, 16.8)),
                ((1.2, 9.0), (4.6, 9.0)),
                ((13.4, 9.0), (16.8, 9.0)),
            ] {
                painter.line_segment([at(a.0, a.1), at(b.0, b.1)], stroke);
            }
        }
        Icon::Light => {
            let c = at(9.0, 9.0);
            painter.circle_stroke(c, 3.2 * s, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = Vec2::new(a.cos(), a.sin());
                painter.line_segment([c + d * 5.6 * s, c + d * 7.4 * s], stroke);
            }
        }
        Icon::Contrast => {
            let c = at(9.0, 9.0);
            let r = 6.8 * s;
            painter.circle_stroke(c, r, stroke);
            let half: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 16.0;
                    c + Vec2::new(a.cos(), a.sin()) * r
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(half, color, Stroke::NONE));
        }
        Icon::Bell => {
            let body: Vec<Pos2> = [
                (3.5, 13.0),
                (5.0, 11.0),
                (5.0, 7.5),
                (6.2, 4.6),
                (9.0, 3.3),
                (11.8, 4.6),
                (13.0, 7.5),
                (13.0, 11.0),
                (14.5, 13.0),
            ]
            .iter()
            .map(|&(x, y)| at(x, y))
            .collect();
            painter.add(egui::Shape::closed_line(body, stroke));
            painter.line_segment([at(9.0, 1.6), at(9.0, 3.3)], stroke);
            painter.line_segment([at(7.3, 15.4), at(10.7, 15.4)], stroke);
        }
        Icon::Pulse => {
            painter.add(egui::Shape::line(
                vec![
                    at(1.5, 9.5),
                    at(5.0, 9.5),
                    at(7.0, 4.0),
                    at(10.5, 14.5),
                    at(12.5, 9.5),
                    at(16.5, 9.5),
                ],
                stroke,
            ));
        }
        Icon::Info => {
            let c = at(9.0, 9.0);
            painter.circle_stroke(c, 7.0 * s, stroke);
            painter.line_segment([at(9.0, 8.0), at(9.0, 12.8)], stroke);
            painter.circle_filled(at(9.0, 5.4), 1.0 * s, color);
        }
        Icon::Plug => {
            painter.line_segment([at(6.0, 1.8), at(6.0, 5.5)], stroke);
            painter.line_segment([at(12.0, 1.8), at(12.0, 5.5)], stroke);
            let body = vec![
                at(3.5, 5.5),
                at(14.5, 5.5),
                at(14.5, 8.0),
                at(11.5, 11.8),
                at(6.5, 11.8),
                at(3.5, 8.0),
            ];
            painter.add(egui::Shape::closed_line(body, stroke));
            painter.line_segment([at(9.0, 11.8), at(9.0, 16.2)], stroke);
        }
        Icon::Download => {
            painter.line_segment([at(9.0, 2.5), at(9.0, 11.5)], stroke);
            painter.add(egui::Shape::line(
                vec![at(5.0, 7.8), at(9.0, 11.8), at(13.0, 7.8)],
                stroke,
            ));
            painter.line_segment([at(3.0, 15.5), at(15.0, 15.5)], stroke);
        }
        Icon::Sliders => {
            for (y, knob) in [(4.5, 11.5), (9.0, 6.0), (13.5, 12.5)] {
                painter.line_segment([at(2.0, y), at(16.0, y)], stroke);
                painter.circle_filled(at(knob, y), 2.4 * s, color);
            }
        }
        Icon::Macro => {
            for y in [5.0, 9.0, 13.0] {
                painter.line_segment([at(2.0, y), at(8.5, y)], stroke);
            }
            painter.add(egui::Shape::closed_line(
                vec![at(11.0, 4.5), at(16.5, 9.0), at(11.0, 13.5)],
                stroke,
            ));
        }
        Icon::Profiles => {
            painter.rect_stroke(
                Rect::from_min_max(at(1.5, 6.0), at(12.5, 16.0)),
                2.0 * s,
                stroke,
                StrokeKind::Middle,
            );
            painter.add(egui::Shape::line(
                vec![at(5.0, 3.5), at(15.0, 3.5), at(16.5, 5.0), at(16.5, 12.5)],
                stroke,
            ));
        }
        Icon::ArrowLeft | Icon::ArrowUp | Icon::ArrowDown | Icon::ArrowRight => {
            // Drawn pointing right, then rotated around the centre.
            let rotate = |x: f32, y: f32| {
                let (dx, dy) = (x - 9.0, y - 9.0);
                let (dx, dy) = match icon {
                    Icon::ArrowLeft => (-dx, -dy),
                    Icon::ArrowUp => (dy, -dx),
                    Icon::ArrowDown => (-dy, dx),
                    _ => (dx, dy),
                };
                at(9.0 + dx, 9.0 + dy)
            };
            painter.line_segment([rotate(3.5, 9.0), rotate(14.5, 9.0)], stroke);
            painter.line_segment([rotate(10.0, 4.5), rotate(14.5, 9.0)], stroke);
            painter.line_segment([rotate(14.5, 9.0), rotate(10.0, 13.5)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([at(3.5, 9.0), at(14.5, 9.0)], stroke);
            painter.line_segment([at(9.0, 3.5), at(9.0, 14.5)], stroke);
        }
        Icon::Minus => {
            painter.line_segment([at(3.5, 9.0), at(14.5, 9.0)], stroke);
        }
        Icon::Fit => {
            for (x, y, dx, dy) in [
                (2.5, 2.5, 1.0, 1.0),
                (15.5, 2.5, -1.0, 1.0),
                (2.5, 15.5, 1.0, -1.0),
                (15.5, 15.5, -1.0, -1.0),
            ] {
                painter.line_segment([at(x, y), at(x + 4.5 * dx, y)], stroke);
                painter.line_segment([at(x, y), at(x, y + 4.5 * dy)], stroke);
            }
        }
        Icon::Undo | Icon::Redo => {
            // Arrow to the left at the top, curving down on the right.
            let mirror = |x: f32, y: f32| {
                if icon == Icon::Redo {
                    at(18.0 - x, y)
                } else {
                    at(x, y)
                }
            };
            let mut points = vec![mirror(3.5, 6.0)];
            for i in 0..=12 {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.0;
                points.push(mirror(10.5 + 4.5 * a.cos(), 10.5 + 4.5 * a.sin()));
            }
            points.push(mirror(6.5, 15.0));
            painter.add(egui::Shape::line(points, stroke));
            painter.line_segment([mirror(6.5, 3.0), mirror(3.5, 6.0)], stroke);
            painter.line_segment([mirror(3.5, 6.0), mirror(6.5, 9.0)], stroke);
        }
        Icon::Trash => {
            painter.line_segment([at(2.5, 5.0), at(15.5, 5.0)], stroke);
            painter.add(egui::Shape::line(
                vec![at(6.5, 5.0), at(6.5, 2.5), at(11.5, 2.5), at(11.5, 5.0)],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![at(4.0, 5.0), at(5.0, 15.5), at(13.0, 15.5), at(14.0, 5.0)],
                stroke,
            ));
            painter.line_segment([at(7.5, 8.0), at(7.8, 13.0)], stroke);
            painter.line_segment([at(10.5, 8.0), at(10.2, 13.0)], stroke);
        }
        Icon::FlipHorizontal | Icon::FlipVertical => {
            // Two mirrored triangles across a dashed axis.
            let swap = |x: f32, y: f32| {
                if icon == Icon::FlipVertical {
                    at(y, x)
                } else {
                    at(x, y)
                }
            };
            for (a, b) in [(1.5, 3.5), (5.5, 7.5), (10.5, 12.5), (14.5, 16.5)] {
                painter.line_segment([swap(9.0, a), swap(9.0, b)], stroke);
            }
            painter.add(egui::Shape::closed_line(
                vec![swap(6.5, 4.5), swap(6.5, 13.5), swap(1.5, 13.5)],
                stroke,
            ));
            painter.add(egui::Shape::convex_polygon(
                vec![swap(11.5, 4.5), swap(16.5, 13.5), swap(11.5, 13.5)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Grid => {
            painter.rect_stroke(
                Rect::from_min_max(at(2.0, 2.0), at(16.0, 16.0)),
                1.5 * s,
                stroke,
                StrokeKind::Middle,
            );
            for v in [6.67, 11.33] {
                painter.line_segment([at(v, 2.0), at(v, 16.0)], stroke);
                painter.line_segment([at(2.0, v), at(16.0, v)], stroke);
            }
        }
        Icon::Pencil => {
            // Tip at the bottom left (2.5, 15.5): the hotspot of the cursor.
            painter.add(egui::Shape::closed_line(
                vec![
                    at(12.5, 2.5),
                    at(15.5, 5.5),
                    at(6.0, 15.0),
                    at(2.5, 15.5),
                    at(3.0, 12.0),
                ],
                stroke,
            ));
            painter.line_segment([at(10.5, 4.5), at(13.5, 7.5)], stroke);
            painter.line_segment([at(3.0, 12.0), at(6.0, 15.0)], stroke);
        }
        Icon::Eraser => {
            painter.add(egui::Shape::closed_line(
                vec![at(10.0, 2.5), at(15.5, 8.0), at(8.5, 15.0), at(3.0, 9.5)],
                stroke,
            ));
            painter.add(egui::Shape::convex_polygon(
                vec![
                    at(6.25, 6.25),
                    at(11.75, 11.75),
                    at(8.5, 15.0),
                    at(3.0, 9.5),
                ],
                color,
                Stroke::NONE,
            ));
            painter.line_segment([at(8.5, 15.5), at(16.0, 15.5)], stroke);
        }
        Icon::Bucket => {
            // A tipped bucket pouring a drop at the bottom right (15, 14.5).
            painter.add(egui::Shape::closed_line(
                vec![at(2.5, 8.5), at(8.5, 2.5), at(14.0, 8.0), at(8.0, 14.0)],
                stroke,
            ));
            painter.add(egui::Shape::convex_polygon(
                vec![at(2.5, 8.5), at(14.0, 8.0), at(8.0, 14.0)],
                color,
                Stroke::NONE,
            ));
            painter.line_segment([at(8.5, 2.5), at(6.0, 0.8)], stroke);
            painter.circle_filled(at(15.0, 13.5), 1.8 * s, color);
            painter.add(egui::Shape::convex_polygon(
                vec![at(15.0, 10.0), at(16.6, 13.0), at(13.4, 13.0)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Picker => {
            // Eyedropper, tip at the bottom left (2.5, 15.5).
            painter.circle_filled(at(13.8, 4.2), 2.6 * s, color);
            painter.line_segment([at(9.8, 4.6), at(13.4, 8.2)], stroke);
            painter.add(egui::Shape::closed_line(
                vec![at(10.8, 5.8), at(12.2, 7.2), at(5.0, 14.4), at(3.6, 13.0)],
                stroke,
            ));
            painter.line_segment([at(3.6, 14.4), at(2.5, 15.5)], stroke);
        }
    }
}

/// Square button showing one icon, with a tooltip. `selected` gives it the
/// accent tint (active tool, switch on).
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
    selected: bool,
) -> Response {
    let p = palette(ui);
    let enabled = enabled && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(34.0, 30.0), sense);
    let hovered = enabled && response.hovered();
    let fill = if selected {
        p.accent_soft
    } else if hovered {
        p.hover
    } else {
        p.raised
    };
    let stroke = if selected {
        Stroke::new(1.0, p.accent.gamma_multiply(0.55))
    } else {
        Stroke::NONE
    };
    ui.painter()
        .rect(rect, 7.0, fill, stroke, StrokeKind::Inside);
    let color = if !enabled {
        p.text_muted.gamma_multiply(0.6)
    } else if selected || hovered {
        p.text
    } else {
        p.text_secondary
    };
    paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(18.0)),
        icon,
        color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.on_hover_text(tooltip)
}

/// Mutually exclusive choice shown as icon buttons (tools, directions).
pub fn icon_choice<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    options: &[(T, Icon, &str)],
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (option, icon, tooltip) in options {
            if icon_button(ui, *icon, tooltip, true, *value == *option).clicked() {
                *value = *option;
            }
        }
    });
}

/// An icon readable on any background: dark outline, light fill. Used for
/// the editor's tool cursors.
pub fn paint_icon_outlined(painter: &Painter, rect: Rect, icon: Icon) {
    for d in [
        Vec2::new(-1.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(0.0, -1.0),
        Vec2::new(0.0, 1.0),
    ] {
        paint_icon(painter, rect.translate(d), icon, Color32::BLACK);
    }
    paint_icon(painter, rect, icon, Color32::WHITE);
}

/// Runs `add` in `ui`'s area moved by `offset`, clipped to the area: the
/// content slides in from outside while the area itself stays put.
pub fn slid<R>(ui: &mut egui::Ui, offset: egui::Vec2, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let rect = ui.max_rect();
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.translate(offset))
            .layout(*ui.layout()),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let out = add(&mut child);
    ui.allocate_rect(rect, egui::Sense::hover());
    out
}

/// Fast start, gentle stop.
pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// An egui slider whose filled part is the accent colour. egui fills it
/// with the text-selection colour, which in this theme is a faint
/// translucent red meant for highlighted text.
pub fn slider(ui: &mut egui::Ui, slider: egui::Slider<'_>) -> egui::Response {
    let accent = crate::theme::palette(ui).accent;
    ui.scope(|ui| {
        ui.visuals_mut().selection.bg_fill = accent;
        ui.add(slider)
    })
    .inner
}

/// The palette icon's mask, `px` pixels square, kept for the session.
fn palette_mask(ctx: &egui::Context, px: usize) -> egui::TextureHandle {
    let id = egui::Id::unique(("palette-icon", px));
    if let Some(t) = ctx.memory(|m| m.data.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    // 4 × 4 samples per pixel for smooth edges.
    const SS: usize = 4;
    let pixels = (0..px * px)
        .map(|i| {
            let (x, y) = ((i % px) as f32, (i / px) as f32);
            let mut hits = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let u = (x + (sx as f32 + 0.5) / SS as f32) / px as f32;
                    let v = (y + (sy as f32 + 0.5) / SS as f32) / px as f32;
                    if palette_covers(u, v) {
                        hits += 1;
                    }
                }
            }
            let a = (hits * 255 / (SS * SS)) as u8;
            Color32::from_rgba_unmultiplied(255, 255, 255, a)
        })
        .collect();
    let image = egui::ColorImage::new([px, px], pixels);
    let texture = ctx.load_texture("palette-icon", image, egui::TextureOptions::LINEAR);
    ctx.memory_mut(|m| m.data.insert_temp(id, texture.clone()));
    texture
}

/// Whether the point `(u, v)` (0..1 over the icon) is ink. Drawn in a
/// 490-unit square: the palette at the upper left, the brush from the
/// upper right down across its lower right corner.
fn palette_covers(u: f32, v: f32) -> bool {
    let (x, y) = (172.0 + u * 490.0, 170.0 + v * 490.0);
    let circle = |cx: f32, cy: f32, r: f32| (x - cx).powi(2) + (y - cy).powi(2) < r * r;
    let ellipse = |cx: f32, cy: f32, rx: f32, ry: f32| {
        ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) < 1.0
    };

    // Brush along the axis from the bristles' tip to the handle's tip.
    let (ax, ay, bx, by) = (345.0_f32, 648.0_f32, 636.0_f32, 318.0_f32);
    let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
    let (dx, dy) = ((bx - ax) / len, (by - ay) / len);
    let t = ((x - ax) * dx + (y - ay) * dy) / len;
    let across = ((x - ax) * -dy + (y - ay) * dx).abs();
    // Half width along the brush: bristles, ferrule, then the handle
    // tapering to its tip.
    let width = |t: f32| -> f32 {
        if t < 0.0 {
            0.0
        } else if t < 0.27 {
            let k = t / 0.27;
            34.0 * (k * std::f32::consts::PI * 0.85).sin().max(0.0) + 22.0 * k * k
        } else if t < 0.42 {
            28.0
        } else if t < 0.62 {
            34.0 + (t - 0.42) / 0.20 * 14.0
        } else if t <= 1.0 {
            48.0 * (1.0 - (t - 0.62) / 0.38).max(0.0).sqrt()
        } else {
            0.0
        }
    };
    let gap = (0.27..0.29).contains(&t) || (0.40..0.42).contains(&t);
    let brush = across < width(t) && !gap;
    // The palette stops short of the brush all round.
    let margin = 10.0;
    let near_brush = (-margin / len..1.0 + margin / len).contains(&t)
        && across < width(t.clamp(0.0, 1.0)).max(4.0) + margin;

    let body = ellipse(372.0, 385.0, 172.0, 190.0) || circle(468.0, 262.0, 72.0);
    let notch = circle(528.0, 350.0, 36.0);
    let holes = circle(350.0, 268.0, 27.0)
        || circle(452.0, 260.0, 27.0)
        || circle(278.0, 342.0, 27.0)
        || circle(265.0, 438.0, 27.0)
        || circle(333.0, 510.0, 27.0)
        || ellipse(420.0, 410.0, 46.0, 40.0);
    let palette = body && !notch && !holes && !near_brush;
    palette || brush
}
