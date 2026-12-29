//! Reusable interactive photograph: draws a profile's official photo, fitted
//! to the available space without distortion, with one hotspot per physical
//! element. Hotspots are invisible until hovered or selected.
//!
//! Geometry is normalised to the photo, and converted to screen points every
//! frame from the rectangle the photo is drawn in: resizing the window or
//! changing the DPI scale moves the photo and its hotspots together.

use super::callout::{self, Callout};
use super::profile::{DeviceProfile, Element, NormRect, PhotoAsset, Shape};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, LayerId, Order, Painter, Pos2, Rect, Response,
    Sense, Stroke, StrokeKind, TextureFilter, TextureHandle, TextureOptions, Vec2,
};
use i18n::tr;
use image::{ImageFormat, Rgba, RgbaImage, imageops};

/// Hover fade time, seconds.
const FADE: f32 = 0.12;

/// Decodes the photo once per process and keeps the texture in egui's memory.
pub fn texture(ctx: &egui::Context, photo: &PhotoAsset) -> Option<TextureHandle> {
    let id = Id::unique(("official-photo", photo.id, color_id(photo)));
    if let Some(cached) = ctx.data(|d| d.get_temp::<Option<TextureHandle>>(id)) {
        return cached;
    }
    let loaded = decode(ctx, photo);
    if loaded.is_none() {
        tracing::warn!(file = photo.file_name, "cannot decode the official photo");
    }
    ctx.data_mut(|d| d.insert_temp(id, loaded.clone()));
    loaded
}

fn color_id(photo: &PhotoAsset) -> &'static str {
    photo.color().map_or("", |c| c.id)
}

/// The photo in the colour picked, as pixels of the main photo: another
/// colour's product is scaled onto the main one's, on a white background.
pub fn load_photo(photo: &PhotoAsset) -> Option<image::RgbaImage> {
    let decode = |name: &str, bytes: &[u8]| {
        let format = ImageFormat::from_extension(name.rsplit('.').next()?)?;
        Some(
            image::load_from_memory_with_format(bytes, format)
                .ok()?
                .to_rgba8(),
        )
    };
    let main = photo.colors.first();
    let Some(color) = photo.color().filter(|c| main.is_some_and(|m| m.id != c.id)) else {
        return decode(photo.file_name, photo.bytes);
    };
    let source = decode(color.file_name, color.bytes)?;
    let [mx0, my0, mx1, my1] = main?.body;
    let [x0, y0, x1, y1] = color.body;
    let body = image::imageops::crop_imm(&source, x0, y0, x1 - x0, y1 - y0).to_image();
    let fitted = image::imageops::resize(
        &body,
        mx1 - mx0,
        my1 - my0,
        image::imageops::FilterType::Lanczos3,
    );
    let mut out = image::RgbaImage::from_pixel(photo.size[0], photo.size[1], image::Rgba([255; 4]));
    image::imageops::overlay(&mut out, &fitted, i64::from(mx0), i64::from(my0));
    Some(out)
}

fn decode(ctx: &egui::Context, photo: &PhotoAsset) -> Option<TextureHandle> {
    let rgba = load_photo(photo)?;
    let (w, h) = rgba.dimensions();
    let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    // Mipmaps keep the photo sharp when it is drawn smaller than its pixels.
    let options = TextureOptions {
        mipmap_mode: Some(TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    Some(ctx.load_texture(photo.id, image, options))
}

/// The product cut out of the photo, and where the cut-out starts in the
/// full photo (pixels), so elements can be placed on it.
#[derive(Clone)]
pub struct Cutout {
    pub texture: TextureHandle,
    pub origin: [u32; 2],
}

impl Cutout {
    /// Mapping from the photo's coordinates to the cut-out drawn in `rect`.
    pub fn mapping(&self, photo: &PhotoAsset, rect: Rect) -> Mapping {
        let [w, h] = photo.size.map(|v| v as f32);
        let [cw, ch] = self.texture.resolution().map(|v| v as f32);
        let (x0, y0) = (self.origin[0] as f32, self.origin[1] as f32);
        Mapping {
            image_rect: rect,
            crop: NormRect {
                x0: x0 / w,
                y0: y0 / h,
                x1: (x0 + cw) / w,
                y1: (y0 + ch) / h,
            },
            aspect: photo.aspect(),
        }
    }
}

/// The cropped product without its white studio background, for dark
/// surfaces such as the home screen. Decoded once and cached.
fn page_photo_id() -> egui::Id {
    egui::Id::unique("page-photo-rect")
}

/// Records where a device page has its photo this frame, drawn or hidden:
/// there it lands from the home screen, and from there it flies back. A
/// page that draws its device in its own way calls this too.
pub fn remember_page_photo(ctx: &egui::Context, rect: Rect) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(page_photo_id(), (rect, frame)));
}

fn photo_hidden_id() -> egui::Id {
    egui::Id::unique("page-photo-hidden")
}

/// Photos drawn from now on are left out, with their overlays: a page
/// fading out while its photo flies away on its own.
pub fn set_photo_hidden(ctx: &egui::Context, hidden: bool) {
    ctx.data_mut(|d| d.insert_temp(photo_hidden_id(), hidden));
}

/// The photo is flying: the page leaves its place empty.
pub fn photo_hidden(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(photo_hidden_id()))
        .unwrap_or(false)
}

/// Where the cut-out photo was on the device page shown last frame, if that
/// page has the photo.
pub fn last_page_photo(ctx: &egui::Context) -> Option<Rect> {
    let now = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<(Rect, u64)>(page_photo_id()))
        .filter(|(_, frame)| now.saturating_sub(*frame) <= 1)
        .map(|(rect, _)| rect)
}

