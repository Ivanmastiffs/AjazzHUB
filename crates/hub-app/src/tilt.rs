//! The device on the home screen leaning after the pointer, in perspective.
//!
//! Only how the photo is drawn: at rest it is the plain photo, pixel for
//! pixel. Leaning, it is drawn on a grid whose points are turned in space. A
//! keyboard is a slab with sides; a mouse has a rounded back, so its middle
//! moves more than its outline and it does not look like a card. A headset
//! turns as one stiff piece, one ear cup nearer than the other.

use eframe::egui::{self, Color32, Id, Mesh, Painter, Pos2, Rect, Shape, TextureId, Vec2, pos2};

/// Largest lean, radians: sideways, and up or down.
const MAX: Vec2 = Vec2::new(0.24, 0.17);
/// How fast the lean follows the pointer, per second.
const SPEED: f32 = 7.0;
/// Distance of the eye, in sizes of the photo.
const EYE: f32 = 1.8;
/// Height of a mouse's back and thickness of a keyboard, in the photo's
/// longer and shorter side.
const BACK: f32 = 0.16;
const THICKNESS: f32 = 0.10;
/// Copies of the outline that make the sides of a keyboard.
const SIDES: usize = 10;
const GRID: usize = 24;
/// The headset's parts are smaller than a mouse.
const FINE_GRID: usize = 56;

/// What is leaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Body {
    /// Flat on top, with straight sides (a keyboard).
    Slab,
    /// A rounded back (a mouse).
    Rounded,
    /// Two ear cups and a band, seen from three quarters as in the photo of
    /// the G435.
    Headset,
}

/// Lean in radians: x sideways, y up or down. The side under the pointer
/// goes away from the viewer.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tilt(Vec2);

fn memory() -> Id {
    Id::unique("device-tilt")
}

/// Moves the lean towards the pointer over `stage`; call once per frame.
/// Without a pointer, or with animations off, the device goes back straight.
pub fn follow(ctx: &egui::Context, stage: Rect) -> Tilt {
    let now = current(ctx);
    let on = crate::theme::animations();
    let target = ctx
        .input(|i| i.pointer.hover_pos())
        .filter(|_| on)
        .map_or(Tilt::default(), |p| towards(stage, p));
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let left = target.0 - now.0;
    let next = if !on || left.length() < 0.0005 {
        target
    } else {
        ctx.request_repaint();
        Tilt(now.0 + left * (1.0 - (-SPEED * dt).exp()))
    };
    ctx.data_mut(|d| d.insert_temp(memory(), next));
    next
}

/// The lean of the last frame that had the home screen.
pub fn current(ctx: &egui::Context) -> Tilt {
    ctx.data(|d| d.get_temp(memory())).unwrap_or_default()
}

fn towards(stage: Rect, pointer: Pos2) -> Tilt {
    let half = stage.size().max(Vec2::splat(1.0)) / 2.0;
    let at = (pointer - stage.center()) / half;
    Tilt(at.clamp(Vec2::splat(-1.0), Vec2::splat(1.0)) * MAX)
}

/// Words on a device.
pub struct Print {
    pub text: String,
    pub size: f32,
    pub colour: Color32,
}

impl Tilt {
    pub fn scaled(self, by: f32) -> Self {
        Self(self.0 * by)
    }

    fn is_flat(self) -> bool {
        self.0.length() < 0.0005
    }

    /// Where a point of the photo drawn in `rect`, `z` towards the viewer,
    /// is seen. Without lean every point stays where it is, whatever its `z`.
    fn project(self, rect: Rect, p: Pos2, z: f32) -> Pos2 {
        let v = p - rect.center();
        let (sx, cx) = self.0.x.sin_cos();
        let (sy, cy) = self.0.y.sin_cos();
        let (x, z1) = (v.x * cx + z * sx, z * cx - v.x * sx);
        let (y, z2) = (v.y * cy + z1 * sy, z1 * cy - v.y * sy);
        let eye = rect.size().max_elem() * EYE;
        rect.center() + Vec2::new(x, y) * (eye / (eye - (z2 - z)))
    }

