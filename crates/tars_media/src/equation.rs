use ratex_layout::{LayoutOptions, layout, to_display_list};
use ratex_svg::{SvgOptions, render_to_svg};
use ratex_types::{color::Color, math_style::MathStyle};
use resvg::usvg;

use crate::{MediaError, Picture, Result, Rgb, draw_svg, guarded};

/// Space around an equation, as slanted letters stick out a little.
const EDGE: f32 = 1.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EquationStyle {
    /// The height of its letters, in pixels.
    pub size: f32,
    /// Pixels on screen for each of those.
    pub scale: f32,
    pub color: Rgb,
    /// On a line of its own, where fractions and limits have more room.
    pub is_block: bool,
}

/// An equation and where it sits on a line. Sizes are in pixels before
/// [`EquationStyle::scale`].
#[derive(Debug, Clone, PartialEq)]
pub struct Equation {
    pub picture: Picture,
    pub width: f32,
    pub height: f32,
    /// From the top to the line that letters stand on.
    pub baseline: f32,
}

/// The library measures in points.
fn points(pixels: f32) -> f64 {
    f64::from(pixels) * 0.75
}

/// An equation as an SVG file, and how far it goes below the line that letters
/// stand on, in pixels.
pub fn equation_svg(source: &str, size: f32, is_block: bool) -> Result<(String, f32)> {
    guarded(|| {
        let style = EquationStyle {
            size,
            scale: 1.,
            color: Rgb(0, 0, 0),
            is_block,
        };
        let (svg, baseline) = write_svg(source, style)?;
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default())?;
        Ok((svg, tree.size().height() - baseline))
    })
}

/// Draws LaTeX. The error says what is wrong with it.
pub fn equation(source: &str, style: EquationStyle) -> Result<Equation> {
    guarded(|| {
        let (svg, baseline) = write_svg(source, style)?;
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default())?;
        Ok(Equation {
            width: tree.size().width(),
            height: tree.size().height(),
            baseline,
            picture: draw_svg(&tree, style.scale)?,
        })
    })
}

/// The SVG and where its baseline is.
fn write_svg(source: &str, style: EquationStyle) -> Result<(String, f32)> {
    let tree = ratex_parser::parser::parse(source)
        .map_err(|error| MediaError::Source(error.to_string()))?;
    let part = |part: u8| f32::from(part) / 255.;
    let Rgb(red, green, blue) = style.color;
    let options = LayoutOptions {
        style: if style.is_block {
            MathStyle::Display
        } else {
            MathStyle::Text
        },
        color: Color::rgb(part(red), part(green), part(blue)),
        ..LayoutOptions::default()
    };
    let list = to_display_list(&layout(&tree, &options));
    let svg = render_to_svg(
        &list,
        &SvgOptions {
            font_size: points(style.size),
            padding: points(EDGE),
            stroke_width: points(style.size) * 0.04,
            embed_glyphs: true,
            ..SvgOptions::default()
        },
    );
    Ok((svg, list.height as f32 * style.size + EDGE))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letter E has nothing below the line it stands on.
    #[test]
    fn letters_stand_on_the_baseline() {
        for source in ["E", "E=mc^2", "M^2"] {
            let drawn = equation(source, STYLE).unwrap();
            let row = drawn.picture.width as usize * 4;
            let rows = drawn.picture.pixels.chunks(row);
            let inked = rows
                .enumerate()
                .filter(|(_, row)| row.chunks(4).any(|pixel| pixel[3] > 128));
            let lowest = inked.map(|(row, _)| row + 1).max().unwrap() as f32 / STYLE.scale;
            assert!((lowest - drawn.baseline).abs() < 1., "{source}: {lowest}");
        }
    }

    const STYLE: EquationStyle = EquationStyle {
        size: 16.,
        scale: 2.,
        color: Rgb(255, 0, 0),
        is_block: true,
    };

    #[test]
    fn an_equation_is_drawn_in_its_colour() {
        let drawn = equation(r"\frac{a}{b} + \sqrt{x^2}", STYLE).unwrap();
        assert!(drawn.width > 40. && drawn.height > 25.);
        assert!(drawn.baseline > 10. && drawn.baseline < drawn.height);
        let solid = drawn
            .picture
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] == 255)
            .collect::<Vec<_>>();
        assert!(!solid.is_empty());
        assert!(solid.iter().all(|pixel| **pixel == [0, 0, 255, 255]));
    }

    #[test]
    fn a_fraction_on_a_line_of_text_is_smaller() {
        let height = |is_block| {
            let style = EquationStyle { is_block, ..STYLE };
            equation(r"\frac{a}{b}", style).unwrap().height
        };
        assert!(height(false) < height(true));
    }

    #[test]
    fn an_svg_says_how_far_it_goes_below_the_line() {
        let (svg, below) = equation_svg("E", 16., false).unwrap();
        assert!(svg.starts_with("<svg") && !svg.contains("<script"));
        assert!((0.0..=2.).contains(&below), "{below}");
        let (_, below) = equation_svg(r"\frac{a}{b}", 16., true).unwrap();
        assert!(below > 5., "{below}");
        assert!(equation_svg(r"\frac{1}{", 16., true).is_err());
    }

    #[test]
    fn mistakes_are_explained_and_never_fatal() {
        for bad in [r"\frac{1}{", r"\nosuch{x}", "{{{{{", r"x^^2"] {
            assert!(
                matches!(equation(bad, STYLE), Err(MediaError::Source(why)) if !why.is_empty()),
                "{bad}"
            );
        }
        // Nothing to draw is not a crash either.
        let _ = equation("", STYLE);
    }
}
