//! Logitech's picture of the K120, with the Italian letters.

use crate::configurator::profile::{DeviceProfile, NormRect, PhotoAsset};
use device::Model;
use std::sync::LazyLock;

const SIZE: [u32; 2] = [1600, 800];

/// It is flat as the other keyboards, though its picture is not cut as a
/// rounded rectangle.
pub const PHOTO_ID: &str = "k120";

pub static PROFILE: LazyLock<DeviceProfile> = LazyLock::new(|| DeviceProfile {
    model: Model::K120,
    name: Model::K120.name(),
    variant: "",
    // Logitech's picture (see NOTICE), already without a background.
    photo: PhotoAsset {
        id: PHOTO_ID,
        file_name: "photo.png",
        bytes: include_bytes!("../../../../assets/logitech/k120/photo.png"),
        size: SIZE,
        body_radius: None,
        // With a little nothing around: leaning, its edge stays clean.
        crop: NormRect::from_px(SIZE, 109.0, 164.0, 1496.0, 651.0),
        colors: &[],
    },
    // Nothing on it can be changed.
    elements: Vec::new(),
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_leans_as_a_keyboard() {
        assert_eq!(PROFILE.photo.body(), crate::tilt::Body::Slab);
    }

    /// The picture is as large as told, and the crop is the keyboard with
    /// four pixels around.
    #[test]
    fn the_crop_is_the_keyboard() {
        let photo = &PROFILE.photo;
        let image = image::load_from_memory(photo.bytes).unwrap().to_rgba8();
        assert_eq!([image.width(), image.height()], photo.size);
        let there = image.enumerate_pixels().filter(|(.., p)| p[3] > 0);
        let start = (u32::MAX, u32::MAX, 0, 0);
        let found = there.fold(start, |b, (x, y, _)| {
            (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1))
        });
        assert_eq!(found, (113, 168, 1492, 647));
    }
}
