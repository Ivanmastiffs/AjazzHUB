//! The picture on each key: background, image or sign, title. The same one
//! goes to the device and to the page.

use super::model::{Align, Look};
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, Rgba, RgbaImage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS,
    DRAW_TEXT_FORMAT, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DeleteDC, DeleteObject, DrawTextW,
    EnumFontFamiliesExW, GdiFlush, GetTextFaceW, HDC, HFONT, LOGFONTW, OUT_DEFAULT_PRECIS,
    SelectObject, SetBkMode, SetTextColor, TEXTMETRICW, TRANSPARENT,
};
use windows::core::HSTRING;

/// Side a picture is kept at: twice that of the key it was thought for.
pub const FINE: u32 = 144;
/// Side the sizes of the titles are measured on.
const NOMINAL: f32 = 72.0;
/// Longer animations lose their end.
const FRAMES: usize = 240;

/// An image or an animation, ready for the keys.
pub struct Picture {
    frames: Vec<RgbaImage>,
    /// When each frame ends, in milliseconds from the start.
    ends: Vec<u32>,
}

impl Picture {
    fn still(image: RgbaImage) -> Self {
        Self {
            frames: vec![image],
            ends: vec![0],
        }
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// The frame to show at `ms`.
    fn at(&self, ms: u64) -> usize {
        let whole = u64::from(*self.ends.last().unwrap_or(&0));
        if whole == 0 {
            return 0;
        }
        let now = (ms % whole) as u32;
        self.ends.partition_point(|end| *end <= now)
    }
}

/// What a picture has to cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Room {
    Key,
    /// The whole device, so many columns and rows of keys.
    Wall(u32, u32),
}

impl Room {
    fn size(self) -> (u32, u32) {
        match self {
            Room::Key => (FINE, FINE),
            Room::Wall(columns, rows) => (FINE * columns, FINE * rows),
        }
    }

    /// The same for an animation: smaller across many keys, or its frames
    /// would fill the memory.
    fn moving_size(self) -> (u32, u32) {
        let (w, h) = self.size();
        match w * h / (FINE * FINE) {
            0..=6 => (w, h),
            7..=15 => (w * 2 / 3, h * 2 / 3),
            _ => (w / 2, h / 2),
        }
    }
}

type Kept = HashMap<(String, Room), Option<Arc<Picture>>>;

/// The pictures of the keys: their folder, and those in memory.
pub struct Pictures {
    folder: PathBuf,
    kept: Mutex<Kept>,
}

fn decode(bytes: &[u8], room: Room) -> Option<Picture> {
    let (w, h) = room.size();
    let fit = |image: &RgbaImage| cover(image, w, h);
    if bytes.starts_with(b"GIF8") {
        let (w, h) = room.moving_size();
        let fit = |image: &RgbaImage| cover(image, w, h);
        let gif = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
        let (mut frames, mut ends, mut end) = (Vec::new(), Vec::new(), 0);
        for frame in gif.into_frames().take(FRAMES).map_while(|f| f.ok()) {
            let (ms, parts) = frame.delay().numer_denom_ms();
            // As browsers do with frames said to last nothing.
            let ms = ms / parts.max(1);
            end += if ms < 20 { 100 } else { ms };
            ends.push(end);
            frames.push(fit(frame.buffer()));
        }
        return (!frames.is_empty()).then_some(Picture { frames, ends });
    }
    if super::svg::is_svg(bytes) {
        return super::svg::draw(bytes, w, h).map(Picture::still);
    }
    let image = image::load_from_memory(bytes).ok()?;
    Some(Picture::still(fit(&image.to_rgba8())))
}

/// The icon of a plugin, and whether it is a plain white sign.
pub fn icon(bytes: &[u8]) -> Option<(RgbaImage, bool)> {
    const SIDE: u32 = 64;
    let image = if super::svg::is_svg(bytes) {
        super::svg::draw(bytes, SIDE, SIDE)?
    } else {
        let image = image::load_from_memory(bytes).ok()?.to_rgba8();
        cover(&image, SIDE, SIDE)
    };
    let mut seen = image.pixels().filter(|p| p[3] > 60);
    let clear = image.pixels().any(|p| p[3] < 20);
    let white = seen.all(|p| p.0[..3].iter().all(|c| *c > 190));
    Some((image, clear && white))
}

