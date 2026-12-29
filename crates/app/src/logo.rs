//! The maker's symbol behind the name of its device on the home, faint and
//! fading downwards, so that the brand is clear at once.

use crate::configurator::photo_view::transparent_texture;
use device::Model;
use eframe::egui::{self, Color32, Painter, Rect, Vec2, pos2};

/// How strong it is at the top and at its foot.
const TOP: f32 = 0.20;
const FOOT: f32 = 0.0;

/// The square every symbol fills, from the top of the stage, as parts of its
/// height: the same for all, whatever the device, so they are always level.
const START: f32 = 0.15;
const SIDE: f32 = 0.22;

/// The symbol of the maker, white on nothing (see NOTICE), without its name.
fn of(model: Model) -> (&'static str, &'static [u8]) {
    match model {
        Model::Ak820Pro | Model::Aj179Pro | Model::Ak33Rgb => (
            "logo-ajazz",
            include_bytes!("../assets/ajazz/logo.png").as_slice(),
        ),
        Model::G435 | Model::MxVertical | Model::K120 => (
            "logo-logitech",
            include_bytes!("../assets/logitech/logo.png").as_slice(),
        ),
        Model::StreamDeck => (
            "logo-elgato",
            include_bytes!("../assets/elgato/logo.png").as_slice(),
        ),
        Model::GoxlrMini => (
            "logo-tc-helicon",
            include_bytes!("../assets/tc-helicon/logo.png").as_slice(),
        ),
    }
}

/// Where a symbol goes, and the line below which it is not drawn.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    square: Rect,
    foot: f32,
}

impl Place {
    /// Sunk towards the name: 0 at rest, 1 out of sight.
    pub fn sunk(self, sink: f32) -> Self {
        let down = (self.foot - self.square.top()).max(0.0) * sink.clamp(0.0, 1.0);
        Self {
            square: self.square.translate(Vec2::new(0.0, down)),
            ..self
        }
    }
}

/// The top of the symbols: the names stay under it, so that the symbol
/// always shows above them.
pub fn line(stage: Rect) -> f32 {
    stage.top() + stage.height() * START
}

/// Places the symbol of a device whose centre is at `x`; `scale` is the one
/// it is drawn at while the devices glide.
pub fn place(stage: Rect, x: f32, scale: f32) -> Place {
    let y = stage.top() + stage.height() * (START + SIDE / 2.0);
    let square = Rect::from_center_size(pos2(x, y), Vec2::splat(stage.height() * SIDE * scale));
    Place {
        square,
        foot: square.bottom(),
    }
}

/// Draws it as large as its square.
pub fn paint(painter: &Painter, model: Model, place: Place, ink: Color32, opacity: f32) {
    let (name, png) = of(model);
    let Some(picture) = transparent_texture(painter.ctx(), name, png) else {
        return;
    };
    let Place { square, foot } = place;
    let size = picture.texture.resolution_vec2();
    let size = size * (square.width() / size.max_elem().max(1.0));
    let mut rect = Rect::from_center_size(square.center(), size);
    let shown = ((foot - rect.top()) / rect.height()).clamp(0.0, 1.0);
    if shown <= 0.0 {
        return;
    }
    rect.max.y = rect.top() + rect.height() * shown;
    let mut mesh = egui::Mesh::with_texture(picture.texture.id());
    for (corner, uv, strength) in [
        (rect.left_top(), pos2(0.0, 0.0), TOP),
        (rect.right_top(), pos2(1.0, 0.0), TOP),
        (rect.right_bottom(), pos2(1.0, shown), FOOT),
        (rect.left_bottom(), pos2(0.0, shown), FOOT),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: corner,
            uv,
            color: ink.gamma_multiply(strength * opacity),
        });
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn every_symbol_opens_and_is_not_blank() {
        for model in [
            Model::Ak820Pro,
            Model::K120,
            Model::StreamDeck,
            Model::GoxlrMini,
        ] {
            let (name, png) = of(model);
            let picture = image::load_from_memory(png).expect(name).to_rgba8();
            assert!(picture.pixels().any(|p| p.0[3] > 200), "{name}");
            assert!(picture.pixels().any(|p| p.0[3] == 0), "{name}");
            // They all fill the same square.
            let (w, h) = (picture.width() as f32, picture.height() as f32);
            assert!(h == 512.0 && (0.93..=1.0).contains(&(w / h)), "{name}");
        }
    }

    #[test]
    fn the_symbols_are_level_and_sink_out_of_sight() {
        let stage = Rect::from_min_size(pos2(0.0, 86.0), vec2(1536.0, 874.0));
        let (a, b) = (place(stage, 476.0, 1.0), place(stage, 1244.0, 1.0));
        assert_eq!(a.square.y_range(), b.square.y_range());
        assert!(a.square.top() > stage.top());
        assert!((a.square.top() - line(stage)).abs() < 0.01);
        let gone = a.sunk(1.0);
        assert!((gone.square.top() - gone.foot).abs() < 0.01, "{gone:?}");
        assert_eq!(a.sunk(0.0).square, a.square);
    }
}