/// A PNG whose background is already transparent, decoded once and cached
/// under `name`.
pub fn transparent_texture(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<Cutout> {
    let id = Id::unique(("transparent-photo", name));
    if let Some(cached) = ctx.data(|d| d.get_temp::<Option<Cutout>>(id)) {
        return cached;
    }
    let picture = image::load_from_memory_with_format(png, ImageFormat::Png)
        .inspect_err(|e| tracing::warn!(error = %e, name, "cannot decode the picture"))
        .ok()
        .map(|img| Cutout {
            texture: mipmapped(ctx, name, &img.to_rgba8()),
            origin: [0, 0],
        });
    ctx.data_mut(|d| d.insert_temp(id, picture.clone()));
    picture
}

/// A texture that stays sharp when drawn smaller than its pixels.
pub fn mipmapped(ctx: &egui::Context, name: &str, image: &RgbaImage) -> TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    let options = TextureOptions {
        mipmap_mode: Some(TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    ctx.load_texture(name, image, options)
}

pub fn cutout_texture(ctx: &egui::Context, photo: &PhotoAsset) -> Option<Cutout> {
    let id = Id::unique(("official-photo-cutout", photo.id, color_id(photo)));
    if let Some(cached) = ctx.data(|d| d.get_temp::<Option<Cutout>>(id)) {
        return cached;
    }
    let loaded = decode_cutout(ctx, photo);
    if loaded.is_none() {
        tracing::warn!(file = photo.file_name, "cannot decode the official photo");
    }
    ctx.data_mut(|d| d.insert_temp(id, loaded.clone()));
    loaded
}

fn decode_cutout(ctx: &egui::Context, photo: &PhotoAsset) -> Option<Cutout> {
    let mut full = load_photo(photo)?;
    // A picture that comes without a background: only the crop is taken.
    if full.get_pixel(0, 0)[3] == 0 {
        let [w, h] = photo.size.map(|v| v as f32);
        let c = photo.crop;
        let [x, y] = [c.x0 * w, c.y0 * h].map(|v| v.round() as u32);
        let [cw, ch] = [c.width() * w, c.height() * h].map(|v| v.round() as u32);
        let cut = imageops::crop_imm(&full, x, y, cw, ch).to_image();
        return Some(Cutout {
            texture: mipmapped(ctx, photo.id, &cut),
            origin: [x, y],
        });
    }
    let (cut, origin) = cutout(&mut full, photo.body_radius)?;
    let (cw, ch) = cut.dimensions();
    let image = egui::ColorImage::from_rgba_unmultiplied([cw as usize, ch as usize], cut.as_raw());
    let options = TextureOptions {
        mipmap_mode: Some(TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    Some(Cutout {
        texture: ctx.load_texture(format!("{}-cutout", photo.id), image, options),
        origin,
    })
}

/// Removes the studio background of a whole photo, then crops it to the
/// product with a small transparent margin. `None` if nothing is left.
///
/// With `body_radius` the product is a rounded rectangle: its sides are
/// found from the background mask (rows and columns mostly covered by the
/// product) and the alpha is replaced by that shape, anti-aliased, so the
/// outline is straight instead of following JPEG noise.
pub(crate) fn cutout(
    full: &mut RgbaImage,
    body_radius: Option<f32>,
) -> Option<(RgbaImage, [u32; 2])> {
    remove_backdrop(full);
    let (w, h) = full.dimensions();
    let solid = |p: &Rgba<u8>| p[3] > 0;
    let mut rows = vec![0u32; h as usize];
    let mut cols = vec![0u32; w as usize];
    for (x, y, p) in full.enumerate_pixels() {
        if solid(p) {
            rows[y as usize] += 1;
            cols[x as usize] += 1;
        }
    }
    // Sides of a rounded rectangle: first and last line covered by at least
    // half the product. Any other shape (a mouse) keeps everything solid,
    // ignoring lines with only a few stray pixels.
    let span = |counts: &[u32]| -> Option<(u32, u32)> {
        let max = *counts.iter().max()?;
        if max == 0 {
            return None;
        }
        let covered = |c: u32| {
            if body_radius.is_some() {
                c * 2 >= max
            } else {
                c >= 4
            }
        };
        let first = counts.iter().position(|&c| covered(c))? as u32;
        let last = counts.iter().rposition(|&c| covered(c))? as u32;
        Some((first, last))
    };
    let (x0, x1) = span(&cols)?;
    let (y0, y1) = span(&rows)?;

    if let Some(radius) = body_radius {
        extend_body(full, [x0, y0, x1, y1]);
        // Pixel edges of the body: from the left side of the first column
        // to the right side of the last one.
        let (left, right) = (x0 as f32, x1 as f32 + 1.0);
        let (top, bottom) = (y0 as f32, y1 as f32 + 1.0);
        let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
        let (hx, hy) = ((right - left) / 2.0, (bottom - top) / 2.0);
        for (x, y, p) in full.enumerate_pixels_mut() {
            let qx = (x as f32 + 0.5 - cx).abs() - (hx - radius);
            let qy = (y as f32 + 0.5 - cy).abs() - (hy - radius);
            let distance = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            let coverage = (0.5 - distance).clamp(0.0, 1.0);
            if coverage == 0.0 {
                *p = Rgba([0, 0, 0, 0]);
            } else {
                // Inside the shape the photo is opaque, whatever the mask said.
                p[3] = (coverage * 255.0).round() as u8;
            }
        }
    }

    let margin = 4;
    let (x0, y0) = (x0.saturating_sub(margin), y0.saturating_sub(margin));
    let (x1, y1) = ((x1 + margin).min(w - 1), (y1 + margin).min(h - 1));
    Some((
        imageops::crop_imm(full, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image(),
        [x0, y0],
    ))
}

/// Gives the product's own colour to the strip along the sides of `body`
/// where the photo still shows the background: no photo is perfectly
/// straight, and that white would stay on the outline and on the sides
/// drawn from it.
fn extend_body(img: &mut RgbaImage, body: [u32; 4]) {
    /// Width of the strip looked at, and how far from the background a
    /// pixel has to be to have the product's plain colour.
    const STRIP: u32 = 14;
    const CLEAR: u32 = 3;

    let [x0, y0, x1, y1] = body;
    if x1 - x0 < 4 * STRIP || y1 - y0 < 4 * STRIP {
        return;
    }
    let source = img.clone();
    let plain = |x: u32, y: u32| {
        (y - CLEAR..=y + CLEAR).all(|y| {
            (x - CLEAR..=x + CLEAR)
                .all(|x| source.get_pixel_checked(x, y).is_some_and(|p| p[3] == 255))
        })
    };
    // One step towards the inside, straight or, near a corner, diagonal.
    let inwards = |v: u32, from: u32, to: u32| {
        if v < from + STRIP {
            v + 1
        } else if v > to - STRIP {
            v - 1
        } else {
            v
        }
    };
    for y in y0..=y1 {
        for x in x0..=x1 {
            let inside =
                (x0 + STRIP..=x1 - STRIP).contains(&x) && (y0 + STRIP..=y1 - STRIP).contains(&y);
            if inside {
                continue;
            }
            let (mut fx, mut fy) = (x, y);
            for _ in 0..STRIP {
                if fx >= CLEAR && fy >= CLEAR && plain(fx, fy) {
                    img.put_pixel(x, y, *source.get_pixel(fx, fy));
                    break;
                }
                (fx, fy) = (inwards(fx, x0, x1), inwards(fy, y0, y1));
            }
        }
    }
}

/// Makes the plain white background around the product transparent.
///
/// A flood fill from the image border over near-white pixels finds the
/// background, so white parts enclosed by the product (keycaps) stay opaque.
/// Pixels along the product outline get partial alpha, with the white they
/// were blended with removed, for a smooth edge on any background.
pub(crate) fn remove_backdrop(img: &mut RgbaImage) {
    /// Minimum channel value of the studio background.
    const BACKDROP: u8 = 246;
    /// At or below this minimum channel value an edge pixel is fully product.
    const SOLID: f32 = 225.0;

    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    let index = |x: u32, y: u32| (y * w + x) as usize;
    let is_white = |p: &Rgba<u8>| p[0].min(p[1]).min(p[2]) >= BACKDROP;

    let mut background = vec![false; (w * h) as usize];
    let mut stack: Vec<(u32, u32)> = Vec::new();
    for x in 0..w {
        stack.push((x, 0));
        stack.push((x, h - 1));
    }
    for y in 0..h {
        stack.push((0, y));
        stack.push((w - 1, y));
    }
    while let Some((x, y)) = stack.pop() {
        let i = index(x, y);
        if background[i] || !is_white(img.get_pixel(x, y)) {
            continue;
        }
        background[i] = true;
        if x > 0 {
            stack.push((x - 1, y));
        }
        if x + 1 < w {
            stack.push((x + 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if y + 1 < h {
            stack.push((x, y + 1));
        }
    }

    for y in 0..h {
        for x in 0..w {
            if background[index(x, y)] {
                img.put_pixel(x, y, Rgba([255, 255, 255, 0]));
                continue;
            }
            let on_edge = (y.saturating_sub(1)..=(y + 1).min(h - 1)).any(|ny| {
                (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|nx| background[index(nx, ny)])
            });
            if !on_edge {
                continue;
            }
            let p = *img.get_pixel(x, y);
            let lightest = f32::from(p[0].min(p[1]).min(p[2]));
            let alpha = ((255.0 - lightest) / (255.0 - SOLID)).clamp(0.0, 1.0);
            if alpha < 0.05 {
                img.put_pixel(x, y, Rgba([255, 255, 255, 0]));
                continue;
            }
            // The pixel is product × alpha + white × (1 − alpha).
            let unblend =
                |c: u8| ((f32::from(c) - 255.0 * (1.0 - alpha)) / alpha).clamp(0.0, 255.0) as u8;
            img.put_pixel(
                x,
                y,
                Rgba([
                    unblend(p[0]),
                    unblend(p[1]),
                    unblend(p[2]),
                    (alpha * 255.0).round() as u8,
                ]),
            );
        }
    }
}

/// Maps normalised photo coordinates to screen points.
#[derive(Debug, Clone, Copy)]
pub struct Mapping {
    pub image_rect: Rect,
    crop: NormRect,
    aspect: f32,
}

impl Mapping {
    pub fn new(photo: &PhotoAsset, image_rect: Rect) -> Self {
        Self {
            image_rect,
            crop: photo.crop,
            aspect: photo.aspect(),
        }
    }

    pub fn point(&self, x: f32, y: f32) -> Pos2 {
        let r = self.image_rect;
        Pos2::new(
            r.min.x + (x - self.crop.x0) / self.crop.width() * r.width(),
            r.min.y + (y - self.crop.y0) / self.crop.height() * r.height(),
        )
    }

    pub fn rect(&self, n: &NormRect) -> Rect {
        Rect::from_min_max(self.point(n.x0, n.y0), self.point(n.x1, n.y1))
    }

    /// Screen length of a length given as a fraction of the photo width.
    pub fn width_len(&self, len: f32) -> f32 {
        len / self.crop.width() * self.image_rect.width()
    }

    /// Texture coordinates (normalised photo) of a screen rectangle.
    pub fn uv(&self, r: Rect) -> Rect {
        let i = self.image_rect;
        let to = |p: Pos2| {
            Pos2::new(
                self.crop.x0 + (p.x - i.min.x) / i.width() * self.crop.width(),
                self.crop.y0 + (p.y - i.min.y) / i.height() * self.crop.height(),
            )
        };
        Rect::from_min_max(to(r.min), to(r.max))
    }

    /// Screen bounding box of an element.
    pub fn bounds(&self, e: &Element) -> Rect {
        self.rect(&e.shape.bounds(self.aspect))
    }

    pub fn hit(&self, e: &Element, pos: Pos2) -> bool {
        match e.shape {
            Shape::Rounded { rect, .. } => self.rect(&rect).contains(pos),
            Shape::Circle { cx, cy, r } => self.point(cx, cy).distance(pos) <= self.width_len(r),
            Shape::Polygon(points) => inside(&self.polygon(points), pos),
        }
    }

    /// Screen corners of a polygon outline.
    pub fn polygon(&self, points: &[[f32; 2]]) -> Vec<Pos2> {
        points.iter().map(|[x, y]| self.point(*x, *y)).collect()
    }
}

/// Largest rectangle with the crop's proportions that fits in `area`, centred.
pub fn fit(photo: &PhotoAsset, area: Rect) -> Rect {
    let aspect = photo.crop_aspect();
    let mut size = Vec2::new(area.width(), area.width() / aspect);
    if size.y > area.height() {
        size = Vec2::new(area.height() * aspect, area.height());
    }
    Rect::from_center_size(area.center(), size)
}

/// What happened on the photo this frame.
pub struct PhotoResponse<'p> {
    pub response: Response,
    pub mapping: Mapping,
    /// Primary click.
    pub clicked: Option<&'p Element>,
    pub secondary_clicked: Option<&'p Element>,
}

/// See [`PhotoView::underlay`].
pub type Underlay<'a> = dyn Fn(&Painter, &Mapping) + 'a;

/// Options of one photo instance.
pub struct PhotoView<'a> {
    pub id_salt: &'a str,
    pub selected: Option<&'a str>,
    /// Elements that only react when this returns true; the others stay plain photo.
    pub interactive: &'a dyn Fn(&Element) -> bool,
    /// Show the element name next to the hovered element.
    pub hover_labels: bool,
    /// Present the hovered element with a line and a box, instead of the
    /// small name.
    pub callout: Option<Callout<'a>>,
    /// Elements outlined in the accent colour, at `marked_strength` (0..1,
    /// for fading): on the Fn layer, the keys it cannot remap, as the
    /// original app shows them. The rest of the photo stays as it is.
    pub marked: &'a [&'a str],
    pub marked_strength: f32,
    /// Drawn once over the photo before the per-element overlays: state
    /// that spills across elements (the glow of the key lights).
    pub underlay: Option<&'a Underlay<'a>>,
    /// This view is the page photo that flies to and from the home
    /// screen: hidden while it flies, and remembered as its landing place.
    /// A second view of the same device (the mouse from the side) is not:
    /// it fades with the page.
    pub flies: bool,
}

impl<'a> PhotoView<'a> {
    pub fn new(id_salt: &'a str) -> Self {
        Self {
            id_salt,
            selected: None,
            interactive: &|_| true,
            hover_labels: true,
            callout: None,
            marked: &[],
            marked_strength: 0.0,
            underlay: None,
            flies: true,
        }
    }

    /// Draws the photo inside `area` (fitted, centred), then calls `overlay` for
    /// every element so callers can add state (colours, badges) on top of the
    /// photo but under the hover and selection highlight.
    pub fn show<'p>(
        &self,
        ui: &mut egui::Ui,
        profile: &'p DeviceProfile,
        area: Rect,
        mut overlay: impl FnMut(&Painter, &Mapping, &Element),
    ) -> PhotoResponse<'p> {
        let photo = &profile.photo;
        let image_rect = fit(photo, area);
        let id = ui.scope_id().with(("photo-view", self.id_salt));
        let response = ui.interact(image_rect, id, Sense::click_and_drag());
        let mapping = Mapping::new(photo, image_rect);
        let hidden = self.flies && photo_hidden(ui.ctx());
        let mut painter = ui.painter_at(area);
        if hidden {
            painter.set_opacity(0.0);
        }

        // The cut-out, as on the home screen: the crop is the cut-out's own
        // frame, so the hotspots line up with it.
        let cut = cutout_texture(ui.ctx(), photo);
        // The whole photo is decoded only when there is no cut-out.
        let full = || texture(ui.ctx(), photo);
        match cut.map(Ok).or_else(|| full().map(Err)) {
            Some(Ok(_)) if hidden => remember_page_photo(ui.ctx(), image_rect),
            _ if hidden => {}
            Some(Ok(cut)) => {
                egui::Image::from_texture(&cut.texture).paint_at(ui, image_rect);
                if self.flies {
                    remember_page_photo(ui.ctx(), image_rect);
                }
            }
            Some(Err(tex)) => paint_photo(ui, &tex, photo, image_rect),
            None => {
                painter.rect_filled(image_rect, 8.0, ui.visuals().faint_bg_color);
                painter.text(
                    image_rect.center(),
                    Align2::CENTER_CENTER,
                    tr(
                        "Fotografia ufficiale non disponibile",
                        "Official photo not available",
                    ),
                    FontId::proportional(14.0),
                    ui.visuals().weak_text_color(),
                );
            }
        }

        if let Some(underlay) = self.underlay {
            underlay(&painter, &mapping);
        }

        let interactive = |e: &&Element| (self.interactive)(e);
        let pointer = response.hover_pos();
        let hovered = pointer.and_then(|pos| {
            profile
                .elements
                .iter()
                .filter(interactive)
                .find(|e| mapping.hit(e, pos))
        });
        let at_pointer = || {
            response.interact_pointer_pos().and_then(|pos| {
                profile
                    .elements
                    .iter()
                    .filter(interactive)
                    .find(|e| mapping.hit(e, pos))
            })
        };
        let clicked = if response.clicked() {
            at_pointer()
        } else {
            None
        };
        let secondary_clicked = if response.secondary_clicked() {
            at_pointer()
        } else {
            None
        };

        for e in &profile.elements {
            overlay(&painter, &mapping, e);
        }

        let accent = crate::theme::palette(ui).accent;
        if self.marked_strength > 0.0 {
            for e in self.marked.iter().filter_map(|id| profile.element(id)) {
                highlight(&painter, &mapping, e, accent, self.marked_strength, false);
            }
        }
        let ctx = ui.ctx().clone();
        for e in profile.elements.iter().filter(interactive) {
            let is_hovered = hovered.is_some_and(|h| h.id == e.id);
            let is_selected = self.selected == Some(e.id);
            // The box stays on the selected one, unless another is pointed at.
            let shown = is_hovered || (self.callout.is_some() && is_selected && hovered.is_none());
            let time = match (&self.callout, shown) {
                (None, _) => FADE,
                (Some(_), true) => callout::IN,
                (Some(_), false) => callout::OUT,
            };
            let t = ctx.animate_bool_with_time(id.with(e.id), shown, crate::theme::anim(time));
            if is_selected {
                highlight(&painter, &mapping, e, accent, 1.0, true);
            }
            if let Some(callout) = &self.callout {
                if t > 0.0 && !hidden {
                    let others: Vec<_> = profile.elements.iter().filter(|o| o.id != e.id).collect();
                    let under = (!is_selected).then_some(&painter);
                    callout.paint(ui, under, &mapping, e, &others, t);
                }
            } else if !is_selected && t > 0.0 {
                highlight(&painter, &mapping, e, accent, t, false);
            }
        }

        if let Some(e) = hovered {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            if self.hover_labels && self.callout.is_none() {
                label_chip(ui, &mapping, e, area);
            }
        }

        PhotoResponse {
            response,
            mapping,
            clicked,
            secondary_clicked,
        }
    }
}

/// Enlarged view of one element, cut from the photo: the element in the
/// middle, part of its surroundings for context, the selection outline on
/// top. `overlay` draws state on the element (the LCD picture, a key's
/// colour) under the outline.
pub fn zoom(
    ui: &mut egui::Ui,
    profile: &DeviceProfile,
    e: &Element,
    height: f32,
    overlay: impl FnOnce(&Painter, &Mapping, &Element),
) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let photo = &profile.photo;
    let view = zoom_view(photo, e, rect.width() / rect.height().max(1.0));
    let radius = CornerRadius::same(10);
    if photo.body_radius.is_none() {
        // A product that is not a rectangle (a mouse): its cut-out, without
        // the studio background, only where the view overlaps it.
        let Some(cut) = cutout_texture(ui.ctx(), photo) else {
            return;
        };
        let c = photo.crop;
        let shown = NormRect {
            x0: view.x0.max(c.x0),
            y0: view.y0.max(c.y0),
            x1: view.x1.min(c.x1),
            y1: view.y1.min(c.y1),
        };
        if shown.width() > 0.0 && shown.height() > 0.0 {
            let at = |x: f32, y: f32| {
                Pos2::new(
                    rect.min.x + (x - view.x0) / view.width() * rect.width(),
                    rect.min.y + (y - view.y0) / view.height() * rect.height(),
                )
            };
            let uv = |x: f32, y: f32| Pos2::new((x - c.x0) / c.width(), (y - c.y0) / c.height());
            ui.painter().with_clip_rect(rect).image(
                cut.texture.id(),
                Rect::from_min_max(at(shown.x0, shown.y0), at(shown.x1, shown.y1)),
                Rect::from_min_max(uv(shown.x0, shown.y0), uv(shown.x1, shown.y1)),
                Color32::WHITE,
            );
        }
    } else {
        let Some(tex) = texture(ui.ctx(), photo) else {
            return;
        };
        let uv = Rect::from_min_max(Pos2::new(view.x0, view.y0), Pos2::new(view.x1, view.y1));
        egui::Image::from_texture((tex.id(), rect.size()))
            .uv(uv)
            .corner_radius(radius)
            .paint_at(ui, rect);
    }

    let m = Mapping {
        image_rect: rect,
        crop: view,
        aspect: photo.aspect(),
    };
    let painter = ui.painter_at(rect);
    overlay(&painter, &m, e);
    let p = crate::theme::palette(ui);
    highlight(&painter, &m, e, p.accent, 1.0, true);
    ui.painter()
        .rect_stroke(rect, radius, Stroke::new(1.0, p.border), StrokeKind::Inside);
}

/// Part of the photo shown by [`zoom`], in normalised coordinates: the
/// element takes about half the height (or 40 % of the width), centred,
/// moved back inside the product crop near its edges.
fn zoom_view(photo: &PhotoAsset, e: &Element, view_aspect: f32) -> NormRect {
    let [pw, ph] = photo.size.map(|v| v as f32);
    let b = e.shape.bounds(photo.aspect());
    let (ew, eh) = (b.width() * pw, b.height() * ph);
    let view_h = (eh / 0.5).max(ew / 0.4 / view_aspect);
    let view_w = view_h * view_aspect;
    let place = |centre: f32, size: f32, lo: f32, hi: f32| {
        if size >= hi - lo {
            centre - size / 2.0
        } else {
            (centre - size / 2.0).clamp(lo, hi - size)
        }
    };
    let x0 = place(
        (b.x0 + b.x1) / 2.0 * pw,
        view_w,
        photo.crop.x0 * pw,
        photo.crop.x1 * pw,
    );
    let y0 = place(
        (b.y0 + b.y1) / 2.0 * ph,
        view_h,
        photo.crop.y0 * ph,
        photo.crop.y1 * ph,
    );
    NormRect {
        x0: x0 / pw,
        y0: y0 / ph,
        x1: (x0 + view_w) / pw,
        y1: (y0 + view_h) / ph,
    }
}

/// Light coming out from under a key: a soft halo of `color` around the
/// keycap, strongest in the gaps between keys. Draw every glow first, then
/// the caps with [`paint_lit_cap`], so a glow never covers a neighbour.
pub fn paint_glow(painter: &Painter, m: &Mapping, e: &Element, color: Color32) {
    let Shape::Rounded { rect, radius } = e.shape else {
        return;
    };
    let r = m.rect(&rect);
    let h = r.height().min(r.width());
    let cr = CornerRadius::from(m.width_len(radius).clamp(1.0, 12.0));
    painter.add(
        egui::Shadow {
            offset: [0, (h * 0.06).round() as i8],
            blur: (h * 0.55).clamp(4.0, 60.0) as u8,
            spread: (h * 0.06).clamp(1.0, 8.0) as u8,
            color,
        }
        .as_shape(r, cr),
    );
}

/// The keycap redrawn from the photo over its glow, with the light it lets
/// through: a faint wash of `color`, rising from its lower edge.
pub fn paint_lit_cap(
    painter: &Painter,
    tex: egui::TextureId,
    m: &Mapping,
    e: &Element,
    color: Color32,
) {
    let Shape::Rounded { rect, radius } = e.shape else {
        return;
    };
    let r = m.rect(&rect);
    let cr = CornerRadius::from(m.width_len(radius).clamp(1.0, 12.0));
    painter.add(egui::epaint::RectShape::filled(r, cr, Color32::WHITE).with_texture(tex, m.uv(r)));
    // Vertical wash: clear at the top of the cap, tinted at its foot.
    let wash = r.shrink(1.0);
    let mut mesh = egui::Mesh::default();
    let top = Color32::TRANSPARENT;
    let foot = color.gamma_multiply(0.30);
    mesh.colored_vertex(wash.left_top(), top);
    mesh.colored_vertex(wash.right_top(), top);
    mesh.colored_vertex(wash.right_bottom(), foot);
    mesh.colored_vertex(wash.left_bottom(), foot);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// Draws a 128×128 picture into a display element: square, centred, on
/// the black glass, as the TFT would show it.
pub fn paint_screen(painter: &Painter, m: &Mapping, e: &Element, screen: Screen) {
    let glass = m.bounds(e);
    let side = glass.width().min(glass.height()) * 0.92;
    let image = Rect::from_center_size(glass.center(), Vec2::splat(side));
    let radius = CornerRadius::from((glass.height() * 0.06).clamp(1.0, 6.0));
    painter.rect_filled(glass, radius, Color32::BLACK);
    paint_screen_content(painter, image, screen);
}

/// [`paint_screen`] on a device leaning after the pointer.
pub fn paint_leaning_screen(
    painter: &Painter,
    m: &Mapping,
    e: &Element,
    screen: Screen,
    tilt: crate::tilt::Tilt,
) {
    let glass = m.bounds(e);
    let side = glass.width().min(glass.height()) * 0.92;
    let picture = match screen {
        Screen::Picture(tex) => Some((
            tex,
            Rect::from_center_size(glass.center(), Vec2::splat(side)),
        )),
        Screen::Empty => None,
    };
    if !tilt.screen(painter, m.image_rect, glass, picture) {
        paint_screen(painter, m, e, screen);
    }
}

/// The custom picture of the TFT display, for the previews: a frame of the
/// loaded or last set image or GIF, or none known (black screen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Picture(egui::TextureId),
    Empty,
}

/// Draws the 128×128 screen content into the square `rect`.
pub fn paint_screen_content(painter: &Painter, rect: Rect, screen: Screen) {
    match screen {
        Screen::Picture(tex) => {
            painter.image(
                tex,
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        Screen::Empty => {}
    }
}

/// Draws an element's outline. `strength` fades hover in and out.
fn highlight(
    painter: &Painter,
    m: &Mapping,
    e: &Element,
    accent: Color32,
    strength: f32,
    selected: bool,
) {
    let fill_alpha = if selected { 0.16 } else { 0.10 } * strength;
    let fill = accent.gamma_multiply(fill_alpha);
    let stroke = Stroke::new(
        if selected { 2.5 } else { 1.5 },
        accent.gamma_multiply(strength),
    );
    match e.shape {
        Shape::Rounded { rect, radius } => {
            let r = m.rect(&rect);
            let cr = CornerRadius::from(m.width_len(radius).clamp(1.0, 12.0));
            if selected {
                // Soft outer glow so the selection reads on light and dark keycaps.
                painter.rect_stroke(
                    r.expand(2.5),
                    cr,
                    Stroke::new(3.0, accent.gamma_multiply(0.35)),
                    StrokeKind::Outside,
                );
            }
            painter.rect(r, cr, fill, stroke, StrokeKind::Inside);
        }
        Shape::Circle { cx, cy, r } => {
            let c = m.point(cx, cy);
            let radius = m.width_len(r);
            if selected {
                painter.circle_stroke(
                    c,
                    radius + 3.5,
                    Stroke::new(3.0, accent.gamma_multiply(0.35)),
                );
            }
            painter.circle(c, radius, fill, stroke);
        }
        Shape::Polygon(points) => {
            let corners = m.polygon(points);
            painter.add(fill_polygon(&corners, fill));
            if selected {
                painter.add(egui::Shape::closed_line(
                    corners.clone(),
                    Stroke::new(5.0, accent.gamma_multiply(0.30)),
                ));
            }
            painter.add(egui::Shape::closed_line(corners, stroke));
        }
    }
}

/// Even-odd test: is `p` inside the outline?
pub(crate) fn inside(corners: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    let mut j = corners.len().wrapping_sub(1);
    for (i, a) in corners.iter().enumerate() {
        let b = corners[j];
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// A filled outline, concave or not, cut into triangles by ear clipping.
pub(super) fn fill_polygon(corners: &[Pos2], color: Color32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    for c in corners {
        mesh.colored_vertex(*c, color);
    }
    let area: f32 = (0..corners.len())
        .map(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b - a).x * (c - a).y - (b - a).y * (c - a).x;
    let mut left: Vec<usize> = (0..corners.len()).collect();
    let mut guard = 0;
    while left.len() > 3 && guard < corners.len() * corners.len() {
        guard += 1;
        let n = left.len();
        let ear = (0..n).find(|&k| {
            let (a, b, c) = (
                corners[left[(k + n - 1) % n]],
                corners[left[k]],
                corners[left[(k + 1) % n]],
            );
            // Convex corner, with no other corner inside its triangle.
            cross(a, b, c) * area.signum() > 0.0
                && !left.iter().any(|&o| {
                    let p = corners[o];
                    p != a && p != b && p != c && inside(&[a, b, c], p)
                })
        });
        let Some(k) = ear else { break };
        mesh.add_triangle(
            left[(k + n - 1) % n] as u32,
            left[k] as u32,
            left[(k + 1) % n] as u32,
        );
        left.remove(k);
    }
    if left.len() == 3 {
        mesh.add_triangle(left[0] as u32, left[1] as u32, left[2] as u32);
    }
    mesh
}

/// Small name tag above the hovered element, drawn on top of everything.
fn label_chip(ui: &egui::Ui, m: &Mapping, e: &Element, clip: Rect) {
    let painter = ui
        .ctx()
        .layer_painter(LayerId::new(Order::Tooltip, Id::unique("photo-label")))
        .with_clip_rect(clip.expand(40.0));
    let font = FontId::proportional(12.5);
    let galley = painter.layout_no_wrap(e.label().to_owned(), font, crate::theme::palette(ui).text);
    let b = m.bounds(e);
    let size = galley.size() + Vec2::new(14.0, 6.0);
    let mut pos = Pos2::new(b.center().x - size.x / 2.0, b.min.y - size.y - 4.0);
    if pos.y < clip.min.y {
        pos.y = b.max.y + 4.0;
    }
    pos.x = pos
        .x
        .clamp(clip.min.x, (clip.max.x - size.x).max(clip.min.x));
    let chip = Rect::from_min_size(pos, size);
    let p = crate::theme::palette(ui);
    painter.rect(
        chip,
        6.0,
        p.surface,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    painter.galley(chip.min + Vec2::new(7.0, 3.0), galley, p.text);
}

/// The cropped photo with softly rounded corners.
fn paint_photo(ui: &egui::Ui, tex: &TextureHandle, photo: &PhotoAsset, rect: Rect) {
    let uv = Rect::from_min_max(
        Pos2::new(photo.crop.x0, photo.crop.y0),
        Pos2::new(photo.crop.x1, photo.crop.y1),
    );
    let radius = (rect.width() * 0.006).clamp(2.0, 10.0);
    egui::Image::from_texture(tex)
        .uv(uv)
        .corner_radius(radius)
        .paint_at(ui, rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::ajazz::ak820_pro::photo::PROFILE;

    #[test]
    fn zoom_view_frames_every_element_inside_the_product() {
        let photo = &PROFILE.photo;
        let eps = 1e-4;
        for e in &PROFILE.elements {
            let v = zoom_view(photo, e, 2.3);
            let b = e.shape.bounds(photo.aspect());
            assert!(v.contains(&b), "{} not fully in its preview", e.id);
            assert!(
                v.x0 >= photo.crop.x0 - eps && v.x1 <= photo.crop.x1 + eps,
                "{} preview leaves the product horizontally",
                e.id
            );
            assert!(
                v.y0 >= photo.crop.y0 - eps && v.y1 <= photo.crop.y1 + eps,
                "{} preview leaves the product vertically",
                e.id
            );
        }
    }

    fn mapping_for(area: Rect) -> Mapping {
        Mapping::new(&PROFILE.photo, fit(&PROFILE.photo, area))
    }

    #[test]
    fn fit_keeps_the_crop_proportions() {
        let photo = &PROFILE.photo;
        for area in [
            Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 300.0)),
            Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(500.0, 900.0)),
        ] {
            let r = fit(photo, area);
            assert!((r.width() / r.height() - photo.crop_aspect()).abs() < 1e-3);
            assert!(area.expand(0.01).contains_rect(r));
        }
    }

    #[test]
    fn hotspots_scale_with_the_drawn_photo() {
        // The same element covers the same fraction of the photo at any size
        // (window resize, DPI change): proportional mapping, no absolute offsets.
        let small = mapping_for(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 400.0)));
        let large = mapping_for(Rect::from_min_size(
            Pos2::new(37.0, 11.0),
            Vec2::new(1800.0, 1200.0),
        ));
        for e in &PROFILE.elements {
            let a = small.bounds(e);
            let b = large.bounds(e);
            let rel = |m: &Mapping, r: Rect| {
                let i = m.image_rect;
                (
                    (r.min.x - i.min.x) / i.width(),
                    (r.min.y - i.min.y) / i.height(),
                    r.width() / i.width(),
                    r.height() / i.height(),
                )
            };
            let (ra, rb) = (rel(&small, a), rel(&large, b));
            assert!(
                (ra.0 - rb.0).abs() < 1e-4 && (ra.1 - rb.1).abs() < 1e-4,
                "{}",
                e.id
            );
            assert!(
                (ra.2 - rb.2).abs() < 1e-4 && (ra.3 - rb.3).abs() < 1e-4,
                "{}",
                e.id
            );
        }
    }

    #[test]
    fn every_element_is_hit_at_its_centre_and_only_there() {
        let m = mapping_for(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 500.0)));
        for e in &PROFILE.elements {
            let centre = m.bounds(e).center();
            let hits: Vec<_> = PROFILE
                .elements
                .iter()
                .filter(|o| m.hit(o, centre))
                .map(|o| o.id)
                .collect();
            assert_eq!(hits, [e.id]);
        }
    }

    #[test]
    fn knob_hotspot_is_round() {
        let m = mapping_for(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 500.0)));
        let knob = PROFILE.element("knob").unwrap();
        let b = m.bounds(knob);
        // The bounding-box corner is outside the circle.
        assert!(!m.hit(knob, b.min + Vec2::splat(1.0)));
        assert!((b.width() - b.height()).abs() < 0.5);
    }

    #[test]
    fn backdrop_removal_keeps_enclosed_white() {
        // White 20×20 image with a grey frame (5..15) whose inside is white,
        // like a white keycap inside the keyboard case.
        let mut img = RgbaImage::from_pixel(20, 20, Rgba([255, 255, 255, 255]));
        for y in 5..15 {
            for x in 5..15 {
                let frame = x == 5 || x == 14 || y == 5 || y == 14;
                if frame {
                    img.put_pixel(x, y, Rgba([200, 200, 205, 255]));
                }
            }
        }
        remove_backdrop(&mut img);
        assert_eq!(img.get_pixel(0, 0)[3], 0, "outside is transparent");
        assert_eq!(
            img.get_pixel(4, 10)[3],
            0,
            "outside next to the frame is transparent"
        );
        assert_eq!(img.get_pixel(5, 10)[3], 255, "the frame is opaque");
        assert_eq!(img.get_pixel(10, 10)[3], 255, "enclosed white stays opaque");
    }

    /// A body that is not quite straight leaves no background on its outline.
    #[test]
    fn a_crooked_body_has_no_white_along_its_sides() {
        let dark = Rgba([20, 20, 20, 255]);
        let mut img = RgbaImage::from_pixel(300, 200, Rgba([255; 4]));
        for x in 40..260 {
            for y in 50..150 + x / 60 {
                img.put_pixel(x, y, dark);
            }
        }
        let (cut, _) = cutout(&mut img, Some(5.0)).unwrap();
        assert!(cut.pixels().all(|p| p[3] == 0 || p[0] < 60));
    }

    #[test]
    fn official_photo_cutout_keeps_the_keyboard() {
        let mut full = image::load_from_memory(PROFILE.photo.bytes)
            .unwrap()
            .to_rgba8();
        let (cut, _) = cutout(&mut full, PROFILE.photo.body_radius).expect("product found");
        let (cw, ch) = cut.dimensions();
        assert_eq!(cut.get_pixel(0, 0)[3], 0, "corner background removed");
        assert_eq!(
            cut.get_pixel(cw / 2, ch / 2)[3],
            255,
            "keyboard centre opaque"
        );
        // The product bounds match the measured crop of the photo (± a few %).
        let crop = &PROFILE.photo.crop;
        let expected = crop.width() * 1600.0;
        assert!(
            (cw as f32 - expected).abs() / expected < 0.06,
            "width {cw} vs {expected}"
        );
        let opaque = cut.pixels().filter(|p| p[3] == 255).count() as f32;
        let share = opaque / (cw * ch) as f32;
        assert!(share > 0.95, "opaque share {share}");
        // Clean outline: along a side, the edge is on the same column in
        // every row (no JPEG ragging).
        let edge_at = |y: u32| (0..cw).find(|&x| cut.get_pixel(x, y)[3] == 255);
        let edges: Vec<_> = (ch / 4..3 * ch / 4).step_by(7).map(edge_at).collect();
        assert!(
            edges.windows(2).all(|w| w[0] == w[1]),
            "ragged left edge {edges:?}"
        );
    }
}