/// The corners of a key go away, `part` of its side.
pub fn round(image: &mut RgbaImage, part: f32) {
    let side = image.width() as f32;
    let r = side * part;
    for (x, y, p) in image.enumerate_pixels_mut() {
        let out = |v: u32| {
            let v = v as f32 + 0.5;
            (r - v).max(v - (side - r)).max(0.0)
        };
        let over = out(x).hypot(out(y)) - r;
        p[3] = (f32::from(p[3]) * (0.5 - over).clamp(0.0, 1.0)) as u8;
    }
}

/// `image` as large as needed to fill the room, its middle.
fn cover(image: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    if image.dimensions() == (w, h) {
        return image.clone();
    }
    let (iw, ih) = (image.width().max(1) as f32, image.height().max(1) as f32);
    let scale = (w as f32 / iw).max(h as f32 / ih);
    let (cw, ch) = ((w as f32 / scale).min(iw), (h as f32 / scale).min(ih));
    let (x, y) = ((iw - cw) / 2.0, (ih - ch) / 2.0);
    let part = imageops::crop_imm(
        image,
        x as u32,
        y as u32,
        (cw.round() as u32).max(1),
        (ch.round() as u32).max(1),
    );
    imageops::resize(&part.to_image(), w, h, FilterType::Triangle)
}

impl Pictures {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            kept: Mutex::default(),
        }
    }

    fn get(&self, name: &str, room: Room) -> Option<Arc<Picture>> {
        let id = (name.to_owned(), room);
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let load = || {
            let bytes = self.read(name)?;
            decode(&bytes, room).map(Arc::new)
        };
        kept.entry(id).or_insert_with(load).clone()
    }

    /// Only names of files in the folder itself.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let plain = Path::new(name).file_name()? == name;
        plain.then(|| std::fs::read(self.folder.join(name)).ok())?
    }

    /// Keeps a copy of a picture, named after what it is: the same one is
    /// kept once.
    pub fn add(&self, bytes: &[u8]) -> Result<String, String> {
        let unreadable = || {
            hub_i18n::tr(
                "Immagine non leggibile: servono file PNG, JPG, BMP o GIF.",
                "Unreadable picture: PNG, JPG, BMP or GIF files are needed.",
            )
            .to_owned()
        };
        decode(bytes, Room::Key).ok_or_else(unreadable)?;
        let kind = match image::guess_format(bytes).map_err(|_| unreadable())? {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Gif => "gif",
            image::ImageFormat::Bmp => "bmp",
            _ => "jpg",
        };
        let name = format!("{:016x}.{kind}", sum(bytes));
        let file = self.folder.join(&name);
        if !file.exists() {
            std::fs::create_dir_all(&self.folder)
                .and_then(|()| std::fs::write(&file, bytes))
                .map_err(|e| e.to_string())?;
        }
        Ok(name)
    }

    pub fn add_image(&self, image: &RgbaImage) -> Result<String, String> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut bytes, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        self.add(&bytes.into_inner())
    }

    /// A picture that is only shown, under a name of its own.
    pub fn lend(&self, name: &str, bytes: &[u8]) -> bool {
        let Some(picture) = decode(bytes, Room::Key) else {
            return false;
        };
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.insert((name.to_owned(), Room::Key), Some(Arc::new(picture)));
        true
    }

    pub fn forget(&self, name: &str) {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.remove(&(name.to_owned(), Room::Key));
    }
}

/// FNV-1a: a name for what a file holds.
pub fn sum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A picture behind all the keys, and which part of it is behind this one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Wall {
    pub name: String,
    /// Column and row.
    pub at: (usize, usize),
    /// How many columns and rows there are.
    pub grid: (usize, usize),
}

impl Wall {
    fn room(&self) -> Room {
        Room::Wall(self.grid.0 as u32, self.grid.1 as u32)
    }
}

/// Everything a key shows at one moment: two equal ones look the same.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Face {
    pub look: Option<Look>,
    /// The sign, when there is no image.
    pub glyph: u32,
    /// Large words in the place of the sign.
    pub words: Option<String>,
    /// The picture in the place of the image of the look.
    pub lent: Option<String>,
    pub wall: Option<Wall>,
    /// How much is done, 0..=100.
    pub progress: Option<u8>,
    /// Something went wrong.
    pub alert: bool,
    /// A plugin says that it went well.
    pub fine: bool,
    /// Frames of the image and of the wall.
    pub frames: (usize, usize),
}

impl Face {
    fn image(&self) -> Option<&str> {
        let own = self.look.as_ref().and_then(|l| l.image.as_deref());
        self.lent.as_deref().or(own)
    }

