//! 128×128 pixel editor for the TFT display: draw the screen pixel by pixel,
//! then save it as a picture and send it like any other.
//!
//! - tools: pencil, eraser (paints black: the display has no transparency),
//!   fill (4-connected, exact colour), colour picker;
//! - brush sizes 1, 2, 3 and 5 pixels; strokes are continuous lines;
//! - zoom around the pointer (Ctrl + wheel or the buttons), pan with the
//!   right or middle button, pixel grid (8-pixel blocks always, single
//!   pixels when zoomed in);
//! - painted tool cursors (pencil, eraser, bucket, eyedropper) with the
//!   working point on the pointer;
//! - undo / redo, clear, mirror, palette with recent colours;
//! - shortcuts: B pencil, E eraser, G fill, I picker, Alt + click picks,
//!   Ctrl+Z / Ctrl+Y undo / redo.
//!
//! Drawing operations are pure functions on the canvas, tested below.

use crate::theme::palette;
use crate::ui_kit;
use eframe::egui::{
    self, Color32, ColorImage, PointerButton, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Vec2,
};
use hub_i18n::tr;
use image::{Rgba, RgbaImage, imageops};

/// Side of the display, pixels.
pub const SIZE: u32 = 128;
/// Undo steps kept (64 KB each).
const HISTORY: usize = 64;
/// Zoom levels, relative to the whole canvas fitting the view.
const ZOOMS: [f32; 7] = [1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];
/// Colours always offered, besides the recent ones.
const BASE_COLOURS: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0xFF, 0xFF, 0xFF],
    [0x80, 0x80, 0x80],
    [0xC0, 0xC0, 0xC0],
    [0xE8, 0x38, 0x3D],
    [0xFF, 0x8A, 0x00],
    [0xFF, 0xD6, 0x00],
    [0x4C, 0xD9, 0x64],
    [0x00, 0x99, 0x55],
    [0x29, 0xB6, 0xF6],
    [0x1E, 0x5B, 0xFF],
    [0x7E, 0x3F, 0xB0],
    [0xFF, 0x5C, 0xC8],
    [0x8B, 0x5A, 0x2B],
    [0xF2, 0xC9, 0xA0],
    [0x12, 0x2B, 0x4A],
];
const RECENT: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pencil,
    Eraser,
    Fill,
    Picker,
}

pub struct PixelEditor {
    canvas: RgbaImage,
    texture: TextureHandle,
    dirty: bool,
    /// False until the user draws or loads something.
    pub touched: bool,
    tool: Tool,
    color: [u8; 3],
    size: u32,
    undo: Vec<RgbaImage>,
    redo: Vec<RgbaImage>,
    zoom: usize,
    /// Top-left of the view, in canvas pixels.
    pan: Vec2,
    grid: bool,
    /// Last pixel of the stroke being drawn.
    last: Option<(i32, i32)>,
    /// Pixel under the pointer.
    hover: Option<(i32, i32)>,
    recent: Vec<[u8; 3]>,
}

impl PixelEditor {
    pub fn new(ctx: &egui::Context) -> Self {
        let canvas = RgbaImage::from_pixel(SIZE, SIZE, Rgba([0, 0, 0, 255]));
        let texture = ctx.load_texture(
            "pixel-editor",
            color_image(&canvas),
            TextureOptions::NEAREST,
        );
        Self {
            canvas,
            texture,
            dirty: false,
            touched: false,
            tool: Tool::Pencil,
            color: [0xFF, 0xFF, 0xFF],
            size: 1,
            undo: Vec::new(),
            redo: Vec::new(),
            zoom: 0,
            pan: Vec2::ZERO,
            grid: true,
            last: None,
            hover: None,
            recent: Vec::new(),
        }
    }

    pub fn texture_id(&self) -> egui::TextureId {
        self.texture.id()
    }

    pub fn image(&self) -> &RgbaImage {
        &self.canvas
    }

    /// Starts from a picture (scaled to 128×128 if needed); undoable.
    pub fn load(&mut self, image: &RgbaImage) {
        self.checkpoint();
        self.canvas = if image.dimensions() == (SIZE, SIZE) {
            image.clone()
        } else {
            imageops::resize(image, SIZE, SIZE, imageops::FilterType::Nearest)
        };
        for p in self.canvas.pixels_mut() {
            p[3] = 255;
        }
        self.touched = true;
        self.dirty = true;
    }

