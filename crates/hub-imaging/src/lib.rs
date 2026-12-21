//! Converts pictures and animated GIFs for the AK820 Pro display.
//!
//! Output: [`TftImage`] with 1 to [`MAX_FRAMES`] frames of 128×128 RGB565 LE.
//! Transparency is composited on black. Longer GIFs are cut to the first
//! [`MAX_FRAMES`] frames; frame delays are clamped to the range the official
//! app offers (30–500 ms).

use hub_protocol::ops::TftImage;
use hub_protocol::ops::tft::{MAX_DELAY_MS, MAX_FRAMES, MIN_DELAY_MS, SIDE, rgb565};
pub use image::RgbaImage;
use image::codecs::gif::GifDecoder;
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, DynamicImage, ImageFormat, ImageReader, Rgba};
use std::io::{BufRead, BufReader, Seek};
use std::path::Path;

/// How a picture that is not square fills the 128×128 screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// Fill the whole screen, cropping the centre.
    #[default]
    Cover,
    /// Show the whole picture, with black bars.
    Contain,
}

/// A converted picture or animation, ready to upload.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub image: TftImage,
    /// The frames as shown on the display (128×128, for previews).
    pub preview: Vec<RgbaImage>,
    /// Frames in the source file (more than `preview.len()` if cut).
    pub source_frames: usize,
}

