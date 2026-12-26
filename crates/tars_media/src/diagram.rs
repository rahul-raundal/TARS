use std::sync::LazyLock;

use merman::{
    OperationControl, RenderOutput, RenderRequest, Renderer, SvgRequest,
    svg::SvgPipeline,
    theme::{Appearance, BuiltinPreset, ThemeSelection},
};
use resvg::usvg;

use crate::{MediaError, Picture, Result, draw_svg, guarded};

/// Looking for the fonts of the computer takes a while.
static FONTS: LazyLock<usvg::Options<'static>> = LazyLock::new(|| {
    let mut options = usvg::Options {
        font_family: "Segoe UI".into(),
        ..usvg::Options::default()
    };
    options.fontdb_mut().load_system_fonts();
    options
});

/// Draws a Mermaid diagram at `scale` times its own size. The error says what
/// is wrong with it.
pub fn diagram(source: &str, is_dark: bool, scale: f32) -> Result<Picture> {
    guarded(|| {
        let look = if is_dark {
            Appearance::Dark
        } else {
            Appearance::Light
        };
        let preset = BuiltinPreset::from_id("studio")
            .ok_or_else(|| MediaError::Source("The diagram's colours are missing".into()))?;
        let mut request =
            SvgRequest::default().with_native_theme(ThemeSelection::preset(preset, Some(look)));
        request.pipeline = Some(SvgPipeline::resvg_safe());
        let request = RenderRequest::svg(source, OperationControl::new(), request);
        let svg = match Renderer::new().render(request) {
            Ok(RenderOutput::Svg(Some(svg))) => with_fonts(&without_background(svg.svg())),
            Ok(_) => {
                return Err(MediaError::Source(
                    "This is not a diagram that Tars knows".into(),
                ));
            }
            Err(error) => return Err(MediaError::Source(error.to_string())),
        };
        draw_svg(&usvg::Tree::from_str(&svg, &FONTS)?, scale)
    })
}

/// Leaves out the coloured sheet behind a diagram, as it is drawn on a block
/// that has a colour.
fn without_background(svg: &str) -> String {
    let start = svg.find(r#"<g class="merman-theme-canvas""#);
    let end = start.and_then(|start| Some(start + svg[start..].find("</g>")? + "</g>".len()));
    match (start, end) {
        (Some(start), Some(end)) => [&svg[..start], &svg[end..]].concat(),
        _ => svg.to_owned(),
    }
}

/// The Windows font with the letters of a script that Segoe UI lacks.
const fn font_for(char: char) -> Option<&'static str> {
    match char {
        '\u{0900}'..='\u{0DFF}' => Some("Nirmala UI"),
        '\u{1100}'..='\u{11FF}' | '\u{AC00}'..='\u{D7AF}' => Some("Malgun Gothic"),
        '\u{0E00}'..='\u{0E7F}' => Some("Leelawadee UI"),
        '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}' => {
            Some("Yu Gothic")
        }
        _ => None,
    }
}

/// Names a font for each script. The drawing library picks one font for a whole
/// line, so text that mixes scripts would show boxes.
fn with_fonts(svg: &str) -> String {
    if !svg.chars().any(|char| font_for(char).is_some()) {
        return svg.to_owned();
    }
    let mut out = String::with_capacity(svg.len() + 256);
    let mut rest = svg;
    let mut in_text = false;
    while let Some(tag) = rest.find('<') {
        add_text(&mut out, &rest[..tag], in_text);
        let end = rest[tag..]
            .find('>')
            .map_or(rest.len(), |end| tag + end + 1);
        let name = &rest[tag..end];
        if name.starts_with("<text") {
            in_text = true;
        } else if name.starts_with("</text") {
            in_text = false;
        }
        out.push_str(name);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn add_text(out: &mut String, text: &str, in_text: bool) {
    if !in_text {
        return out.push_str(text);
    }
    let mut open = None;
    for char in text.chars() {
        // Spaces and marks stay with the letters before them.
        let font = if char.is_alphanumeric() || font_for(char).is_some() {
            font_for(char)
        } else {
            open
        };
        if font != open {
            if open.is_some() {
                out.push_str("</tspan>");
            }
            if let Some(font) = font {
                out.push_str("<tspan font-family=\"");
                out.push_str(font);
                out.push_str("\">");
            }
            open = font;
        }
        out.push(char);
    }
    if open.is_some() {
        out.push_str("</tspan>");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagrams_are_drawn_in_both_looks() {
        let source = "flowchart TD\n  A[Start] --> B{Works?}\n  B -->|Yes| C[Great]";
        let light = diagram(source, false, 1.).unwrap();
        let dark = diagram(source, true, 1.).unwrap();
        assert!(light.width > 60 && light.height > 100);
        assert_ne!(light.pixels, dark.pixels);
        // The corners show what is behind the diagram.
        assert_eq!(light.pixels[3], 0);
        assert_eq!(dark.pixels[3], 0);
    }

    #[test]
    fn mistakes_are_explained() {
        for bad in ["flowchart TD\n A -->", "nonsense", ""] {
            assert!(
                matches!(diagram(bad, false, 1.), Err(MediaError::Source(why)) if !why.is_empty()),
                "{bad}"
            );
        }
    }

    #[test]
    fn each_script_gets_a_font_that_has_it() {
        let svg = "<svg><title>नोट</title><text x=\"1\">Hi नोट 日本 ok</text></svg>";
        assert_eq!(
            with_fonts(svg),
            "<svg><title>नोट</title><text x=\"1\">Hi <tspan font-family=\"Nirmala UI\">नोट </tspan>\
             <tspan font-family=\"Yu Gothic\">日本 </tspan>ok</text></svg>"
        );
        assert_eq!(with_fonts("<text>plain</text>"), "<text>plain</text>");
    }
}
