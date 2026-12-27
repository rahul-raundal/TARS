use std::{fs::File, io::BufReader, path::Path};

use image::{DynamicImage, ImageDecoder as _, ImageReader, Limits};

use crate::{Picture, Result};

/// A picture as large as this takes 400 MB to read.
const MOST_BYTES: u64 = 400 * 1024 * 1024;

/// A small copy of a picture, cut to fill a square of `size` pixels.
pub fn thumbnail(path: &Path, size: u32) -> Result<Picture> {
    let small = square(&open_picture(path)?, size);
    let mut pixels = small.into_rgba8();
    let (width, height) = pixels.dimensions();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Picture {
        width,
        height,
        pixels: pixels.into_raw(),
    })
}

/// Reads a picture the right way up.
pub(crate) fn open_picture(path: &Path) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(BufReader::new(File::open(path)?)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    // Phones store photos on their side and say how to turn them.
    let turned = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(turned);
    Ok(image)
}

fn square(image: &DynamicImage, size: u32) -> DynamicImage {
    let side = image.width().min(image.height()).max(1);
    let left = (image.width() - side.min(image.width())) / 2;
    let top = (image.height() - side.min(image.height())) / 2;
    let middle = image.crop_imm(left, top, side, side);
    if side <= size {
        middle
    } else {
        middle.thumbnail_exact(size, size)
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    #[test]
    fn a_wide_picture_is_cut_to_its_middle() {
        let picture = RgbaImage::from_fn(30, 10, |x, _| {
            if (10..20).contains(&x) {
                Rgba([200, 0, 10, 255])
            } else {
                Rgba([0, 0, 0, 255])
            }
        });
        let path = std::env::temp_dir().join(format!("tars-thumbnail-{}", std::process::id()));
        picture
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        let small = thumbnail(&path, 5).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((small.width, small.height), (5, 5));
        // Blue comes first.
        let color = |pixel: &[u8]| pixel[0] == 10 && pixel[2] == 200;
        assert!(small.pixels.chunks(4).all(color));
    }

    #[test]
    fn something_else_is_not_a_picture() {
        assert!(thumbnail(Path::new(file!()), 5).is_err());
    }
}