    fn checkpoint(&mut self) {
        self.undo.push(self.canvas.clone());
        if self.undo.len() > HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.redo
                .push(std::mem::replace(&mut self.canvas, previous));
            self.dirty = true;
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.canvas, next));
            self.dirty = true;
        }
    }

    fn edit(&mut self, f: impl FnOnce(&mut RgbaImage)) {
        self.checkpoint();
        f(&mut self.canvas);
        self.touched = true;
        self.dirty = true;
    }

    fn remember_color(&mut self) {
        let c = self.color;
        if BASE_COLOURS.contains(&c) {
            return;
        }
        self.recent.retain(|r| *r != c);
        self.recent.insert(0, c);
        self.recent.truncate(RECENT);
    }

    /// Uploads the canvas to its texture after changes.
    fn flush(&mut self) {
        if self.dirty {
            self.texture
                .set(color_image(&self.canvas), TextureOptions::NEAREST);
            self.dirty = false;
        }
    }

    fn visible(&self) -> f32 {
        SIZE as f32 / ZOOMS[self.zoom]
    }

    fn clamp_pan(&mut self) {
        let max = SIZE as f32 - self.visible();
        self.pan = self.pan.clamp(Vec2::ZERO, Vec2::splat(max.max(0.0)));
    }

    /// Changes the zoom keeping `anchor` (canvas pixels) under the same
    /// point of the view (`at`, 0..1 across the view).
    fn set_zoom(&mut self, zoom: usize, anchor: Vec2, at: Vec2) {
        self.zoom = zoom.min(ZOOMS.len() - 1);
        self.pan = anchor - at * self.visible();
        self.clamp_pan();
    }

    fn zoom_centre(&mut self, zoom: usize) {
        let centre = self.pan + Vec2::splat(self.visible() / 2.0);
        self.set_zoom(zoom, centre, Vec2::splat(0.5));
    }

    /// The canvas, `side` points square, with drawing, zoom and pan.
    pub fn canvas_ui(&mut self, ui: &mut egui::Ui, side: f32) {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
        let ppx = side / self.visible();
        let to_canvas = |pan: Vec2, pos: Pos2| pan + (pos - rect.min) / ppx;
        let pixel = |v: Vec2| (v.x.floor() as i32, v.y.floor() as i32);

        // Zoom around the pointer with Ctrl + wheel (or pinch).
        if let Some(pos) = response.hover_pos() {
            let dz = ui.input(|i| i.zoom_delta());
            let step = if dz > 1.001 {
                Some(self.zoom + 1)
            } else if dz < 0.999 && self.zoom > 0 {
                Some(self.zoom - 1)
            } else {
                None
            };
            if let Some(z) = step.filter(|z| *z < ZOOMS.len()) {
                let anchor = to_canvas(self.pan, pos);
                let at = (pos - rect.min) / side;
                self.set_zoom(z, anchor, at);
            }
        }
        let ppx = side / self.visible();
        let to_canvas = |pan: Vec2, pos: Pos2| pan + (pos - rect.min) / ppx;

        // Pan with the right or middle button.
        let panning = response.dragged_by(PointerButton::Secondary)
            || response.dragged_by(PointerButton::Middle);
        if panning {
            self.pan -= response.drag_delta() / ppx;
            self.clamp_pan();
        }

        self.hover = response
            .hover_pos()
            .map(|pos| pixel(to_canvas(self.pan, pos)))
            .filter(|&(x, y)| in_canvas(x, y));

        // Drawing with the primary button.
        let (pressed, down, alt) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.modifiers.alt,
            )
        });
        let drawing = response.is_pointer_button_down_on() && down;
        let tool = if alt { Tool::Picker } else { self.tool };
        if let Some(pos) = response.interact_pointer_pos().filter(|_| drawing) {
            let p = pixel(to_canvas(self.pan, pos));
            match tool {
                Tool::Pencil | Tool::Eraser => {
                    let color = if tool == Tool::Eraser {
                        [0, 0, 0]
                    } else {
                        self.color
                    };
                    if pressed || self.last.is_none() {
                        self.checkpoint();
                        stamp(&mut self.canvas, p, self.size, color);
                        if tool == Tool::Pencil {
                            self.remember_color();
                        }
                    } else if let Some(a) = self.last {
                        line(&mut self.canvas, a, p, self.size, color);
                    }
                    self.last = Some(p);
                    self.touched = true;
                    self.dirty = true;
                }
                Tool::Fill if pressed && in_canvas(p.0, p.1) => {
                    let color = self.color;
                    self.edit(|c| flood_fill(c, p, color));
                    self.remember_color();
                }
                Tool::Picker if pressed && in_canvas(p.0, p.1) => {
                    let px = self.canvas.get_pixel(p.0 as u32, p.1 as u32);
                    self.color = [px[0], px[1], px[2]];
                    if !alt {
                        self.tool = Tool::Pencil;
                    }
                }
                _ => {}
            }
        } else {
            self.last = None;
        }
        self.shortcuts(ui, response.hovered());
        self.flush();

        // Paint: canvas, grid, brush footprint, border.
        let p = palette(ui);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::BLACK);
        let s = SIZE as f32;
        let uv = Rect::from_min_size((self.pan / s).to_pos2(), Vec2::splat(self.visible() / s));
        painter.image(self.texture.id(), rect, uv, Color32::WHITE);
        if self.grid {
            // Lines between single pixels only when they are big enough to
            // stay visible between the lines; the 8-pixel blocks always.
            let every_pixel = ppx >= 4.0;
            let visible = self.visible();
            let first = self.pan.x.ceil() as i32;
            let last = (self.pan.x + visible).floor() as i32;
            for i in (first..=last).filter(|i| every_pixel || i % 8 == 0) {
                let x = rect.min.x + (i as f32 - self.pan.x) * ppx;
                painter.vline(x, rect.y_range(), grid_stroke(i));
            }
            let first = self.pan.y.ceil() as i32;
            let last = (self.pan.y + visible).floor() as i32;
            for i in (first..=last).filter(|i| every_pixel || i % 8 == 0) {
                let y = rect.min.y + (i as f32 - self.pan.y) * ppx;
                painter.hline(rect.x_range(), y, grid_stroke(i));
            }
        }
        if let Some((x, y)) = self.hover {
            let size = if matches!(self.tool, Tool::Pencil | Tool::Eraser) {
                self.size as i32
            } else {
                1
            };
            let x0 = x - (size - 1) / 2;
            let y0 = y - (size - 1) / 2;
            let min = rect.min + (Vec2::new(x0 as f32, y0 as f32) - self.pan) * ppx;
            let footprint = Rect::from_min_size(min, Vec2::splat(size as f32 * ppx));
            painter.rect_stroke(
                footprint,
                0.0,
                Stroke::new(1.0, Color32::WHITE),
                StrokeKind::Outside,
            );
            painter.rect_stroke(
                footprint.expand(1.0),
                0.0,
                Stroke::new(1.0, Color32::BLACK),
                StrokeKind::Outside,
            );
        }
        if let Some(pos) = response.hover_pos() {
            if panning {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else {
                // The system has no eyedropper or bucket cursor: hide it and
                // paint the tool, its working point on the pointer.
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                let (icon, hotspot) = tool_cursor(tool);
                let scale = CURSOR_SIZE / 18.0;
                let cursor = Rect::from_min_size(pos - hotspot * scale, Vec2::splat(CURSOR_SIZE));
                let layer =
                    egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("pixel-cursor"));
                ui_kit::paint_icon_outlined(&ui.ctx().layer_painter(layer), cursor, icon);
            }
        }
        ui.painter()
            .rect_stroke(rect, 6.0, Stroke::new(1.0, p.border), StrokeKind::Outside);
    }

    fn shortcuts(&mut self, ui: &egui::Ui, hovered: bool) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        use egui::{Key, Modifiers};
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::COMMAND, Key::Z) {
                self.undo();
            }
            if i.consume_key(Modifiers::COMMAND, Key::Y)
                || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            {
                self.redo();
            }
            if !hovered {
                return;
            }
            for (key, tool) in [
                (Key::B, Tool::Pencil),
                (Key::E, Tool::Eraser),
                (Key::G, Tool::Fill),
                (Key::I, Tool::Picker),
            ] {
                if i.consume_key(Modifiers::NONE, key) {
                    self.tool = tool;
                }
            }
        });
    }

    /// Zoom buttons, grid switch and the pixel under the pointer.
    pub fn view_bar(&mut self, ui: &mut egui::Ui) {
        let p = palette(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (minus, plus, fit) = (self.zoom > 0, self.zoom + 1 < ZOOMS.len(), self.zoom > 0);
            if ui_kit::icon_button(
                ui,
                ui_kit::Icon::Minus,
                tr("Riduci (Ctrl + rotella)", "Zoom out (Ctrl + wheel)"),
                minus,
                false,
            )
            .clicked()
            {
                self.zoom_centre(self.zoom - 1);
            }
            ui.add_sized(
                Vec2::new(44.0, 30.0),
                egui::Label::new(
                    RichText::new(format!("{:.0}%", ZOOMS[self.zoom] * 100.0))
                        .color(p.text_secondary),
                ),
            );
            if ui_kit::icon_button(
                ui,
                ui_kit::Icon::Plus,
                tr("Ingrandisci (Ctrl + rotella)", "Zoom in (Ctrl + wheel)"),
                plus,
                false,
            )
            .clicked()
            {
                self.zoom_centre(self.zoom + 1);
            }
            if ui_kit::icon_button(
                ui,
                ui_kit::Icon::Fit,
                tr("Adatta: tutto lo schermo", "Fit: whole screen"),
                fit,
                false,
            )
            .clicked()
            {
                self.zoom_centre(0);
            }
            if ui_kit::icon_button(
                ui,
                ui_kit::Icon::Grid,
                tr("Griglia dei pixel", "Pixel grid"),
                true,
                self.grid,
            )
            .clicked()
            {
                self.grid = !self.grid;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some((x, y)) = self.hover {
                    ui.label(
                        RichText::new(format!("{x}, {y}"))
                            .small()
                            .color(p.text_muted),
                    );
                }
            });
        });
    }

    /// Tool and brush size.
    pub fn tools_ui(&mut self, ui: &mut egui::Ui) {
        use ui_kit::Icon;
        ui.horizontal(|ui| {
            ui_kit::icon_choice(
                ui,
                &mut self.tool,
                &[
                    (Tool::Pencil, Icon::Pencil, tr("Matita (B)", "Pencil (B)")),
                    (Tool::Eraser, Icon::Eraser, tr("Gomma (E)", "Eraser (E)")),
                    (Tool::Fill, Icon::Bucket, tr("Riempi (G)", "Fill (G)")),
                    (
                        Tool::Picker,
                        Icon::Picker,
                        tr(
                            "Preleva colore (I, o Alt + clic)",
                            "Pick colour (I, or Alt + click)",
                        ),
                    ),
                ],
            );
            ui.add_space(6.0);
            let name = match self.tool {
                Tool::Pencil => tr("Matita", "Pencil"),
                Tool::Eraser => tr("Gomma", "Eraser"),
                Tool::Fill => tr("Riempi", "Fill"),
                Tool::Picker => tr("Preleva colore", "Pick colour"),
            };
            ui.label(RichText::new(name).color(palette(ui).text_secondary));
        });
        if matches!(self.tool, Tool::Pencil | Tool::Eraser) {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Spessore", "Size")).color(palette(ui).text_secondary));
                ui_kit::segmented(
                    ui,
                    &mut self.size,
                    &[(1, "1 px"), (2, "2"), (3, "3"), (5, "5")],
                );
            });
        }
    }

    /// Current colour, picker and palette.
    pub fn color_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if egui::color_picker::color_edit_button_srgb(ui, &mut self.color).changed()
                && self.tool == Tool::Eraser
            {
                self.tool = Tool::Pencil;
            }
            let [r, g, b] = self.color;
            ui.label(
                RichText::new(format!("#{r:02X}{g:02X}{b:02X}")).color(palette(ui).text_secondary),
            );
        });
        ui.add_space(6.0);
        let colours: Vec<[u8; 3]> = BASE_COLOURS
            .iter()
            .copied()
            .chain(self.recent.iter().copied())
            .collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for c in colours {
                if swatch(ui, c, c == self.color).clicked() {
                    self.color = c;
                    if matches!(self.tool, Tool::Eraser | Tool::Picker) {
                        self.tool = Tool::Pencil;
                    }
                }
            }
        });
    }

    /// Undo, redo, mirror, clear.
    pub fn actions_ui(&mut self, ui: &mut egui::Ui) {
        use ui_kit::{Icon, icon_button};
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (can_undo, can_redo) = (!self.undo.is_empty(), !self.redo.is_empty());
            if icon_button(
                ui,
                Icon::Undo,
                tr("Annulla (Ctrl+Z)", "Undo (Ctrl+Z)"),
                can_undo,
                false,
            )
            .clicked()
            {
                self.undo();
            }
            if icon_button(
                ui,
                Icon::Redo,
                tr("Ripeti (Ctrl+Y)", "Redo (Ctrl+Y)"),
                can_redo,
                false,
            )
            .clicked()
            {
                self.redo();
            }
            ui.add_space(8.0);
            if icon_button(
                ui,
                Icon::FlipHorizontal,
                tr("Specchia orizzontale", "Flip horizontally"),
                true,
                false,
            )
            .clicked()
            {
                self.edit(imageops::flip_horizontal_in_place);
            }
            if icon_button(
                ui,
                Icon::FlipVertical,
                tr("Specchia verticale", "Flip vertically"),
                true,
                false,
            )
            .clicked()
            {
                self.edit(imageops::flip_vertical_in_place);
            }
            ui.add_space(8.0);
            if icon_button(
                ui,
                Icon::Trash,
                tr("Pulisci: tutto nero", "Clear: all black"),
                true,
                false,
            )
            .clicked()
            {
                self.edit(|c| {
                    for p in c.pixels_mut() {
                        *p = Rgba([0, 0, 0, 255]);
                    }
                });
            }
        });
        self.flush();
    }
}