    /// Draws `part` of the photo in `rect` with a texture, turned in space.
    fn grid(
        self,
        rect: Rect,
        part: Rect,
        texture: TextureId,
        color: Color32,
        height: impl Fn(Vec2) -> f32,
    ) -> Mesh {
        self.cells(rect, part, GRID, texture, color, height)
    }

    /// The same, in as many cells a side as asked.
    fn cells(
        self,
        rect: Rect,
        part: Rect,
        cells: usize,
        texture: TextureId,
        color: Color32,
        height: impl Fn(Vec2) -> f32,
    ) -> Mesh {
        let mut mesh = Mesh::with_texture(texture);
        let n = cells as u32 + 1;
        for j in 0..n {
            for i in 0..n {
                let uv = Vec2::new(i as f32, j as f32) / cells as f32;
                let p = part.min + uv * part.size();
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: self.project(rect, p, height(uv)),
                    uv: if texture == TextureId::default() {
                        egui::epaint::WHITE_UV
                    } else {
                        uv.to_pos2()
                    },
                    color,
                });
                if i > 0 && j > 0 {
                    let k = j * n + i;
                    mesh.add_triangle(k - n - 1, k - n, k);
                    mesh.add_triangle(k - n - 1, k, k - 1);
                }
            }
        }
        mesh
    }

    /// The device's cut-out photo. `sides` leaves out a keyboard's sides
    /// while the photo is see-through, as they would show through it.
    pub fn photo(
        self,
        painter: &Painter,
        texture: TextureId,
        rect: Rect,
        body: Body,
        sides: bool,
        tint: Color32,
    ) {
        if self.is_flat() {
            let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            painter.image(texture, rect, all, tint);
            return;
        }
        match body {
            Body::Slab => {
                let depth = rect.size().min_elem() * THICKNESS;
                if sides {
                    for k in (1..=SIDES).rev() {
                        let back = k as f32 / SIDES as f32;
                        // Darker towards the desk.
                        let shade = tint.lerp_to_gamma(Color32::BLACK, 0.45 + 0.3 * back);
                        painter.add(Shape::mesh(
                            self.grid(rect, rect, texture, shade, |_| -depth * back),
                        ));
                    }
                }
                painter.add(Shape::mesh(self.grid(rect, rect, texture, tint, |_| 0.0)));
            }
            Body::Rounded => {
                let top = rect.size().max_elem() * BACK;
                painter.add(Shape::mesh(
                    self.grid(rect, rect, texture, tint, |uv| top * back(uv)),
                ));
            }
            Body::Headset => {
                let side = rect.size().max_elem();
                let height = |uv| side * headset(uv);
                let mesh = self.cells(rect, rect, FINE_GRID, texture, tint, height);
                painter.add(Shape::mesh(mesh));
            }
        }
    }

    /// A small picture lying on the device drawn in `rect`: `uv` of the
    /// texture in `part`.
    pub fn image(
        self,
        painter: &Painter,
        texture: TextureId,
        [rect, part]: [Rect; 2],
        uv: Rect,
        tint: Color32,
    ) {
        if self.is_flat() {
            painter.image(texture, part, uv, tint);
            return;
        }
        let mut mesh = self.cells(rect, part, 2, texture, tint, |_| 0.0);
        for vertex in &mut mesh.vertices {
            vertex.uv = uv.min + vertex.uv.to_vec2() * uv.size();
        }
        painter.add(Shape::mesh(mesh));
    }

    /// Words written on the device drawn in `rect`, centred in `at`.
    pub fn text(self, painter: &Painter, rect: Rect, at: Pos2, text: Print) {
        let size = text.size;
        let colour = text.colour;
        let galley = painter.layout_no_wrap(text.text, egui::FontId::proportional(size), colour);
        let corner = at - galley.size() / 2.0;
        if self.is_flat() {
            painter.galley(corner, galley, colour);
            return;
        }
        // The glyphs of the font end exactly where the letter does: leaning,
        // their edges would cut it. So the words are a picture with room
        // around them.
        let small = size * painter.pixels_per_point() < SMALL;
        let Some(words) = written(painter.ctx(), galley.text(), small) else {
            return;
        };
        let part = Rect::from_center_size(at, words.resolution_vec2() * (size / WRITTEN));
        let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        self.image(painter, words.id(), [rect, part], all, colour);
    }

    /// The content of a keyboard's display: `glass` in black with the
    /// `picture` on it, both on the leaning photo drawn in `rect`. False
    /// without lean: nothing drawn.
    pub fn screen(
        self,
        painter: &Painter,
        rect: Rect,
        glass: Rect,
        picture: Option<(TextureId, Rect)>,
    ) -> bool {
        if self.is_flat() {
            return false;
        }
        let flat = |_| 0.0;
        let black = self.grid(rect, glass, TextureId::default(), Color32::BLACK, flat);
        painter.add(Shape::mesh(black));
        if let Some((texture, at)) = picture {
            painter.add(Shape::mesh(self.grid(
                rect,
                at,
                texture,
                Color32::WHITE,
                flat,
            )));
        }
        true
    }
}