    /// The frames for this moment; whether something moves.
    pub fn time(&mut self, pictures: &Pictures, ms: u64) -> bool {
        let of = |picture: Option<Arc<Picture>>| {
            picture.map_or((0, false), |p| (p.at(ms), p.is_animated()))
        };
        let image = of(self.image().and_then(|n| pictures.get(n, Room::Key)));
        let wall = self.wall.as_ref();
        let wall = of(wall.and_then(|w| pictures.get(&w.name, w.room())));
        self.frames = (image.0, wall.0);
        image.1 || wall.1
    }

    /// The upright picture, `side` points a side.
    pub fn paint(&self, pictures: &Pictures, side: u32) -> RgbaImage {
        let look = self.look.clone().unwrap_or_default();
        let [r, g, b] = look.background;
        let mut out = RgbaImage::from_pixel(side, side, Rgba([r, g, b, 255]));
        let mut over = |image: &RgbaImage| {
            if image.dimensions() == (side, side) {
                imageops::overlay(&mut out, image, 0, 0);
            } else {
                let small = imageops::resize(image, side, side, FilterType::Triangle);
                imageops::overlay(&mut out, &small, 0, 0);
            }
        };
        if let Some(wall) = &self.wall
            && let Some(picture) = pictures.get(&wall.name, wall.room())
        {
            let frame = &picture.frames[self.frames.1.min(picture.frames.len() - 1)];
            let side = frame.width() / wall.grid.0 as u32;
            let (column, row) = (wall.at.0 as u32, wall.at.1 as u32);
            let part = imageops::crop_imm(frame, column * side, row * side, side, side);
            over(&part.to_image());
        }
        let scale = side as f32 / NOMINAL;
        let picture = self.image().and_then(|n| pictures.get(n, Room::Key));
        let titled = look.show_title && !look.title.trim().is_empty();
        if let Some(picture) = &picture {
            over(&picture.frames[self.frames.0.min(picture.frames.len() - 1)]);
        } else if let Some(words) = &self.words {
            let size = if words.chars().count() > 4 {
                19.0
            } else {
                26.0
            };
            let font = Font {
                size: size * scale,
                bold: true,
                ..Font::default()
            };
            write(&mut out, words, &font, Align::Middle, look.ink, 0.0);
        } else if self.glyph != 0 {
            // Room for the title beside it.
            let shift = match (titled, look.align) {
                (true, Align::Bottom) => -7.0,
                (true, Align::Top) => 7.0,
                _ => 0.0,
            };
            sign(&mut out, self.glyph, 34.0 * scale, shift * scale, look.ink);
        }
        if titled {
            let font = Font {
                name: look.font.clone(),
                size: f32::from(look.size) * scale,
                bold: look.bold,
                italic: look.italic,
                underline: look.underline,
            };
            write(
                &mut out,
                &look.title,
                &font,
                look.align,
                look.color,
                1.4 * scale,
            );
        }
        if let Some(done) = self.progress {
            let height = (4.0 * scale) as u32;
            let width = side * u32::from(done.min(100)) / 100;
            bar(&mut out, side, height, [40, 40, 40]);
            bar(&mut out, width, height, [90, 200, 120]);
        }
        if self.alert {
            sign(&mut out, 0xE7BA, 40.0 * scale, 0.0, [255, 200, 40]);
        } else if self.fine {
            sign(&mut out, 0xE73E, 40.0 * scale, 0.0, [90, 200, 120]);
        }
        out
    }
}

fn bar(out: &mut RgbaImage, width: u32, height: u32, [r, g, b]: [u8; 3]) {
    let bottom = out.height();
    for y in bottom - height..bottom {
        for x in 0..width {
            out.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Font {
    name: String,
    size: f32,
    bold: bool,
    italic: bool,
    underline: bool,
}

/// How much of each point the letters cover.
struct Ink {
    w: i32,
    h: i32,
    cover: Vec<u8>,
}

impl Ink {
    fn at(&self, x: i32, y: i32) -> u8 {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            self.cover[(y * self.w + x) as usize]
        } else {
            0
        }
    }
}

/// Runs `f` with something to write on, in the typeface asked for.
fn with_font<T>(font: &Font, f: impl FnOnce(HDC) -> T) -> T {
    let name = if font.name.is_empty() {
        "Segoe UI Semibold"
    } else {
        &font.name
    };
    // SAFETY: what is made here is used on this thread only, and freed in
    // the end, once nothing holds it.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let face: HFONT = CreateFontW(
            -(font.size.round().max(1.0) as i32),
            0,
            0,
            0,
            if font.bold { 700 } else { 400 },
            u32::from(font.italic),
            u32::from(font.underline),
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            &HSTRING::from(name),
        );
        let before = SelectObject(dc, face.into());
        let out = f(dc);
        SelectObject(dc, before);
        let _ = DeleteObject(face.into());
        let _ = DeleteDC(dc);
        out
    }
}

