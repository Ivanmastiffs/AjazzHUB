//! Data model of a photo-based device description.
//!
//! A [`DeviceProfile`] is pure data: one official photograph and the list of
//! physical elements visible on it, each with a hotspot in coordinates
//! normalised to the full photograph (0..1 on both axes). Adding a device
//! means adding a new profile module; the photo widget and the panel do not
//! change.

use device::Model;

/// Axis-aligned rectangle in normalised photo coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NormRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl NormRect {
    /// From pixel coordinates measured on a photo of `size` pixels.
    pub fn from_px(size: [u32; 2], x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let (w, h) = (size[0] as f32, size[1] as f32);
        Self {
            x0: x0 / w,
            y0: y0 / h,
            x1: x1 / w,
            y1: y1 / h,
        }
    }

    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }

    #[cfg(test)]
    pub fn contains(&self, other: &NormRect) -> bool {
        other.x0 >= self.x0 && other.y0 >= self.y0 && other.x1 <= self.x1 && other.y1 <= self.y1
    }

    #[cfg(test)]
    pub fn overlaps(&self, other: &NormRect) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
    }
}

/// Outline of a hotspot, following the shape of the physical part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Keycaps and screens. `radius` is a fraction of the photo width.
    Rounded { rect: NormRect, radius: f32 },
    /// Knobs. Centre in normalised coordinates, radius as a fraction of the photo width.
    Circle { cx: f32, cy: f32, r: f32 },
    /// Parts with a free outline (mouse buttons): the corners in order,
    /// normalised; it may be concave.
    Polygon(&'static [[f32; 2]]),
}

impl Shape {
    pub fn bounds(&self, aspect: f32) -> NormRect {
        match *self {
            Shape::Rounded { rect, .. } => rect,
            Shape::Circle { cx, cy, r } => NormRect {
                x0: cx - r,
                y0: cy - r * aspect,
                x1: cx + r,
                y1: cy + r * aspect,
            },
            Shape::Polygon(points) => points.iter().fold(
                NormRect {
                    x0: f32::MAX,
                    y0: f32::MAX,
                    x1: f32::MIN,
                    y1: f32::MIN,
                },
                |b, [x, y]| NormRect {
                    x0: b.x0.min(*x),
                    y0: b.y0.min(*y),
                    x1: b.x1.max(*x),
                    y1: b.y1.max(*y),
                },
            ),
        }
    }
}

/// Pixel corners of a photo of `size` to normalised ones, at compile time.
pub const fn norm_points<const N: usize>(size: [u32; 2], px: [[f32; 2]; N]) -> [[f32; 2]; N] {
    let mut out = [[0.0; 2]; N];
    let mut i = 0;
    while i < N {
        out[i] = [px[i][0] / size[0] as f32, px[i][1] / size[1] as f32];
        i += 1;
    }
    out
}

/// What kind of physical part an element is; decides the panel content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    /// A key; the element id is the key id of `protocol::layout`.
    Key,
    /// The TFT display.
    Display,
    /// The rotary knob.
    Knob,
    /// A mouse button; the element id names it (see `aj179_pro::photo::button`).
    Button,
}

impl ElementKind {
    pub fn label(self) -> &'static str {
        match self {
            ElementKind::Key => i18n::tr("Tasto", "Key"),
            ElementKind::Display => i18n::tr("Display LCD", "LCD display"),
            ElementKind::Knob => i18n::tr("Manopola", "Knob"),
            ElementKind::Button => i18n::tr("Pulsante", "Button"),
        }
    }
}

/// One interactive physical part of the device.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Stable identifier. For keys, the `protocol::layout` key id, which
    /// is also the id used by the keymap and per-key lighting banks.
    pub id: &'static str,
    /// Human-readable name shown in labels and in the panel.
    pub name: &'static str,
    pub kind: ElementKind,
    pub shape: Shape,
}

/// English names of the photo's elements whose Italian ones differ.
const ELEMENT_EN: &[(&str, &str)] = &[
    ("Display LCD", "LCD display"),
    ("Manopola", "Knob"),
    ("Shift sinistro", "Left Shift"),
    ("Shift destro", "Right Shift"),
    ("Freccia su", "Up arrow"),
    ("Freccia giù", "Down arrow"),
    ("Freccia sinistra", "Left arrow"),
    ("Freccia destra", "Right arrow"),
    ("Ctrl sinistro", "Left Ctrl"),
    ("Ctrl destro", "Right Ctrl"),
    ("Alt sinistro", "Left Alt"),
    ("Alt destro", "Right Alt"),
    ("Barra spaziatrice", "Space bar"),
    ("Fine", "End"),
    ("Pulsante sinistro", "Left button"),
    ("Pulsante destro", "Right button"),
    ("Rotella su", "Wheel up"),
    ("Clic rotella", "Wheel click"),
    ("Rotella", "Wheel"),
    ("Rotella giù", "Wheel down"),
    ("Pulsante DPI", "DPI button"),
    ("Pulsante superiore", "Top button"),
    ("Avanti", "Forward"),
    ("Indietro", "Back"),
];

