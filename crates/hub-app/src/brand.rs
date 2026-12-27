//! The Cygnus logo: a cobalt blue swan (`assets/cygnus-logo.png`, transparent
//! background, drawn from `assets/cygnus-logo.svg`).
//!
//! It is used for the window and tray icon, and next to the app's name in
//! the sidebar, on the home screen and in the setup.

use eframe::egui::{self, Color32, Id, TextureHandle, TextureOptions};
use image::RgbaImage;
use image::imageops::{self, FilterType};
use std::sync::{Arc, OnceLock};

const LOGO_PNG: &[u8] = include_bytes!("../assets/cygnus-logo.png");

/// Cobalt blue of the logo.
pub const COBALT: Color32 = Color32::from_rgb(0x20, 0x5B, 0xEC);

/// Background of the app icon: white, on which the swan stands out on dark
/// and light taskbars alike.
const ICON_BACKGROUND: [u8; 3] = [0xFF, 0xFF, 0xFF];

/// The swan.
fn mark() -> &'static RgbaImage {
    static MARK: OnceLock<RgbaImage> = OnceLock::new();
    MARK.get_or_init(|| {
        image::load_from_memory_with_format(LOGO_PNG, image::ImageFormat::Png)
            .map(|i| i.to_rgba8())
            .unwrap_or_else(|e| {
                tracing::warn!(error = %e, "cannot decode the logo");
                RgbaImage::new(1, 1)
            })
    })
}

/// RGBA pixels (`size × size`) of the app icon: the swan centred on a
/// white rounded square.
pub fn app_icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let centre = (s - 1.0) / 2.0;
    let corner = s * 0.22;
    let mut out = RgbaImage::new(size, size);
    for (x, y, px) in out.enumerate_pixels_mut() {
        let qx = (x as f32 - centre).abs() - (centre - corner);
        let qy = (y as f32 - centre).abs() - (centre - corner);
        let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
        let coverage = (0.5 - outside).clamp(0.0, 1.0);
        *px = image::Rgba([
            ICON_BACKGROUND[0],
            ICON_BACKGROUND[1],
            ICON_BACKGROUND[2],
            (coverage * 255.0).round() as u8,
        ]);
    }
    let mark = mark();
    let box_size = s * 0.74;
    let scale = (box_size / mark.width() as f32).min(box_size / mark.height() as f32);
    let (w, h) = (
        ((mark.width() as f32 * scale).round() as u32).max(1),
        ((mark.height() as f32 * scale).round() as u32).max(1),
    );
    let small = imageops::resize(mark, w, h, FilterType::Lanczos3);
    let x = i64::from((size - w) / 2);
    let y = i64::from((size - h) / 2);
    imageops::overlay(&mut out, &small, x, y);
    out.into_raw()
}

/// The swan alone, as a texture.
pub fn mark_texture(ctx: &egui::Context) -> TextureHandle {
    let id = Id::unique("cygnus-mark");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    let tex = load(ctx, "cygnus-mark", mark());
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

fn load(ctx: &egui::Context, name: &str, image: &RgbaImage) -> TextureHandle {
    let (w, h) = image.dimensions();
    let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], image.as_raw());
    let options = TextureOptions {
        mipmap_mode: Some(egui::TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    ctx.load_texture(name, color, options)
}

/// The app's name, sized to go with a swan `height` points tall.
fn name(ui: &egui::Ui, height: f32) -> Arc<egui::Galley> {
    ui.painter().layout_no_wrap(
        hub_core::APP_NAME.to_owned(),
        crate::theme::semibold(height * 0.68),
        crate::theme::palette(ui).text,
    )
}

/// Width of the swan and the space after it.
fn name_offset(height: f32) -> f32 {
    let (w, h) = mark().dimensions();
    height * w as f32 / h.max(1) as f32 + height * 0.36
}

/// Width of what [`paint_logo`] draws.
pub fn logo_width(ui: &egui::Ui, height: f32) -> f32 {
    name_offset(height) + name(ui, height).size().x
}

/// Draws the swan, `height` points tall, and the app's name, their left edge
/// at `left` and centred vertically on `center_y`.
pub fn paint_logo(ui: &egui::Ui, left: f32, center_y: f32, height: f32) {
    let tex = mark_texture(ui.ctx());
    let [w, h] = tex.resolution();
    let rect = egui::Rect::from_min_size(
        egui::pos2(left, center_y - height / 2.0),
        egui::vec2(height * w as f32 / h.max(1) as f32, height),
    );
    ui.painter().image(
        tex.id(),
        rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let name = name(ui, height);
    let at = egui::pos2(left + name_offset(height), center_y - name.size().y / 2.0);
    ui.painter().galley(at, name, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_decodes_in_the_brand_colour() {
        let mark = mark();
        assert!(mark.width() > 900 && mark.height() > 900);
        let [r, g, b, _] = COBALT.to_array();
        assert!(mark.pixels().any(|p| p.0 == [r, g, b, 255]));
        assert_eq!(mark.get_pixel(0, 0)[3], 0, "the background is transparent");
    }

    #[test]
    fn app_icon_has_transparent_corners_and_a_blue_swan() {
        let size = 64;
        let px = app_icon_rgba(size);
        assert_eq!(px.len(), (size * size * 4) as usize);
        assert_eq!(px[3], 0, "top-left corner must be transparent");
        let blues = px
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] < 110 && p[2] > 150 && p[3] == 255)
            .count();
        assert!(blues > 400, "the swan must be visible ({blues} px)");
    }
}

/// Writes `assets/cygnus.ico`, the icon built into the executables
/// (build.rs), from [`app_icon_rgba`]:
/// `cargo test -p hub-app --bin cygnus write_app_icon -- --ignored`.
#[cfg(test)]
mod icon_file {
    use super::app_icon_rgba;
    use image::ImageEncoder;

    #[test]
    #[ignore]
    fn write_app_icon() {
        let sizes = [16u32, 20, 24, 32, 40, 48, 64, 96, 128, 256];
        let pngs: Vec<Vec<u8>> = sizes
            .iter()
            .map(|&s| {
                let mut png = Vec::new();
                image::codecs::png::PngEncoder::new(&mut png)
                    .write_image(&app_icon_rgba(s), s, s, image::ExtendedColorType::Rgba8)
                    .unwrap();
                png
            })
            .collect();
        let mut ico = vec![0, 0, 1, 0];
        ico.extend((sizes.len() as u16).to_le_bytes());
        let mut offset = 6 + 16 * sizes.len();
        for (&s, png) in sizes.iter().zip(&pngs) {
            let side = if s >= 256 { 0 } else { s as u8 };
            ico.extend([side, side, 0, 0]);
            ico.extend(1u16.to_le_bytes());
            ico.extend(32u16.to_le_bytes());
            ico.extend((png.len() as u32).to_le_bytes());
            ico.extend((offset as u32).to_le_bytes());
            offset += png.len();
        }
        for png in &pngs {
            ico.extend(png);
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/cygnus.ico");
        std::fs::write(path, ico).unwrap();
    }
}