fn ink(text: &str, font: &Font) -> Option<Ink> {
    // Windows must not be given an empty text: it reads where there is none.
    if text.trim().is_empty() {
        return None;
    }
    let mut units: Vec<u16> = text.encode_utf16().collect();
    let how: DRAW_TEXT_FORMAT = DT_CENTER | DT_NOPREFIX;
    with_font(font, |dc| {
        // SAFETY: the picture is `w` by `h`, 4 bytes a point, and read
        // before it is freed; the text is a live buffer.
        unsafe {
            let mut place = RECT::default();
            DrawTextW(dc, &mut units, &mut place, how | DT_CALCRECT);
            // Slanted letters lean out of their room.
            let lean = if font.italic { font.size as i32 / 3 } else { 0 };
            let (w, h) = (place.right + 2 * lean, place.bottom);
            if !(1..4000).contains(&w) || !(1..4000).contains(&h) {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let picture =
                CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let before = SelectObject(dc, picture.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            let mut place = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            DrawTextW(dc, &mut units, &mut place, how);
            let _ = GdiFlush();
            let points = std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), (w * h) as usize);
            let cover = points.iter().map(|p| p[0].max(p[1]).max(p[2])).collect();
            SelectObject(dc, before);
            let _ = DeleteObject(picture.into());
            Some(Ink { w, h, cover })
        }
    })
}

fn blend(point: &mut Rgba<u8>, [r, g, b]: [u8; 3], cover: u8) {
    let a = u32::from(cover);
    for (old, new) in point.0.iter_mut().zip([r, g, b]) {
        *old = ((u32::from(*old) * (255 - a) + u32::from(new) * a) / 255) as u8;
    }
}

/// `edge`: how thick the black line around the letters is.
fn stamp(out: &mut RgbaImage, ink: &Ink, left: i32, top: i32, color: [u8; 3], edge: f32) {
    let around = edge.ceil() as i32;
    let near: Vec<(i32, i32)> = (-around..=around)
        .flat_map(|y| (-around..=around).map(move |x| (x, y)))
        .filter(|(x, y)| ((x * x + y * y) as f32).sqrt() <= edge)
        .collect();
    for y in -around..ink.h + around {
        for x in -around..ink.w + around {
            let (px, py) = (left + x, top + y);
            if px < 0 || py < 0 || px >= out.width() as i32 || py >= out.height() as i32 {
                continue;
            }
            let point = out.get_pixel_mut(px as u32, py as u32);
            if edge > 0.0 {
                let most = near.iter().map(|(dx, dy)| ink.at(x + dx, y + dy)).max();
                blend(point, [0; 3], most.unwrap_or(0));
            }
            blend(point, color, ink.at(x, y));
        }
    }
}

fn write(out: &mut RgbaImage, text: &str, font: &Font, align: Align, color: [u8; 3], edge: f32) {
    let Some(ink) = ink(text, font) else { return };
    let side = out.width() as i32;
    let margin = (side as f32 * 0.03) as i32;
    let lines: Vec<&str> = text.lines().collect();
    let room = side - 2 * margin;
    if ink.h > room && lines.len() > 1 {
        // Too tall: closer lines, all of them inside the key.
        let last = lines.len() as i32 - 1;
        let step = (room - ink.h / (last + 1)) as f32 / last as f32;
        for (i, line) in lines.iter().enumerate() {
            if let Some(ink) = self::ink(line, font) {
                let top = margin + (step * i as f32) as i32;
                stamp(out, &ink, (side - ink.w) / 2, top, color, edge);
            }
        }
        return;
    }
    let top = match align {
        Align::Top => margin,
        Align::Middle => (side - ink.h) / 2,
        Align::Bottom => side - ink.h - margin,
    };
    stamp(out, &ink, (side - ink.w) / 2, top, color, edge);
}