impl Element {
    /// The name shown, in the interface language.
    pub fn label(&self) -> &'static str {
        i18n::lookup(self.name, ELEMENT_EN)
    }
}

/// The official photograph a profile is drawn on.
#[derive(Debug, Clone, Copy)]
pub struct PhotoAsset {
    /// Texture cache key.
    pub id: &'static str,
    /// File name in `assets/<maker>/<device>/`, listed in NOTICE.
    pub file_name: &'static str,
    pub bytes: &'static [u8],
    /// Pixel size of the file.
    pub size: [u32; 2],
    /// Corner radius, in photo pixels, of the product body when it is a
    /// rounded rectangle (a keyboard seen from above). The cut-out then
    /// follows that clean shape instead of the noisy photo edge.
    pub body_radius: Option<f32>,
    /// Area actually shown: the product without the empty background.
    pub crop: NormRect,
    /// Colours of the same model the user can pick; the first is this
    /// photo. Empty when there is only one.
    pub colors: &'static [ColorVariant],
}

/// Another colour of the same model: an official photo drawn in place of
/// the main one. The device does not report its colour, the user picks it.
#[derive(Debug, Clone, Copy)]
pub struct ColorVariant {
    /// Stored in the settings.
    pub id: &'static str,
    /// Italian name, translated through [`COLOR_EN`].
    pub name: &'static str,
    /// Shown in the colour picker.
    pub swatch: [u8; 3],
    pub file_name: &'static str,
    pub bytes: &'static [u8],
    /// The product in this photo, in its pixels: it is scaled onto the
    /// main photo's product, so every hotspot keeps its place.
    pub body: [u32; 4],
}

const COLOR_EN: &[(&str, &str)] = &[
    ("Bianco", "White"),
    ("Nero", "Black"),
    ("Azzurro", "Blue"),
    ("Arancione", "Orange"),
    ("Viola", "Purple"),
    ("Nero e grigio", "Black and grey"),
    ("Blu e lampone", "Blue and raspberry"),
    ("Bianco e lilla", "White and lilac"),
];

impl ColorVariant {
    pub fn label(&self) -> &'static str {
        i18n::lookup(self.name, COLOR_EN)
    }
}

/// Colour chosen for each photo (by photo id); the main one when absent.
static CHOSEN: std::sync::RwLock<Vec<(&'static str, &'static str)>> =
    std::sync::RwLock::new(Vec::new());

/// Picks the colour `color` (a [`ColorVariant::id`]) for `photo`.
pub fn set_color(photo: &PhotoAsset, color: &str) {
    if let Ok(mut chosen) = CHOSEN.write() {
        chosen.retain(|(p, _)| *p != photo.id);
        // A colour this photo does not come in shows its first one.
        if let Some(v) = photo.colors.iter().find(|c| c.id == color) {
            chosen.push((photo.id, v.id));
        }
    }
}

impl PhotoAsset {
    /// How it leans on the home screen: a mouse and a headset are not
    /// rectangles.
    pub fn body(&self) -> crate::tilt::Body {
        if self.id == crate::devices::logitech::g435::PHOTO.id {
            crate::tilt::Body::Headset
        } else if self.body_radius.is_some()
            || self.id == crate::devices::logitech::k120::photo::PHOTO_ID
            || device::streamdeck::Kind::with_id(self.id).is_some()
        {
            // Flat: what is drawn on its keys leans as they do.
            crate::tilt::Body::Slab
        } else {
            crate::tilt::Body::Rounded
        }
    }

    /// Width / height of the shown (cropped) area, in pixels.
    pub fn crop_aspect(&self) -> f32 {
        (self.crop.width() * self.size[0] as f32) / (self.crop.height() * self.size[1] as f32)
    }

    /// Photo width / height; turns a width-relative length into a height-relative one.
    pub fn aspect(&self) -> f32 {
        self.size[0] as f32 / self.size[1] as f32
    }

    /// The colour shown: the one picked, else the first.
    pub fn color(&self) -> Option<&'static ColorVariant> {
        let picked = CHOSEN
            .read()
            .ok()
            .and_then(|c| c.iter().find(|(p, _)| *p == self.id).map(|(_, v)| *v));
        picked
            .and_then(|id| self.colors.iter().find(|c| c.id == id))
            .or(self.colors.first())
    }
}

/// Everything the configurator needs to show one device.
#[derive(Debug, Clone)]
pub struct DeviceProfile {
    pub model: Model,
    pub name: &'static str,
    /// Layout variant the photo and hotspots correspond to.
    pub variant: &'static str,
    pub photo: PhotoAsset,
    pub elements: Vec<Element>,
}

impl DeviceProfile {
    pub fn element(&self, id: &str) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }
}
