use std::path::Path;

use hayro::{
    PixmapSettings, RenderCache, RenderSettings, hayro_interpret::InterpreterSettings,
    hayro_syntax::Pdf as Contents,
};

use crate::{MOST_PIXELS, MediaError, Picture, Result, guarded, to_bgra};

/// An open PDF.
pub struct Pdf {
    pub(crate) contents: Contents,
}

impl Pdf {
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)?;
        guarded(|| {
            let contents = Contents::new(bytes).map_err(|_| MediaError::Pdf)?;
            Ok(Self { contents })
        })
    }

    /// The width and height of each page, in points.
    pub fn pages(&self) -> Vec<(f32, f32)> {
        self.contents
            .pages()
            .iter()
            .map(|page| page.render_dimensions())
            .collect()
    }

    /// Draws a page on white, as wide as `width` pixels.
    pub fn draw(&self, page: usize, width: u32) -> Result<Picture> {
        let pages = self.contents.pages();
        let page = pages.get(page).ok_or(MediaError::Page)?;
        let (page_width, page_height) = page.render_dimensions();
        let scale = width as f32 / page_width;
        if !scale.is_finite() || width as f32 * page_height * scale > MOST_PIXELS {
            return Err(MediaError::Size);
        }
        guarded(std::panic::AssertUnwindSafe(|| {
            let map = hayro::render(
                page,
                &RenderCache::new(),
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    ..PixmapSettings::default()
                },
            );
            let (width, height) = (u32::from(map.width()), u32::from(map.height()));
            let mut pixels = map.data_as_u8_slice().to_vec();
            to_bgra(&mut pixels);
            for pixel in pixels.as_chunks_mut::<4>().0 {
                let alpha = u32::from(pixel[3]);
                for part in &mut pixel[..3] {
                    *part = ((u32::from(*part) * alpha + 255 * (255 - alpha)) / 255) as u8;
                }
                pixel[3] = 255;
            }
            Ok(Picture {
                width,
                height,
                pixels,
            })
        }))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    pub(crate) fn open(contents: &[u8]) -> Result<Pdf> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("tars-{}-{number}.pdf", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, contents).unwrap();
        let pdf = Pdf::open(&path);
        std::fs::remove_file(&path).unwrap();
        pdf
    }

    /// One page of 200 by 100 points.
    pub(crate) fn pdf_of(content: &str) -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R \
             /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> >>".to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
        ];
        let mut file = "%PDF-1.4\n".to_owned();
        let mut places = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            places.push(file.len());
            file += &format!("{} 0 obj\n{object}\nendobj\n", index + 1);
        }
        let table = file.len();
        file += "xref\n0 5\n0000000000 65535 f \n";
        for place in places {
            file += &format!("{place:010} 00000 n \n");
        }
        file += &format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF");
        file.into_bytes()
    }

    #[test]
    fn a_page_is_drawn_on_white() {
        // A black square in the lower left.
        let pdf = open(&pdf_of("0 0 0 rg 0 0 50 50 re f")).unwrap();
        assert_eq!(pdf.pages(), [(200., 100.)]);
        let drawn = pdf.draw(0, 400).unwrap();
        assert_eq!((drawn.width, drawn.height), (400, 200));
        let at = |x: usize, y: usize| &drawn.pixels[(y * 400 + x) * 4..][..4];
        assert_eq!(at(20, 180), [0, 0, 0, 255]);
        assert_eq!(at(300, 20), [255; 4]);
        assert!(matches!(pdf.draw(1, 400), Err(MediaError::Page)));
    }

    #[test]
    fn something_else_is_not_a_pdf() {
        assert!(open(b"hello").is_err());
    }
}
