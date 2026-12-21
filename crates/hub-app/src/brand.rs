//! Official AJAZZ logo: the red "A" mark plus the white "AJAZZ" wordmark
//! (`assets/ajazz-official-logo.png`, transparent background).
//!
//! It is used for the window and tray icon (mark only), the sidebar and
//! the home screen. On light backgrounds the white wordmark is recoloured
//! to the text colour, the red mark is kept.

use eframe::egui::{self, Color32, Id, TextureHandle, TextureOptions};
use image::RgbaImage;
use image::imageops::{self, FilterType};
use std::sync::OnceLock;

const LOGO_PNG: &[u8] = include_bytes!("../assets/ajazz-official-logo.png");

/// Red of the official mark.
pub const RED: Color32 = Color32::from_rgb(0xE8, 0x38, 0x3D);

/// Background of the app icon (graphite, as the app's chrome).
const ICON_BACKGROUND: [u8; 3] = [0x16, 0x17, 0x1A];

fn logo() -> &'static RgbaImage {
    static LOGO: OnceLock<RgbaImage> = OnceLock::new();
    LOGO.get_or_init(|| {
        image::load_from_memory_with_format(LOGO_PNG, image::ImageFormat::Png)
            .map(|i| i.to_rgba8())
            .unwrap_or_else(|e| {
                tracing::warn!(error = %e, "cannot decode the AJAZZ logo");
                RgbaImage::new(1, 1)
            })
    })
}

/// Red (mark) pixels as opposed to the white or grey wordmark.
fn is_mark_pixel(p: &image::Rgba<u8>) -> bool {
    p[3] > 0 && p[0] > 120 && i32::from(p[0]) - i32::from(p[1]) > 60
}

/// Crop of the logo that holds the "A" mark only.
fn mark() -> &'static RgbaImage {
    static MARK: OnceLock<RgbaImage> = OnceLock::new();
    MARK.get_or_init(|| {
        let logo = logo();
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (x, y, p) in logo.enumerate_pixels() {
            if is_mark_pixel(p) {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        if x0 > x1 {
            return logo.clone();
        }
        imageops::crop_imm(logo, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image()
    })
}

/// RGBA pixels (`size × size`) of the app icon: the red mark centred on a
/// graphite rounded square.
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
    let box_size = s * 0.64;
    let scale = (box_size / mark.width() as f32).min(box_size / mark.height() as f32);
    let (w, h) = (
        ((mark.width() as f32 * scale).round() as u32).max(1),
        ((mark.height() as f32 * scale).round() as u32).max(1),
    );
    let small = imageops::resize(mark, w, h, FilterType::Lanczos3);
    // Optical centring: the "A" is heavier at the bottom.
    let x = i64::from((size - w) / 2);
    let y = i64::from((size - h) / 2) - i64::from(size / 64);
    imageops::overlay(&mut out, &small, x, y);
    out.into_raw()
}

/// Full logo (mark and wordmark) as a texture for the current theme.
pub fn logo_texture(ctx: &egui::Context, dark: bool) -> TextureHandle {
    let id = Id::unique(("ajazz-logo", dark));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    let mut image = logo().clone();
    if !dark {
        // The white wordmark would vanish on a light background.
        let text = crate::theme::LIGHT.text;
        for p in image.pixels_mut() {
            if p[3] > 0 && !is_mark_pixel(p) {
                p[0] = text.r();
                p[1] = text.g();
                p[2] = text.b();
            }
        }
    }
    let tex = load(
        ctx,
        if dark {
            "ajazz-logo-dark"
        } else {
            "ajazz-logo-light"
        },
        &image,
    );
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// The "A" mark alone, as a texture.
pub fn mark_texture(ctx: &egui::Context) -> TextureHandle {
    let id = Id::unique("ajazz-mark");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    let tex = load(ctx, "ajazz-mark", mark());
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

/// Draws a texture `height` points tall with its own proportions, its left
/// edge at `left` and centred vertically on `center_y`. Returns its rect.
pub fn paint_fitted(
    painter: &egui::Painter,
    tex: &TextureHandle,
    left: f32,
    center_y: f32,
    height: f32,
    tint: Color32,
) -> egui::Rect {
    let [w, h] = tex.resolution();
    let width = height * w as f32 / h.max(1) as f32;
    let rect = egui::Rect::from_min_size(
        egui::pos2(left, center_y - height / 2.0),
        egui::vec2(width, height),
    );
    painter.image(
        tex.id(),
        rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        tint,
    );
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_decodes_and_contains_the_mark() {
        let logo = logo();
        assert!(logo.width() > 1000 && logo.height() > 400);
        let mark = mark();
        // The mark is roughly as wide as tall and much narrower than the logo.
        assert!(mark.width() < logo.width() / 2);
        let ratio = mark.width() as f32 / mark.height() as f32;
        assert!((0.7..1.3).contains(&ratio), "mark ratio {ratio}");
    }

    #[test]
    fn app_icon_has_transparent_corners_and_a_red_mark() {
        let size = 64;
        let px = app_icon_rgba(size);
        assert_eq!(px.len(), (size * size * 4) as usize);
        assert_eq!(px[3], 0, "top-left corner must be transparent");
        let reds = px
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 150 && p[1] < 110 && p[3] == 255)
            .count();
        assert!(reds > 100, "the red mark must be visible ({reds} px)");
    }
}

/// Writes `assets/ajazz-hub.ico`, the icon built into the executables
/// (build.rs), from [`app_icon_rgba`]:
/// `cargo test -p hub-app --bin ajazz-hub write_app_icon -- --ignored`.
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
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/ajazz-hub.ico");
        std::fs::write(path, ico).unwrap();
    }
}
