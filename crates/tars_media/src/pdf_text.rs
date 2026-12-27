//! Reads the words in a PDF, to search for them.

use std::panic::AssertUnwindSafe;

use hayro::{
    hayro_interpret::{
        BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
        InterpreterCache, InterpreterSettings, SoftMask, TransformExt as _,
        font::{Glyph, GlyphRun},
        hayro_cmap::BfString,
        interpret_page,
    },
    kurbo::{BezPath, Point, Rect},
};

use crate::{Pdf, Result, guarded};

/// Longer files are only searched up to here.
const LONGEST: usize = 10_000_000;

impl Pdf {
    /// The words of every page. Empty for scanned pages, which are pictures.
    pub fn text(&self) -> Result<String> {
        let mut words = Words::default();
        for page in self.contents.pages().iter() {
            // One page that can't be read must not hide the others.
            let read = guarded(AssertUnwindSafe(|| {
                let (width, height) = page.render_dimensions();
                let cache = InterpreterCache::new();
                let mut context = Context::new(
                    page.initial_transform(true).to_kurbo(),
                    Rect::new(0., 0., width.into(), height.into()),
                    &cache,
                    page.xref(),
                    InterpreterSettings::default(),
                );
                interpret_page(page, &mut context, &mut words);
                Ok(())
            }));
            if read.is_err() {
                tracing::warn!("could not read the text of a PDF page");
            }
            words.end = None;
            words.text.push('\n');
            if words.text.len() > LONGEST {
                break;
            }
        }
        Ok(words.text.trim().to_owned())
    }
}

/// Collects letters in the order that the page draws them.
#[derive(Default)]
struct Words {
    text: String,
    /// Where the last letter ended.
    end: Option<Point>,
}

impl<'a> Device<'a> for Words {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for glyph in run.glyphs() {
            let transform = props.transform * glyph.transform();
            let start = transform * Point::ZERO;
            // Glyphs are drawn 1000 units to the em.
            let em = (transform * Point::new(0., 1000.) - start).hypot();
            let advance = match &**glyph {
                Glyph::Outline(glyph) => glyph.advance_width(),
                Glyph::Type3(glyph) => glyph.advance_width(),
            };
            if let Some(end) = self.end {
                if (start.y - end.y).abs() > em * 0.4 {
                    self.text.push('\n');
                } else if start.x - end.x > em * 0.15 || start.x < end.x - em {
                    self.text.push(' ');
                }
            }
            self.end = Some(transform * Point::new(f64::from(advance.unwrap_or(500.)), 0.));
            match glyph.as_unicode() {
                Some(BfString::Char(char)) => self.text.push(char),
                Some(BfString::String(text)) => self.text.push_str(&text),
                None => {}
            }
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn pop_clip(&mut self) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _is_isolated: bool,
        _is_knockout: bool,
    ) {
    }
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use crate::pdf::tests::{open, pdf_of};

    #[test]
    fn the_words_of_a_page_are_read() {
        let page = "BT /F1 12 Tf 10 80 Td (Paint the) Tj 0 -20 Td (shed) Tj \
                    60 0 Td (today) Tj ET";
        let words = open(&pdf_of(page)).unwrap().text().unwrap();
        assert_eq!(words, "Paint the\nshed today");
    }

    #[test]
    fn a_page_without_words_has_no_text() {
        let drawing = open(&pdf_of("0 0 50 50 re f")).unwrap();
        assert_eq!(drawing.text().unwrap(), "");
    }
}