impl Prepared {
    pub fn truncated(&self) -> bool {
        self.source_frames > self.preview.len()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImagingError {
    #[error("impossibile leggere il file: {0}")]
    Io(#[from] std::io::Error),
    #[error("immagine non valida: {0}")]
    Decode(#[from] image::ImageError),
    #[error("la GIF non contiene fotogrammi")]
    Empty,
}

/// Loads a PNG, JPEG, BMP or GIF file.
pub fn load(path: &Path, fit: Fit) -> Result<Prepared, ImagingError> {
    let reader = BufReader::new(std::fs::File::open(path)?);
    decode(reader, fit)
}

fn decode<R: BufRead + Seek>(reader: R, fit: Fit) -> Result<Prepared, ImagingError> {
    let reader = ImageReader::new(reader).with_guessed_format()?;
    if reader.format() == Some(ImageFormat::Gif) {
        return decode_gif(reader.into_inner(), fit);
    }
    let picture = reader.decode()?;
    Ok(from_frames(vec![(fit_frame(&picture, fit), 0)], 1))
}

fn decode_gif<R: BufRead + Seek>(reader: R, fit: Fit) -> Result<Prepared, ImagingError> {
    let decoder = GifDecoder::new(reader)?;
    let mut frames = Vec::new();
    let mut source_frames = 0;
    for frame in decoder.into_frames() {
        let frame = frame?;
        source_frames += 1;
        if frames.len() < MAX_FRAMES {
            let (num, den) = frame.delay().numer_denom_ms();
            let ms = num.checked_div(den).unwrap_or(100);
            let picture = DynamicImage::ImageRgba8(frame.into_buffer());
            frames.push((fit_frame(&picture, fit), ms));
        }
    }
    if frames.is_empty() {
        return Err(ImagingError::Empty);
    }
    Ok(from_frames(frames, source_frames))
}

fn from_frames(frames: Vec<(RgbaImage, u32)>, source_frames: usize) -> Prepared {
    let delays_ms = frames
        .iter()
        .map(|(_, ms)| (*ms).clamp(u32::from(MIN_DELAY_MS), u32::from(MAX_DELAY_MS)) as u16)
        .collect();
    let encoded = frames.iter().map(|(f, _)| to_rgb565(f)).collect();
    Prepared {
        image: TftImage {
            frames: encoded,
            delays_ms,
        },
        preview: frames.into_iter().map(|(f, _)| f).collect(),
        source_frames,
    }
}

/// Scales to 128×128 according to `fit`, compositing transparency on black.
pub fn fit_frame(picture: &DynamicImage, fit: Fit) -> RgbaImage {
    let side = SIDE as u32;
    let src = picture.to_rgba8();
    let (w, h) = src.dimensions();
    let scale = match fit {
        Fit::Cover => (side as f32 / w as f32).max(side as f32 / h as f32),
        Fit::Contain => (side as f32 / w as f32).min(side as f32 / h as f32),
    };
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let scaled = imageops::resize(&src, nw, nh, FilterType::Triangle);
    let mut out = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 255]));
    let x = (i64::from(side) - i64::from(nw)) / 2;
    let y = (i64::from(side) - i64::from(nh)) / 2;
    imageops::overlay(&mut out, &scaled, x, y);
    // Drop any remaining alpha: the display has none.
    for p in out.pixels_mut() {
        p.0[3] = 255;
    }
    out
}

/// 128×128 RGBA → RGB565 little-endian, row-major.
pub fn to_rgb565(frame: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::with_capacity(SIDE * SIDE * 2);
    for p in frame.pixels() {
        out.extend_from_slice(&rgb565(p.0[0], p.0[1], p.0[2]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_protocol::ops::tft::FRAME_LEN;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame};
    use std::io::Cursor;

    fn load_bytes(bytes: &[u8], fit: Fit) -> Result<Prepared, ImagingError> {
        decode(Cursor::new(bytes), fit)
    }

    fn png(img: &RgbaImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// 256×128: left half red, right half blue.
    fn wide() -> RgbaImage {
        RgbaImage::from_fn(256, 128, |x, _| {
            if x < 128 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        })
    }

    #[test]
    fn static_png_becomes_one_frame() {
        let p = load_bytes(&png(&wide()), Fit::Cover).unwrap();
        assert_eq!(p.image.frames.len(), 1);
        assert_eq!(p.image.frames[0].len(), FRAME_LEN);
        assert!(!p.truncated());
        hub_protocol::ops::tft::encode(&p.image).unwrap();
    }

    #[test]
    fn cover_crops_the_centre() {
        let f = fit_frame(&DynamicImage::ImageRgba8(wide()), Fit::Cover);
        assert_eq!(f.dimensions(), (128, 128));
        assert_eq!(f.get_pixel(5, 64).0, [255, 0, 0, 255]);
        assert_eq!(f.get_pixel(122, 64).0, [0, 0, 255, 255]);
    }

    #[test]
    fn contain_adds_black_bars() {
        let f = fit_frame(&DynamicImage::ImageRgba8(wide()), Fit::Contain);
        assert_eq!(f.get_pixel(64, 5).0, [0, 0, 0, 255], "top bar");
        assert_eq!(f.get_pixel(5, 64).0, [255, 0, 0, 255]);
        assert_eq!(f.get_pixel(64, 122).0, [0, 0, 0, 255], "bottom bar");
    }

    #[test]
    fn transparency_becomes_black() {
        let clear = RgbaImage::from_pixel(10, 10, Rgba([255, 255, 255, 0]));
        let f = fit_frame(&DynamicImage::ImageRgba8(clear), Fit::Cover);
        assert_eq!(f.get_pixel(64, 64).0, [0, 0, 0, 255]);
    }

    #[test]
    fn rgb565_is_little_endian() {
        let red = RgbaImage::from_pixel(128, 128, Rgba([255, 0, 0, 255]));
        assert_eq!(&to_rgb565(&red)[..2], &[0x00, 0xF8]);
    }

    fn gif(frames: usize, delay_ms: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut out);
            for i in 0..frames {
                let v = (i * 40 % 256) as u8;
                let img = RgbaImage::from_pixel(16, 16, Rgba([v, 0, 0, 255]));
                let delay = Delay::from_numer_denom_ms(delay_ms, 1);
                enc.encode_frame(Frame::from_parts(img, 0, 0, delay))
                    .unwrap();
            }
        }
        out
    }

    #[test]
    fn gif_frames_and_delays() {
        let p = load_bytes(&gif(3, 100), Fit::Cover).unwrap();
        assert_eq!(p.image.frames.len(), 3);
        assert_eq!(p.image.delays_ms, [100, 100, 100]);
        hub_protocol::ops::tft::encode(&p.image).unwrap();
    }

    #[test]
    fn gif_delays_are_clamped() {
        let p = load_bytes(&gif(2, 10), Fit::Cover).unwrap();
        assert_eq!(p.image.delays_ms, [MIN_DELAY_MS, MIN_DELAY_MS]);
    }

    #[test]
    fn long_gif_is_cut() {
        let p = load_bytes(&gif(MAX_FRAMES + 5, 50), Fit::Cover).unwrap();
        assert_eq!(p.image.frames.len(), MAX_FRAMES);
        assert_eq!(p.source_frames, MAX_FRAMES + 5);
        assert!(p.truncated());
    }
}