/// The symbol typeface of this Windows.
fn symbols() -> &'static str {
    static NAME: OnceLock<&str> = OnceLock::new();
    NAME.get_or_init(|| {
        let is_there = |name: &str| {
            let font = Font {
                name: name.to_owned(),
                size: 12.0,
                ..Font::default()
            };
            with_font(&font, |dc| {
                let mut text = [0u16; 64];
                // SAFETY: a live buffer.
                let n = unsafe { GetTextFaceW(dc, Some(&mut text)) }.max(1) as usize;
                String::from_utf16_lossy(&text[..n - 1]) == name
            })
        };
        // Windows 11, then 10.
        ["Segoe Fluent Icons", "Segoe MDL2 Assets"]
            .into_iter()
            .find(|n| is_there(n))
            .unwrap_or("Segoe UI Symbol")
    })
}

fn sign(out: &mut RgbaImage, glyph: u32, size: f32, shift: f32, color: [u8; 3]) {
    let Some(letter) = char::from_u32(glyph) else {
        return;
    };
    let font = Font {
        name: symbols().to_owned(),
        size,
        ..Font::default()
    };
    if let Some(ink) = ink(&letter.to_string(), &font) {
        let side = out.width() as i32;
        let top = (side - ink.h) / 2 + shift as i32;
        stamp(out, &ink, (side - ink.w) / 2, top, color, 0.0);
    }
}

/// Words alone, white on black, as large as they fit.
pub fn banner(text: &str, w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 255]));
    let (iw, ih) = (w as i32, h as i32);
    let sizes = (10..=h * 5 / 8).rev().step_by(2);
    let mut inks = sizes.filter_map(|size| {
        let font = Font {
            size: size as f32,
            ..Font::default()
        };
        ink(text, &font)
    });
    // What does not fit even small loses its ends.
    let mut fits = None;
    for one in inks.by_ref() {
        let good = one.w <= iw - 8;
        fits = Some(one);
        if good {
            break;
        }
    }
    if let Some(ink) = fits {
        let (left, top) = ((iw - ink.w) / 2, (ih - ink.h) / 2);
        stamp(&mut out, &ink, left, top, [255; 3], 0.0);
    }
    out
}

/// A sign on its own, white on nothing.
pub fn sign_alone(glyph: u32, side: u32) -> RgbaImage {
    let mut black = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 255]));
    sign(&mut black, glyph, side as f32, 0.0, [255; 3]);
    for p in black.pixels_mut() {
        *p = Rgba([255, 255, 255, p[0]]);
    }
    black
}

