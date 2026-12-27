//! Draws the icon of the app in every size that Windows asks for.
//!
//! ```powershell
//! cargo run -p tars_media --example make_icon
//! ```

use std::{error::Error, fs::File, path::Path};

use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
};
use resvg::{tiny_skia, usvg};

const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

fn main() -> Result<(), Box<dyn Error>> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tars/assets");
    let drawing = std::fs::read(folder.join("tars.svg"))?;
    let drawing = usvg::Tree::from_data(&drawing, &usvg::Options::default())?;
    let mut frames = Vec::with_capacity(SIZES.len());
    for size in SIZES {
        let mut picture = tiny_skia::Pixmap::new(size, size).ok_or("the size is wrong")?;
        let scale = size as f32 / drawing.size().width();
        let place = tiny_skia::Transform::from_scale(scale, scale);
        resvg::render(&drawing, place, &mut picture.as_mut());
        let pixels: Vec<u8> = picture
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let pixel = pixel.demultiply();
                [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
            })
            .collect();
        let color = ExtendedColorType::Rgba8;
        frames.push(IcoFrame::as_png(&pixels, size, size, color)?);
    }
    IcoEncoder::new(File::create(folder.join("tars.ico"))?).encode_images(&frames)?;
    Ok(())
}