/// Size of the letters in the pictures of words, and the room around them,
/// in pixels. Large, as they are only made smaller.
const WRITTEN: f32 = 48.0;
const ROOM: usize = 12;
/// Below this, in pixels, the font draws its lines a whole pixel wide:
/// thinner ones would look paler than on the device at rest.
const SMALL: f32 = 14.0;

/// `text` in white, written once and kept.
fn written(ctx: &egui::Context, text: &str, bold: bool) -> Option<egui::TextureHandle> {
    let id = Id::unique(("words-on-device", text, bold));
    if let Some(cached) = ctx.data(|d| d.get_temp(id)) {
        return Some(cached);
    }
    let options = egui::TextureOptions {
        mipmap_mode: Some(egui::TextureFilter::Linear),
        ..egui::TextureOptions::LINEAR
    };
    let mut image = write(ctx, text)?;
    if bold {
        image = thicker(&image);
    }
    let words = ctx.load_texture("words", image, options);
    ctx.data_mut(|d| d.insert_temp(id, words.clone()));
    Some(words)
}

/// The same words with their lines a pixel wider on each side.
fn thicker(words: &egui::ColorImage) -> egui::ColorImage {
    let [w, h] = words.resolution();
    let pixels = (0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        let near = [
            (x, y),
            (x.saturating_sub(1), y),
            ((x + 1).min(w - 1), y),
            (x, y.saturating_sub(1)),
            (x, (y + 1).min(h - 1)),
        ];
        let near = near.map(|(x, y)| words.pixels()[y * w + x]);
        near.into_iter().max_by_key(|c| c.a()).unwrap_or_default()
    });
    egui::ColorImage::new([w, h], pixels.collect())
}

/// The letters taken one by one from the font's own picture.
fn write(ctx: &egui::Context, text: &str) -> Option<egui::ColorImage> {
    let scale = ctx.pixels_per_point();
    let font = egui::FontId::proportional(WRITTEN / scale);
    let (galley, letters) = ctx.fonts_mut(|f| {
        let galley = f.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
        (galley, f.image())
    });
    let [w, h] = [galley.size().x, galley.size().y].map(|s| (s * scale).ceil() as usize + 2 * ROOM);
    let from_w = letters.resolution()[0];
    let mut pixels = vec![Color32::TRANSPARENT; w * h];
    for row in &galley.rows {
        for corners in row.visuals.mesh.vertices.as_chunks::<4>().0 {
            let [first, last] = [&corners[0], &corners[3]];
            let to = (row.pos + first.pos.to_vec2()) * scale + Vec2::splat(ROOM as f32);
            let [left, top] = [first.uv.x as usize, first.uv.y as usize];
            for y in top..last.uv.y as usize {
                for x in left..last.uv.x as usize {
                    let at = to.round() + Vec2::new((x - left) as f32, (y - top) as f32);
                    if at.x < 0.0 || at.x >= w as f32 || at.y < 0.0 || at.y >= h as f32 {
                        continue;
                    }
                    let letter = letters.pixels().get(y * from_w + x)?;
                    let pixel = &mut pixels[at.y as usize * w + at.x as usize];
                    if letter.a() > pixel.a() {
                        *pixel = *letter;
                    }
                }
            }
        }
    }
    Some(egui::ColorImage::new([w, h], pixels))
}

