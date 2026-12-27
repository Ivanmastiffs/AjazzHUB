//! Drawings in SVG, painted by Windows: many plugins give their icons so.

use image::RgbaImage;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1CreateFactory,
    ID2D1DeviceContext5, ID2D1Factory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapCacheOnLoad,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::Interface;

pub fn is_svg(bytes: &[u8]) -> bool {
    let start = &bytes[..bytes.len().min(2048)];
    let text = String::from_utf8_lossy(start);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with('<') && text.contains("<svg")
}

/// Its value and where it is written, name included.
fn attribute(tag: &str, name: &str) -> Option<(String, std::ops::Range<usize>)> {
    let mut from = 0;
    loop {
        let at = from + tag[from..].find(name)?;
        from = at + name.len();
        // Not the end of a longer name, such as stroke-width.
        if !tag[..at].ends_with(|c: char| c.is_whitespace()) {
            continue;
        }
        let rest = tag[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let value = &rest[1..];
        let len = value.find(quote)?;
        let end = tag.len() - value.len() + len + 1;
        return Some((value[..len].to_owned(), at..end));
    }
}

/// The same drawing without a size of its own: it fills where it is put.
fn filling(text: &str) -> Option<String> {
    let start = text.find("<svg")?;
    let end = start + text[start..].find('>')?;
    let mut tag = text[start..end].to_owned();
    let mut size = [None, None];
    for (name, size) in ["width", "height"].into_iter().zip(&mut size) {
        if let Some((value, place)) = attribute(&tag, name) {
            let digits = value.trim_end_matches("px").trim();
            *size = digits.parse::<f32>().ok();
            tag.replace_range(place, "");
        }
    }
    if attribute(&tag, "viewBox").is_none() {
        // That of the keys, when it does not say.
        let [w, h] = size.map(|s| s.unwrap_or(72.0));
        tag.insert_str("<svg".len(), &format!(" viewBox=\"0 0 {w} {h}\""));
    }
    Some(format!("{}{tag}{}", &text[..start], &text[end..]))
}

/// As large as `w` by `h`. The thread has to be set up for Windows
/// (`pc::start_thread`, or that of the window).
pub fn draw(bytes: &[u8], w: u32, h: u32) -> Option<RgbaImage> {
    let text = filling(&String::from_utf8_lossy(bytes))?;
    paint(&text, w, h)
        .inspect_err(|e| tracing::debug!(error = %e, "drawing not painted"))
        .ok()
}

fn paint(text: &str, w: u32, h: u32) -> windows::core::Result<RgbaImage> {
    let mut pixels = vec![0; (w * h * 4) as usize];
    let size = D2D_SIZE_F {
        width: w as f32,
        height: h as f32,
    };
    // SAFETY: calls on COM objects made here, with live buffers of the
    // sizes given; the text is copied by the stream.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap =
            wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let how = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let target = factory.CreateWicBitmapRenderTarget(&bitmap, &how)?;
        let context: ID2D1DeviceContext5 = target.cast()?;
        let stream = SHCreateMemStream(Some(text.as_bytes()));
        let drawing = context.CreateSvgDocument(stream.as_ref(), size)?;
        context.BeginDraw();
        context.Clear(None);
        context.DrawSvgDocument(&drawing);
        context.EndDraw(None, None)?;
        bitmap.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
    }
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        // The colours come already mixed with the transparency.
        let a = u32::from(p[3]);
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = (u32::from(*c) * 255 / a).min(255) as u8;
            }
        }
    }
    Ok(RgbaImage::from_raw(w, h, pixels).expect("as many bytes as it needs"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_fills_its_place() {
        super::super::pc::start_thread();
        let sizes = [
            r#"width="20" height="20""#,
            r#"width='20px' height='20px' viewBox="0 0 20 20""#,
            r#"viewBox="0 0 20 20""#,
        ];
        for size in sizes {
            let text = format!(
                "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" {size}>\
                 <rect width=\"10\" height=\"20\" stroke-width=\"0\" fill=\"#ff8000\"/></svg>"
            );
            assert!(is_svg(text.as_bytes()));
            let image = draw(text.as_bytes(), 144, 144).expect("painted");
            assert_eq!(image.dimensions(), (144, 144));
            assert_eq!(image.get_pixel(36, 130).0, [255, 128, 0, 255], "{size}");
            assert_eq!(image.get_pixel(110, 20).0[3], 0, "{size}");
        }
        assert!(!is_svg(b"\x89PNG"));
        assert!(draw(b"<svg", 10, 10).is_none());
    }
}
