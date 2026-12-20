//! Logos the user picks for items: turning any picture into the small PNG kept
//! in [`svm_domain::VaultItem::custom_icon`], and that PNG into an image to show.

use std::{io::Cursor, path::Path, sync::Arc};

use gpui_kit::{Image, ImageFormat, SharedString};
use image::{imageops::FilterType, DynamicImage, ImageDecoder as _, ImageReader, Limits};
use svm_domain::MAX_CUSTOM_ICON_BYTES;

use crate::i18n::tr;

/// Largest side of a saved logo. Smaller sizes are tried for a picture that does
/// not compress into [`MAX_CUSTOM_ICON_BYTES`].
const SIDES: [u32; 3] = [128, 96, 64];
const MAX_SOURCE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_SOURCE_SIDE: u32 = 12_000;

/// Reads the picture at `path` and makes a logo of it, see [`prepare`].
pub fn prepare_file(path: &Path) -> Result<String, SharedString> {
    let unreadable = |_| tr("Could not load the selected image file.");
    if std::fs::metadata(path).map_err(unreadable)?.len() > MAX_SOURCE_BYTES {
        return Err(tr("The image is too large (at most 20 MB)."));
    }
    prepare(&std::fs::read(path).map_err(unreadable)?)
}

/// Makes a logo of a picture: scaled down, turned upright, and encoded again, which
/// leaves out metadata such as the place a photo was taken. Base64 of a PNG.
pub fn prepare(bytes: &[u8]) -> Result<String, SharedString> {
    let picture = decode_picture(bytes)
        .map_err(|_| tr("Could not load the selected image file."))?
        .to_rgba8();
    let picture = DynamicImage::ImageRgba8(picture);
    for side in SIDES {
        let scaled = if picture.width().max(picture.height()) > side {
            picture.resize(side, side, FilterType::Lanczos3)
        } else {
            picture.clone()
        };
        let mut png = Vec::new();
        let encoded = scaled.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png);
        if encoded.is_ok() && png.len() <= MAX_CUSTOM_ICON_BYTES {
            return Ok(svm_crypto::base64_encode(&png));
        }
    }
    Err(tr("Could not load the selected image file."))
}

fn decode_picture(bytes: &[u8]) -> image::ImageResult<DynamicImage> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// The image of a saved logo. An imported file may hold anything, so the size the
/// PNG declares is checked before anyone decodes it.
pub fn image(custom_icon: &str) -> Option<Arc<Image>> {
    if custom_icon.is_empty() {
        return None;
    }
    let png = svm_crypto::base64_decode(custom_icon).ok()?;
    let side = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
    let allowed = 1..=SIDES[0];
    if !png.starts_with(b"\x89PNG\r\n\x1a\n")
        || !allowed.contains(&side(16)?)
        || !allowed.contains(&side(20)?)
    {
        return None;
    }
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, png)))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A picture no compression makes smaller, in `format`.
    pub fn noise(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
        let mut state = 1u32;
        let pixels = image::RgbImage::from_fn(width, height, |_, _| {
            image::Rgb([(); 3].map(|()| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            }))
        });
        let mut bytes = Vec::new();
        pixels
            .write_to(&mut Cursor::new(&mut bytes), format)
            .expect("encode");
        bytes
    }

    fn saved(icon: &str) -> DynamicImage {
        let png = svm_crypto::base64_decode(icon).expect("base64");
        assert!(png.len() <= MAX_CUSTOM_ICON_BYTES);
        image::load_from_memory_with_format(&png, image::ImageFormat::Png).expect("png")
    }

    #[test]
    fn pictures_become_small_pngs_of_the_same_shape() {
        use image::ImageFormat::{Bmp, Gif, Jpeg, Png, WebP};
        for format in [Png, Jpeg, Gif, Bmp, WebP] {
            let icon = prepare(&noise(400, 200, format)).expect("logo");
            let logo = saved(&icon);
            assert_eq!((logo.width(), logo.height()), (128, 64), "{format:?}");
            assert!(svm_domain::is_custom_icon(&icon) && image(&icon).is_some());
        }
        // Small ones are not blown up.
        let small = saved(&prepare(&noise(20, 30, Png)).expect("logo"));
        assert_eq!((small.width(), small.height()), (20, 30));
        assert!(prepare(b"<svg/>").is_err() && prepare(b"").is_err());
    }

    #[test]
    fn photos_are_turned_upright_and_lose_their_metadata() {
        let jpeg = noise(40, 20, image::ImageFormat::Jpeg);
        // EXIF with the single entry Orientation = 6 (a quarter turn).
        let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut photo = jpeg[..2].to_vec();
        photo.extend([0xFF, 0xE1]);
        photo.extend((exif.len() as u16 + 2).to_be_bytes());
        photo.extend(exif);
        photo.extend(&jpeg[2..]);
        let icon = prepare(&photo).expect("logo");
        let logo = saved(&icon);
        assert_eq!((logo.width(), logo.height()), (20, 40));
        let png = svm_crypto::base64_decode(&icon).expect("base64");
        assert!(!png.windows(4).any(|w| w == b"Exif" || w == b"eXIf"));
    }

    #[test]
    fn saved_logos_with_a_huge_declared_size_are_refused() {
        let icon = prepare(&noise(16, 16, image::ImageFormat::Png)).expect("logo");
        let mut png = svm_crypto::base64_decode(&icon).expect("base64");
        png[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        assert!(image(&svm_crypto::base64_encode(&png)).is_none());
        assert!(image("not base64!").is_none() && image("").is_none());
    }
}