/// Height of a mouse's back over its outline, 0 to 1, at `uv` in the photo:
/// round across, longer and flatter from front to rear.
fn back(uv: Vec2) -> f32 {
    let c = uv * 2.0 - Vec2::splat(1.0);
    (1.0 - c.x * c.x).max(0.0) * (1.0 - c.y.powi(4)).max(0.0)
}

/// How near a point of the headset is, in its longer side, at `uv` in its
/// photo: it stands askew, its left side nearer and its band a little
/// behind, and the cups are slightly round. Only gentle slopes: a steep one
/// stretches that part of the photo, and the headset looks made of rubber.
fn headset(uv: Vec2) -> f32 {
    // Round: 1 in the middle, 0 from its outline on.
    let round = |centre: Vec2, radius: Vec2| {
        let left = (1.0 - ((uv - centre) / radius).length_sq()).max(0.0);
        left * left
    };
    let askew = 0.26 * (0.5 - uv.x) + 0.10 * (uv.y - 0.5);
    let near = round(Vec2::new(0.30, 0.68), Vec2::new(0.48, 0.48));
    let far = round(Vec2::new(0.78, 0.70), Vec2::new(0.42, 0.44));
    askew + 0.050 * near + 0.030 * far
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The left cup is nearest and the band behind the cups; leaning as far
    /// as it goes, no part of the photo is stretched or squeezed much more
    /// than the rest.
    #[test]
    fn a_headset_turns_as_one_stiff_piece() {
        let at = |x, y| headset(Vec2::new(x, y));
        let (left, right, band) = (at(0.30, 0.68), at(0.85, 0.70), at(0.55, 0.05));
        assert!(left > right + 0.1 && left > band + 0.1);
        let rect = photo(Vec2::new(812.0, 966.0));
        let steps = || (0..20).map(|k| k as f32 / 20.0);
        for lean in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let tilt = Tilt(Vec2::from(lean) * MAX);
            let seen = |uv: Vec2| {
                let z = rect.size().max_elem() * headset(uv);
                tilt.project(rect, rect.min + uv * rect.size(), z)
            };
            for (x, y) in steps().flat_map(|x| steps().map(move |y| (x, y))) {
                let [a, b, c] = [(0.0, 0.0), (0.05, 0.0), (0.0, 0.05)]
                    .map(|(dx, dy)| seen(Vec2::new(x + dx, y + dy)));
                let across = (b.x - a.x) / (0.05 * rect.width());
                let down = (c.y - a.y) / (0.05 * rect.height());
                for size in [across, down] {
                    assert!((0.78..1.24).contains(&size), "{lean:?} {x} {y}: {size}");
                }
            }
        }
    }

    const STAGE: Rect = Rect {
        min: Pos2::ZERO,
        max: Pos2::new(1200.0, 700.0),
    };

    fn photo(size: Vec2) -> Rect {
        Rect::from_center_size(STAGE.center(), size)
    }

    #[test]
    fn straight_with_the_pointer_in_the_middle() {
        let tilt = towards(STAGE, STAGE.center());
        assert!(tilt.is_flat());
        let r = photo(Vec2::new(180.0, 320.0));
        for z in [-30.0, 0.0, 50.0] {
            for p in [r.min, r.center_top(), r.max] {
                assert!(tilt.project(r, p, z).distance(p) < 0.01);
            }
        }
    }

    #[test]
    fn the_side_under_the_pointer_goes_away() {
        let r = photo(Vec2::new(800.0, 310.0));
        let height = |t: Tilt, top: Pos2, bottom: Pos2| {
            t.project(r, bottom, 0.0).y - t.project(r, top, 0.0).y
        };
        let right = towards(STAGE, STAGE.right_center());
        assert!(
            height(right, r.right_top(), r.right_bottom())
                < height(right, r.left_top(), r.left_bottom())
        );
        let down = towards(STAGE, STAGE.center_bottom());
        let width = |a: Pos2, b: Pos2| down.project(r, b, 0.0).x - down.project(r, a, 0.0).x;
        assert!(width(r.left_bottom(), r.right_bottom()) < width(r.left_top(), r.right_top()));
    }

    /// A mouse must never look squashed: its proportions stay within a few
    /// percent of the photo's, wherever the pointer is, even off the stage.
    #[test]
    fn proportions_are_kept() {
        for size in [Vec2::new(180.0, 320.0), Vec2::new(800.0, 310.0)] {
            let r = photo(size);
            for x in [-500.0, 0.0, 600.0, 1200.0, 5000.0] {
                for y in [-500.0, 0.0, 350.0, 700.0, 5000.0] {
                    let t = towards(STAGE, pos2(x, y));
                    let w = t.project(r, r.right_center(), 0.0).x
                        - t.project(r, r.left_center(), 0.0).x;
                    let h = t.project(r, r.center_bottom(), 0.0).y
                        - t.project(r, r.center_top(), 0.0).y;
                    let change = (w / h) / (size.x / size.y);
                    assert!((0.95..1.05).contains(&change), "{size:?} {x} {y}: {change}");
                }
            }
        }
    }

    /// What lies on the device turns with it, words included.
    #[test]
    fn what_is_on_the_device_leans_with_it() {
        let rect = photo(Vec2::new(300.0, 390.0));
        let part = Rect::from_min_size(rect.min, Vec2::splat(40.0));
        let bounds = |tilt: Tilt| {
            let ctx = egui::Context::default();
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let painter = ui.ctx().debug_painter();
                let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                tilt.image(&painter, TextureId::User(1), [rect, part], uv, Color32::RED);
                let words = Print {
                    text: "50%".into(),
                    size: 14.0,
                    colour: Color32::WHITE,
                };
                tilt.text(&painter, rect, part.center(), words);
            });
            let all = out.shapes.iter().map(|s| s.shape.visual_bounding_rect());
            all.filter(|r| r.is_positive()).collect::<Vec<_>>()
        };
        let flat = bounds(Tilt::default());
        let leaning = Tilt(MAX);
        let turned = bounds(leaning);
        assert_eq!((flat.len(), turned.len()), (2, 2));
        let to = leaning.project(rect, part.center(), 0.0);
        assert!(to.distance(part.center()) > 5.0);
        for (flat, turned) in flat.iter().zip(&turned) {
            assert!(flat.center().distance(part.center()) < 3.0);
            assert!(turned.center().distance(to) < 3.0);
        }
    }

    /// The words are whole, with room on every side: nothing of a letter is
    /// cut when they lean.
    #[test]
    fn words_have_room_around_them() {
        for scale in [1.0, 1.25, 2.0] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(scale);
            for text in ["100%", "7%", "Microfono"] {
                let mut image = None;
                for _ in 0..2 {
                    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                        image = write(ui.ctx(), text).map(|i| thicker(&i));
                    });
                }
                let image = image.unwrap();
                let [w, h] = image.resolution();
                let ink = |x: usize, y: usize| image.pixels()[y * w + x].a() > 0;
                let edge = ROOM / 2;
                let mut columns = 0;
                for x in 0..w {
                    let any = (0..h).any(|y| ink(x, y));
                    assert!(!any || (edge..w - edge).contains(&x), "{text} {scale}");
                    columns += usize::from(any);
                }
                for y in (0..edge).chain(h - edge..h) {
                    assert!((0..w).all(|x| !ink(x, y)), "{text} {scale}");
                }
                assert!(columns > (w - 2 * ROOM) / 2, "{text} {scale}: {columns}");
            }
        }
    }

    #[test]
    fn a_back_is_highest_in_the_middle_and_flat_on_the_outline() {
        assert_eq!(back(Vec2::splat(0.5)), 1.0);
        for edge in [
            Vec2::new(0.0, 0.5),
            Vec2::new(1.0, 0.5),
            Vec2::new(0.5, 0.0),
            Vec2::new(0.5, 1.0),
        ] {
            assert_eq!(back(edge), 0.0);
        }
    }
}
