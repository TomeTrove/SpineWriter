//! Pictures for MOBI. JPEG and GIF are kept as they are when they are small enough. PNG and WebP are
//! converted to JPEG, and larger pictures are made smaller. Other formats (SVG, for example) are left
//! out, because MOBI cannot show them.

use std::collections::HashMap;
use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageReader, Rgb, RgbImage};

/// Longest side a picture may have. Larger pictures are scaled down.
const MAX_SIDE: u32 = 2048;
const JPEG_QUALITY: u8 = 85;

#[derive(Default)]
pub struct Images {
    /// Picture data by record order. Picture number n in the text is `records[n - 1]`.
    pub records: Vec<Vec<u8>>,
    /// Pictures that were left out, each with its name and the reason.
    pub skipped: Vec<String>,
    seen: HashMap<String, Option<u32>>,
}

impl Images {
    /// The picture number (from 1) of the named file, adding it the first time it is asked for.
    /// None when the picture cannot be shown.
    pub fn index_for(&mut self, name: &str, read: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Option<u32> {
        if let Some(number) = self.seen.get(name) {
            return *number;
        }
        let number = match read(name).and_then(|bytes| convert(&bytes)) {
            Ok(bytes) => {
                self.records.push(bytes);
                Some(self.records.len() as u32)
            }
            Err(reason) => {
                self.skipped.push(format!("{name}: {reason}"));
                None
            }
        };
        self.seen.insert(name.to_string(), number);
        number
    }
}

#[derive(PartialEq)]
enum Format {
    Jpeg,
    Gif,
    Png,
    Webp,
}

fn sniff(bytes: &[u8]) -> Result<Format, String> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok(Format::Jpeg)
    } else if bytes.starts_with(b"GIF8") {
        Ok(Format::Gif)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Ok(Format::Png)
    } else if bytes.len() >= 12 && bytes[0..4] == *b"RIFF" && bytes[8..12] == *b"WEBP" {
        Ok(Format::Webp)
    } else if String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).contains("<svg") {
        Err("SVG pictures are not supported by MOBI".to_string())
    } else {
        Err("not a JPEG, GIF, PNG or WebP picture".to_string())
    }
}

/// The bytes to store for a picture: unchanged when it can be used as it is, otherwise a JPEG.
pub fn convert(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let format = sniff(bytes)?;
    let reader = || ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string());
    let (width, height) = reader()?.into_dimensions().map_err(|e| e.to_string())?;
    if matches!(format, Format::Jpeg | Format::Gif) && width.max(height) <= MAX_SIDE {
        return Ok(bytes.to_vec());
    }
    let mut picture = reader()?.decode().map_err(|e| e.to_string())?;
    if picture.width().max(picture.height()) > MAX_SIDE {
        picture = picture.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    let mut out = Vec::new();
    DynamicImage::ImageRgb8(flatten(&picture))
        .write_with_encoder(JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY))
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Lays a picture with transparency over white, since JPEG has no transparency.
fn flatten(picture: &DynamicImage) -> RgbImage {
    let rgba = picture.to_rgba8();
    let mut out = RgbImage::new(rgba.width(), rgba.height());
    for (x, y, pixel) in rgba.enumerate_pixels() {
        let alpha = pixel[3] as u32;
        let over_white = |c: u8| ((c as u32 * alpha + 255 * (255 - alpha)) / 255) as u8;
        out.put_pixel(x, y, Rgb([over_white(pixel[0]), over_white(pixel[1]), over_white(pixel[2])]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    fn encode(picture: DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        picture.write_to(&mut buf, format).unwrap();
        buf.into_inner()
    }

    #[test]
    fn a_small_jpeg_is_kept_as_it_is() {
        let jpeg = encode(DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 8, Rgb([10, 20, 30]))), ImageFormat::Jpeg);
        assert_eq!(convert(&jpeg).unwrap(), jpeg);
    }

    #[test]
    fn a_png_with_transparency_becomes_a_jpeg() {
        let png = encode(DynamicImage::ImageRgba8(RgbaImage::from_pixel(12, 12, Rgba([255, 0, 0, 128]))), ImageFormat::Png);
        let out = convert(&png).unwrap();
        assert_eq!(&out[0..3], &[0xFF, 0xD8, 0xFF]);
    }

    #[test]
    fn a_large_picture_is_scaled_down() {
        let png = encode(DynamicImage::ImageRgb8(RgbImage::from_pixel(3000, 100, Rgb([1, 2, 3]))), ImageFormat::Png);
        let out = convert(&png).unwrap();
        let (w, h) = ImageReader::new(Cursor::new(&out)).with_guessed_format().unwrap().into_dimensions().unwrap();
        assert!(w <= MAX_SIDE && h <= MAX_SIDE, "{w}x{h}");
    }

    #[test]
    fn svg_is_left_out_with_a_reason() {
        let err = convert(b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"></svg>").unwrap_err();
        assert!(err.contains("SVG"), "{err}");
    }

    #[test]
    fn repeated_names_are_counted_once() {
        let jpeg = encode(DynamicImage::ImageRgb8(RgbImage::from_pixel(4, 4, Rgb([9, 9, 9]))), ImageFormat::Jpeg);
        let read = |name: &str| -> Result<Vec<u8>, String> {
            if name == "a.jpg" { Ok(jpeg.clone()) } else { Err("missing".to_string()) }
        };
        let mut images = Images::default();
        assert_eq!(images.index_for("a.jpg", &read), Some(1));
        assert_eq!(images.index_for("a.jpg", &read), Some(1));
        assert_eq!(images.index_for("b.jpg", &read), None);
        assert_eq!(images.records.len(), 1);
        assert_eq!(images.skipped.len(), 1);
    }
}
