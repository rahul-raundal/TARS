//! Turns equations, diagrams, code and PDF pages into pictures or colours, and
//! plays video and sound.
//!
//! This crate knows nothing about notes or the window. It is slow compared with
//! drawing text, so call it away from the UI thread.

mod backdrop;
mod code;
mod diagram;
mod dot_font;
mod equation;
mod pdf;
mod pdf_text;
mod player;
mod thumbnail;
mod web;

pub use backdrop::{Backdrop, BackdropSource, Scene, Tone, backdrop, luminance, scene_thumbnail};
pub use code::{Token, highlight, language_name, languages};
pub use diagram::{chart, chart_png, diagram, diagram_svg};
pub use dot_font::{DOT_FONT, dot_fonts};
pub use equation::{Equation, EquationStyle, equation, equation_svg};
pub use pdf::Pdf;
pub use player::{Player, PlayerState};
pub use thumbnail::thumbnail;
pub use web::{Fetched, fetch, fetch_private};

/// A drawn picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Blue, green, red and alpha of each pixel, row by row.
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    /// The user can fix this, so it says what is wrong with what they wrote.
    #[error("{0}")]
    Source(String),
    #[error("the picture is empty or too large")]
    Size,
    #[error("the drawing can't be read")]
    Svg(#[from] resvg::usvg::Error),
    #[error("this PDF can't be opened")]
    Pdf,
    #[error("this page doesn't exist")]
    Page,
    #[error("this picture can't be read")]
    Image(#[from] image::ImageError),
    #[error("could not read the file")]
    Read(#[from] std::io::Error),
    #[error("Windows could not play or load it")]
    #[cfg(windows)]
    Windows(#[from] windows::core::Error),
    #[error("the server answered {0}")]
    Status(u32),
    #[error("it is larger than {0} MB")]
    TooLarge(u64),
    #[error("this only works on Windows")]
    NotSupported,
}

pub type Result<T, E = MediaError> = std::result::Result<T, E>;

/// Larger pictures would use too much memory.
const MOST_PIXELS: f32 = 40_000_000.;

/// Changes colours that are multiplied by their alpha, from red first to blue
/// first, into what [`Picture`] holds.
fn to_bgra(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [red, green, blue, alpha] = *pixel;
        let whole = |part: u8| match alpha {
            0 => 0,
            255 => part,
            _ => (u32::from(part) * 255 / u32::from(alpha)).min(255) as u8,
        };
        *pixel = [whole(blue), whole(green), whole(red), alpha];
    }
}

fn draw_map(tree: &resvg::usvg::Tree, scale: f32) -> Result<resvg::tiny_skia::Pixmap> {
    let size = tree.size();
    let (width, height) = (
        (size.width() * scale).ceil(),
        (size.height() * scale).ceil(),
    );
    if width * height > MOST_PIXELS {
        return Err(MediaError::Size);
    }
    let mut map =
        resvg::tiny_skia::Pixmap::new(width as u32, height as u32).ok_or(MediaError::Size)?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(tree, transform, &mut map.as_mut());
    Ok(map)
}

/// Draws an SVG at `scale` times its size.
fn draw_svg(tree: &resvg::usvg::Tree, scale: f32) -> Result<Picture> {
    let map = draw_map(tree, scale)?;
    let (width, height) = (map.width(), map.height());
    let mut pixels = map.take();
    to_bgra(&mut pixels);
    Ok(Picture {
        width,
        height,
        pixels,
    })
}

/// Runs code that reads what the user wrote. These libraries are young, and a
/// bug in them must not close Tars.
fn guarded<T>(draw: impl FnOnce() -> Result<T> + std::panic::UnwindSafe) -> Result<T> {
    std::panic::catch_unwind(draw)
        .unwrap_or_else(|_| Err(MediaError::Source("Tars can't draw this".into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_out_whole_and_blue_first() {
        let mut pixels = [100, 50, 0, 100, 1, 2, 3, 255, 0, 0, 0, 0];
        to_bgra(&mut pixels);
        assert_eq!(pixels, [0, 127, 255, 100, 3, 2, 1, 255, 0, 0, 0, 0]);
    }
}
