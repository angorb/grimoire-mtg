//! Grid thumbnails (M7, NFR-03).
//!
//! A thumbnail is made locally from a cached "normal" card image, so it never
//! costs a Scryfall request (NET-04). It is 336 px wide: a grid tile is at
//! least 168 CSS px, which is 336 device pixels on a 2x screen. That is about
//! half the pixels of "normal" (488 × 680), so the web view holds about half
//! the decoded memory per image.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageReader};

/// Width of a grid thumbnail in pixels.
pub const THUMB_WIDTH: u32 = 336;

const JPEG_QUALITY: u8 = 85;

/// A thumbnail ready to cache and serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ThumbError {
    #[error("could not read the source image: {0}")]
    Decode(#[source] image::ImageError),
    #[error("could not encode the thumbnail: {0}")]
    Encode(#[source] image::ImageError),
    #[error("could not read the source image: {0}")]
    Io(#[from] std::io::Error),
}

/// Makes a thumbnail from a card image. An image no wider than
/// [`THUMB_WIDTH`] is returned as it is. Anything else becomes a JPEG
/// [`THUMB_WIDTH`] wide, keeping the aspect ratio.
pub fn make_thumbnail(source: &[u8], content_type: &str) -> Result<Thumbnail, ThumbError> {
    let img = ImageReader::new(Cursor::new(source))
        .with_guessed_format()?
        .decode()
        .map_err(ThumbError::Decode)?;
    if img.width() <= THUMB_WIDTH {
        return Ok(Thumbnail {
            bytes: source.to_vec(),
            content_type: content_type.to_owned(),
        });
    }
    let height = scaled_height(img.width(), img.height());
    // JPEG has no alpha: the transparent corners of a "png" source lose it.
    let small = DynamicImage::ImageRgb8(img.to_rgb8()).resize_exact(
        THUMB_WIDTH,
        height,
        FilterType::Triangle,
    );
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
        .encode_image(&small)
        .map_err(ThumbError::Encode)?;
    Ok(Thumbnail {
        bytes,
        content_type: "image/jpeg".to_owned(),
    })
}

fn scaled_height(width: u32, height: u32) -> u32 {
    let h = (u64::from(height) * u64::from(THUMB_WIDTH) + u64::from(width) / 2) / u64::from(width);
    u32::try_from(h).unwrap_or(u32::MAX).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, RgbImage};

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let img = RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    fn size_of(bytes: &[u8]) -> (u32, u32) {
        let img = image::load_from_memory(bytes).unwrap();
        (img.width(), img.height())
    }

    #[test]
    fn normal_card_image_becomes_a_336px_jpeg() {
        let t = make_thumbnail(&jpeg(488, 680), "image/jpeg").unwrap();
        assert_eq!(t.content_type, "image/jpeg");
        assert_eq!(size_of(&t.bytes), (336, 468));
    }

    #[test]
    fn png_source_becomes_a_jpeg() {
        let img = image::RgbaImage::from_pixel(745, 1040, image::Rgba([10, 20, 30, 0]));
        let mut png = Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png).unwrap();
        let t = make_thumbnail(png.get_ref(), "image/png").unwrap();
        assert_eq!(t.content_type, "image/jpeg");
        assert_eq!(size_of(&t.bytes), (336, 469));
    }

    #[test]
    fn small_image_is_kept_as_is() {
        let src = jpeg(146, 204);
        let t = make_thumbnail(&src, "image/jpeg").unwrap();
        assert_eq!(t.bytes, src);
        assert_eq!(t.content_type, "image/jpeg");
    }

    #[test]
    fn broken_image_is_an_error() {
        assert!(matches!(
            make_thumbnail(b"not an image", "image/jpeg"),
            Err(ThumbError::Decode(_))
        ));
        let mut cut = jpeg(488, 680);
        cut.truncate(200);
        assert!(make_thumbnail(&cut, "image/jpeg").is_err());
    }

    #[test]
    fn height_keeps_the_aspect_ratio() {
        assert_eq!(scaled_height(488, 680), 468);
        assert_eq!(scaled_height(672, 936), 468);
        assert_eq!(scaled_height(10_000, 1), 1);
    }
}