fn color_image(canvas: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([SIZE as usize, SIZE as usize], canvas.as_raw())
}

fn grid_stroke(i: i32) -> Stroke {
    // Mid grey reads on black and on white; every 8 pixels a stronger line,
    // to count blocks.
    let alpha = if i % 8 == 0 { 170 } else { 90 };
    Stroke::new(1.0, Color32::from_rgba_unmultiplied(128, 128, 128, alpha))
}

/// Side of the painted tool cursor, points.
const CURSOR_SIZE: f32 = 22.0;

/// Icon of a tool's cursor and its working point on the 18×18 icon grid.
fn tool_cursor(tool: Tool) -> (ui_kit::Icon, Vec2) {
    use ui_kit::Icon;
    match tool {
        Tool::Pencil => (Icon::Pencil, Vec2::new(2.5, 15.5)),
        Tool::Eraser => (Icon::Eraser, Vec2::new(5.75, 12.25)),
        Tool::Fill => (Icon::Bucket, Vec2::new(15.0, 13.5)),
        Tool::Picker => (Icon::Picker, Vec2::new(2.5, 15.5)),
    }
}

/// Colour swatch button.
fn swatch(ui: &mut egui::Ui, c: [u8; 3], selected: bool) -> egui::Response {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = Color32::from_rgb(c[0], c[1], c[2]);
    ui.painter().rect(
        rect,
        4.0,
        color,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    if selected {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            5.0,
            Stroke::new(2.0, p.accent),
            StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter().rect_stroke(
            rect.expand(1.0),
            5.0,
            Stroke::new(1.0, p.text_secondary),
            StrokeKind::Inside,
        );
    }
    let [r, g, b] = c;
    response.on_hover_text(format!("#{r:02X}{g:02X}{b:02X}"))
}

fn in_canvas(x: i32, y: i32) -> bool {
    (0..SIZE as i32).contains(&x) && (0..SIZE as i32).contains(&y)
}

/// Square brush of `size` pixels centred on `p` (clipped to the canvas).
pub fn stamp(canvas: &mut RgbaImage, p: (i32, i32), size: u32, color: [u8; 3]) {
    let size = size.max(1) as i32;
    let x0 = p.0 - (size - 1) / 2;
    let y0 = p.1 - (size - 1) / 2;
    for y in y0..y0 + size {
        for x in x0..x0 + size {
            if in_canvas(x, y) {
                canvas.put_pixel(
                    x as u32,
                    y as u32,
                    Rgba([color[0], color[1], color[2], 255]),
                );
            }
        }
    }
}

/// Continuous line from `a` to `b` (Bresenham), stamping the brush.
pub fn line(canvas: &mut RgbaImage, a: (i32, i32), b: (i32, i32), size: u32, color: [u8; 3]) {
    let (mut x, mut y) = a;
    let dx = (b.0 - a.0).abs();
    let dy = -(b.1 - a.1).abs();
    let sx = if a.0 < b.0 { 1 } else { -1 };
    let sy = if a.1 < b.1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        stamp(canvas, (x, y), size, color);
        if (x, y) == b {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

/// Fills the 4-connected area of the colour under `p` with `color`.
pub fn flood_fill(canvas: &mut RgbaImage, p: (i32, i32), color: [u8; 3]) {
    if !in_canvas(p.0, p.1) {
        return;
    }
    let target = *canvas.get_pixel(p.0 as u32, p.1 as u32);
    let fill = Rgba([color[0], color[1], color[2], 255]);
    if target == fill {
        return;
    }
    let mut stack = vec![p];
    while let Some((x, y)) = stack.pop() {
        if !in_canvas(x, y) || *canvas.get_pixel(x as u32, y as u32) != target {
            continue;
        }
        canvas.put_pixel(x as u32, y as u32, fill);
        stack.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: [u8; 3] = [255, 255, 255];
    const RED: [u8; 3] = [255, 0, 0];

    fn black() -> RgbaImage {
        RgbaImage::from_pixel(SIZE, SIZE, Rgba([0, 0, 0, 255]))
    }

    fn lit(c: &RgbaImage) -> usize {
        c.pixels()
            .filter(|p| p[0] > 0 || p[1] > 0 || p[2] > 0)
            .count()
    }

    #[test]
    fn stamp_sizes_and_clipping() {
        let mut c = black();
        stamp(&mut c, (10, 10), 1, WHITE);
        assert_eq!(lit(&c), 1);
        let mut c = black();
        stamp(&mut c, (10, 10), 3, WHITE);
        assert_eq!(lit(&c), 9);
        let mut c = black();
        stamp(&mut c, (0, 0), 3, WHITE);
        assert_eq!(lit(&c), 4, "clipped at the corner");
    }

    #[test]
    fn lines_are_continuous() {
        let mut c = black();
        line(&mut c, (0, 0), (127, 127), 1, WHITE);
        assert_eq!(lit(&c), 128);
        let mut c = black();
        line(&mut c, (5, 40), (90, 40), 1, WHITE);
        assert_eq!(lit(&c), 86);
        let mut c = black();
        line(&mut c, (3, 3), (3, 3), 1, WHITE);
        assert_eq!(lit(&c), 1);
    }

    #[test]
    fn fill_stops_at_borders() {
        let mut c = black();
        // A closed white square outline from 10 to 20.
        for i in 10..=20 {
            stamp(&mut c, (i, 10), 1, WHITE);
            stamp(&mut c, (i, 20), 1, WHITE);
            stamp(&mut c, (10, i), 1, WHITE);
            stamp(&mut c, (20, i), 1, WHITE);
        }
        flood_fill(&mut c, (15, 15), RED);
        let reds = c.pixels().filter(|p| p.0 == [255, 0, 0, 255]).count();
        assert_eq!(reds, 9 * 9, "only the inside is filled");
        assert_eq!(c.get_pixel(0, 0).0, [0, 0, 0, 255], "outside untouched");
        // Filling with the same colour changes nothing.
        let before = c.clone();
        flood_fill(&mut c, (15, 15), RED);
        assert_eq!(before, c);
    }
}
