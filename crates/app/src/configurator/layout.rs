//! Page layout shared by the device pages (Configuratore, Luci): the device
//! bar on top, the official photo in the middle with a switch centred under
//! it, one panel on the right (under the photo in narrow windows).

use super::profile::DeviceProfile;
use crate::battery::State;
use crate::theme::palette;
use crate::ui_kit;
use device::{Model, Snapshot};
use eframe::egui::{self, Frame, Margin, Pos2, Rect, Sense, Vec2};

/// Below this page width (points) the panel moves under the photo.
const STACK_BELOW: f32 = 960.0;

/// Room under the photo: the switch and its one-line caption.
const BELOW_PHOTO: f32 = 92.0;

/// Room kept above a photo that has a virtual keyboard under it, for the
/// box of its keys, on a page tall enough.
const ABOVE_PHOTO: f32 = 70.0;

/// The part of `area` left for such a photo and what is under it.
pub fn under_box(area: Rect) -> Rect {
    let above = if area.height() > 480.0 {
        ABOVE_PHOTO
    } else {
        0.0
    };
    area.with_min_y(area.top() + above)
}

/// Which part of the page a [`split`] callback is drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Panel,
    Photo,
}

fn panel_out_id() -> egui::Id {
    egui::Id::unique("page-panel-out")
}

/// How far (0..1) the panels drawn from now on have left towards the right
/// edge: a page fading out on the way back home. 0 = in place.
pub fn set_panel_out(ctx: &egui::Context, out: f32) {
    ctx.data_mut(|d| d.insert_temp(panel_out_id(), out));
}

/// How far (0..1) the page drawn now has left on the way back home.
pub fn panel_out(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(panel_out_id()))
        .unwrap_or(0.0)
}

/// Lays out the photo and the panel. `draw` is called once for each part;
/// the panel part is already inside a vertical scroll area. `slide` (0..1)
/// moves the panel's content in from the right edge; 1 = in place.
pub fn split(
    ui: &mut egui::Ui,
    id: &str,
    aspect: f32,
    slide: f32,
    mut draw: impl FnMut(&mut egui::Ui, Part),
) {
    let out = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(panel_out_id()))
        .unwrap_or(0.0);
    let slide = slide.min(1.0 - out);
    if ui.available_width() >= STACK_BELOW {
        let panel_width = (ui.available_width() * 0.30).clamp(290.0, 380.0);
        egui::Panel::right(egui::Id::unique((id, "panel")))
            .resizable(false)
            .exact_size(panel_width)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(Margin {
                        left: 16,
                        right: 4,
                        top: 0,
                        bottom: 0,
                    }),
            )
            .show(ui, |ui| {
                // Fixed width whatever the content: a wide control in the
                // panel must not widen it and shrink the photo, so every
                // selection keeps the photo at the same size.
                let rect = ui.available_rect_before_wrap();
                let shift = egui::vec2((1.0 - slide) * (rect.width() + 24.0), 0.0);
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect.translate(shift))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                child.set_clip_rect(rect.intersect(ui.clip_rect()));
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_width(rect.width())
                    .show(&mut child, |ui| {
                        ui.set_max_width(rect.width() - 12.0);
                        ui_kit::panel(ui, |ui| draw(ui, Part::Panel));
                    });
                ui.allocate_rect(rect, Sense::hover());
            });
        draw(ui, Part::Photo);
    } else {
        let photo_height = (ui.available_width() / aspect + BELOW_PHOTO + 8.0)
            .min(ui.available_height() * 0.55)
            .max(120.0);
        egui::Panel::top(egui::Id::unique((id, "photo")))
            .resizable(false)
            .exact_size(photo_height)
            .frame(Frame::new())
            .show(ui, |ui| draw(ui, Part::Photo));
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| ui_kit::panel(ui, |ui| draw(ui, Part::Panel)));
    }
}

/// The page title with the device tag and its battery, above the photo.
pub fn device_bar(
    ui: &mut egui::Ui,
    title: &str,
    profile: &DeviceProfile,
    snapshot: Option<&Snapshot>,
) {
    model_bar(ui, title, profile.model, snapshot);
}

/// The same for the pages without a photo.
pub fn model_bar(ui: &mut egui::Ui, title: &str, model: Model, snapshot: Option<&Snapshot>) {
    let connected = snapshot.is_some_and(|s| {
        s.recognised()
            .filter(|d| crate::devices::connection_present(d))
            .filter_map(|d| d.recognition.as_ref())
            .any(|r| r.model == Some(model))
    });
    let battery = snapshot.and_then(|s| crate::battery::of(s, model));
    ui_kit::page_header_with(ui, title, Some((model.name(), connected)), |ui| {
        if let Some(state) = battery {
            let green = matches!(state, State::Charging | State::Full);
            crate::battery::tag(ui, state, state.label(), green);
        }
    });
}

/// Claims the photo part and returns the area the photo is fitted in,
/// leaving room under it for [`switch_under`]. `None` when too small.
pub fn photo_area(ui: &mut egui::Ui) -> Option<Rect> {
    let avail = ui.available_rect_before_wrap();
    ui.allocate_rect(avail, Sense::hover());
    let area = Rect::from_min_max(
        avail.min + Vec2::new(8.0, 8.0),
        Pos2::new(avail.max.x - 8.0, avail.max.y - BELOW_PHOTO),
    );
    (area.width() >= 50.0 && area.height() >= 50.0).then_some(area)
}

/// The page's switch centred under the photo (`image` = where the photo was
/// drawn), with a caption that explains the current choice.
pub fn switch_under<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: &str,
    image: Rect,
    value: &mut T,
    options: &[(T, &str)],
    unavailable: &[(T, &str)],
    caption: &str,
) {
    let switch = ui_kit::pill_switch(
        ui,
        id,
        Pos2::new(image.center().x, image.max.y + 30.0),
        value,
        options,
        unavailable,
    );
    ui.painter().text(
        Pos2::new(image.center().x, switch.max.y + 14.0),
        egui::Align2::CENTER_CENTER,
        caption,
        egui::FontId::proportional(12.5),
        palette(ui).text_secondary,
    );
}