/// The typefaces of this PC, by name.
pub fn fonts() -> &'static [String] {
    static ALL: OnceLock<Vec<String>> = OnceLock::new();
    ALL.get_or_init(|| {
        unsafe extern "system" fn each(
            font: *const LOGFONTW,
            _: *const TEXTMETRICW,
            _: u32,
            list: windows::Win32::Foundation::LPARAM,
        ) -> i32 {
            // SAFETY: Windows gives a live font; the list is the one below,
            // alive through the call.
            unsafe {
                let name = &(*font).lfFaceName;
                let n = name.iter().position(|c| *c == 0).unwrap_or(name.len());
                let list = &mut *(list.0 as *mut Vec<String>);
                list.push(String::from_utf16_lossy(&name[..n]));
            }
            1
        }
        let mut list: Vec<String> = Vec::new();
        let any = LOGFONTW {
            lfCharSet: DEFAULT_CHARSET,
            ..Default::default()
        };
        with_font(&Font::default(), |dc| {
            let to = windows::Win32::Foundation::LPARAM(&raw mut list as isize);
            // SAFETY: `each` only writes to the list, during the call.
            unsafe { EnumFontFamiliesExW(dc, &any, Some(each), to, 0) };
        });
        // Those with @ are for writing downwards.
        list.retain(|n| !n.starts_with('@'));
        list.sort_by_key(|n| n.to_lowercase());
        list.dedup();
        list
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pictures() -> Pictures {
        let name = format!("hub-pictures-{}", super::super::model::new_id());
        Pictures::new(std::env::temp_dir().join(name))
    }

    fn png(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        RgbaImage::from_pixel(w, h, Rgba(c))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    fn differ(image: &RgbaImage, from: [u8; 3]) -> usize {
        image.pixels().filter(|p| p.0[..3] != from).count()
    }

    #[test]
    fn signs_and_titles_are_written() {
        let none = pictures();
        let empty = Face::default().paint(&none, 80);
        assert_eq!(empty.dimensions(), (80, 80));
        assert_eq!(differ(&empty, [0; 3]), 0);
        let sign = Face {
            glyph: 0xE774,
            ..Face::default()
        };
        assert!(differ(&sign.paint(&none, 80), [0; 3]) > 100);
        let title = |align| Face {
            look: Some(Look {
                title: "Ciao".into(),
                align,
                ..Look::default()
            }),
            ..Face::default()
        };
        let low = title(Align::Bottom).paint(&none, 80);
        let high = title(Align::Top).paint(&none, 80);
        let rows = |i: &RgbaImage| -> Vec<u32> {
            let lit = i.enumerate_pixels().filter(|(.., p)| p[0] > 128);
            lit.map(|(_, y, _)| y).collect()
        };
        assert!(rows(&low).iter().all(|y| *y > 50));
        assert!(!rows(&high).is_empty() && rows(&high).iter().all(|y| *y < 30));
    }

    #[test]
    fn a_tall_title_stays_inside_the_key() {
        let title = |text: &str| {
            let look = Look {
                title: text.into(),
                ..Look::default()
            };
            let face = Face {
                look: Some(look),
                ..Face::default()
            };
            face.paint(&pictures(), 80)
        };
        let lit = |i: &RgbaImage, from: u32, to: u32| {
            let all = i.enumerate_pixels();
            all.filter(|(_, y, p)| (from..to).contains(y) && p[0] > 128)
                .count()
        };
        // The word above is as whole as the one below.
        let both = title("Multi\n\n\n\nMulti");
        let (high, low) = (lit(&both, 0, 30), lit(&both, 50, 80));
        assert!(high > 20 && high.abs_diff(low) <= low / 4, "{high} {low}");
        assert_eq!(lit(&both, 0, 1) + lit(&both, 79, 80), 0);
        assert!(ink("", &Font::default()).is_none());
        assert_eq!(lit(&title("\n\n\n\n\n\n"), 0, 80), 0);
    }

    #[test]
    fn a_picture_is_kept_once_and_fills_the_key() {
        let p = pictures();
        let name = p.add(&png(300, 100, [9, 80, 200, 255])).unwrap();
        assert_eq!(p.add(&png(300, 100, [9, 80, 200, 255])).unwrap(), name);
        assert!(p.add(b"no").is_err());
        assert!(p.read("../streamdeck.json").is_none());
        let mut face = Face {
            look: Some(Look {
                image: Some(name),
                ..Look::default()
            }),
            ..Face::default()
        };
        assert!(!face.time(&p, 100));
        assert_eq!(differ(&face.paint(&p, 80), [9, 80, 200]), 0);
        std::fs::remove_dir_all(&p.folder).unwrap();
    }

    #[test]
    fn a_wall_is_shared_among_the_keys() {
        let p = pictures();
        let mut image = RgbaImage::from_pixel(800, 400, Rgba([0, 0, 0, 255]));
        for (x, y, point) in image.enumerate_pixels_mut() {
            *point = Rgba([(x / 100) as u8 * 30, (y / 100) as u8 * 60, 0, 255]);
        }
        let name = p.add_image(&image).unwrap();
        let face = |at| Face {
            wall: Some(Wall {
                name: name.clone(),
                at,
                grid: (8, 4),
            }),
            ..Face::default()
        };
        let centre = |at| face(at).paint(&p, 96).get_pixel(48, 48).0;
        assert_eq!(centre((0, 0)), [0, 0, 0, 255]);
        assert_eq!(centre((7, 3)), [210, 180, 0, 255]);
        assert_eq!(Room::Wall(3, 2).moving_size(), (432, 288));
        assert_eq!(Room::Wall(8, 4).moving_size(), (576, 288));
        std::fs::remove_dir_all(&p.folder).unwrap();
    }

    #[test]
    fn a_banner_stays_in_its_room() {
        let lit = |text: &str| differ(&banner(text, 248, 58), [0; 3]);
        assert!(lit("Profilo · 1/3") > 100);
        assert!(lit(&"molto lungo ".repeat(20)) > 100);
        assert_eq!(lit(""), 0);
    }

    #[test]
    fn an_animation_goes_round() {
        let picture = Picture {
            frames: vec![RgbaImage::new(1, 1); 3],
            ends: vec![100, 150, 400],
        };
        let at = [0, 99, 100, 149, 150, 399, 400, 500].map(|ms| picture.at(ms));
        assert_eq!(at, [0, 0, 1, 1, 2, 2, 0, 1]);
    }

    #[test]
    fn the_typefaces_are_listed() {
        assert!(fonts().iter().any(|f| f == "Segoe UI"));
        assert_ne!(symbols(), "Segoe UI Symbol");
    }
}
