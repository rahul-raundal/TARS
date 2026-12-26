//! Turns content copied from web pages into blocks.

use html5ever::{ParseOpts, parse_document, tendril::TendrilSink as _};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

use crate::{Block, Level, Mark, RichText, Style, TextKind, normalize_link};

/// Deeper parts of a page are read as text only, so a strange page can't use up
/// the stack.
const DEEPEST: usize = 256;

/// The blocks in some HTML, or `None` if it has no text.
pub fn from_html(html: &str) -> Option<Vec<Block>> {
    let page = parse_document(RcDom::default(), ParseOpts::default()).one(html);
    let mut reader = Reader::default();
    reader.read(&page.document, &Place::default(), 0);
    reader.end_line(0);
    (!reader.blocks.is_empty()).then_some(reader.blocks)
}

/// What the tags around some text mean for it.
#[derive(Clone, Default)]
struct Place {
    style: Style,
    depth: usize,
    ordered: bool,
    /// Inside `pre` or the like, where spaces and line breaks count.
    exact: bool,
}

#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    line: RichText,
    /// What the next line is, if a tag such as `li` said so.
    next: Option<(TextKind, usize)>,
    /// Whether the text so far is code, whose spaces count.
    exact: bool,
}

impl Reader {
    /// Makes a block of the text so far.
    fn end_line(&mut self, depth: usize) {
        let line = std::mem::take(&mut self.line);
        let text = line.as_str();
        // A line of code keeps its indent, but not the lines above it.
        let start = if self.exact {
            text.len() - text.trim_start_matches('\n').len()
        } else {
            text.len() - text.trim_start().len()
        };
        let end = text.trim_end().len();
        if start >= end {
            return;
        }
        let (kind, depth) = self.next.take().unwrap_or((TextKind::Paragraph, depth));
        self.blocks
            .push(Block::text_block(kind, line.slice(start..end)).at_depth(depth));
    }

    fn add_text(&mut self, text: &str, place: &Place) {
        if self.line.is_empty() {
            self.exact = place.exact;
        }
        if place.exact {
            self.line.push(&text.replace('\r', ""), &place.style);
            return;
        }
        // As a browser does, any run of spaces and line breaks is one space.
        let mut spaced = self.line.is_empty() || self.line.as_str().ends_with([' ', '\n']);
        let mut out = String::with_capacity(text.len());
        for char in text.chars() {
            if matches!(char, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                if !spaced {
                    out.push(' ');
                }
                spaced = true;
            } else if !char.is_control() {
                out.push(if char == '\u{a0}' { ' ' } else { char });
                spaced = false;
            }
        }
        self.line.push(&out, &place.style);
    }

    fn read_children(&mut self, node: &Handle, place: &Place, level: usize) {
        for child in node.children.borrow().iter() {
            self.read(child, place, level + 1);
        }
    }

    /// A tag that starts a kind of block, with later lines inside that block.
    fn read_item(&mut self, node: &Handle, kind: TextKind, place: &Place, level: usize) {
        self.end_line(place.depth);
        self.next = Some((kind, place.depth));
        let inside = Place {
            depth: place.depth + 1,
            ..place.clone()
        };
        self.read_children(node, &inside, level);
        self.end_line(inside.depth);
        self.next = None;
    }

    fn read(&mut self, node: &Handle, place: &Place, level: usize) {
        if level > DEEPEST {
            return;
        }
        let (name, attributes) = match &node.data {
            NodeData::Text { contents } => {
                self.add_text(&contents.borrow(), place);
                return;
            }
            NodeData::Element { name, attrs, .. } => (&*name.local, attrs.borrow()),
            NodeData::Document => return self.read_children(node, place, level),
            NodeData::Doctype { .. }
            | NodeData::Comment { .. }
            | NodeData::ProcessingInstruction { .. } => return,
        };
        let attribute = |wanted: &str| {
            attributes
                .iter()
                .find(|attribute| &*attribute.name.local == wanted)
                .map(|attribute| attribute.value.to_string())
        };
        let mut place = place.clone();
        if let Some(css) = attribute("style") {
            apply_css(&css, &mut place.style);
            place.exact |= css_values(&css)
                .any(|(name, value)| name == "white-space" && value.starts_with("pre"));
        }
        match name {
            "head" | "script" | "style" | "template" | "noscript" | "title" => {}
            "br" => self.line.push("\n", &place.style),
            "hr" => {
                self.end_line(place.depth);
                self.blocks.push(Block::divider().at_depth(place.depth));
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end_line(place.depth);
                let kind = TextKind::Heading(Level::from_number(name.as_bytes()[1] - b'0'));
                self.next.get_or_insert((kind, place.depth));
                self.read_children(node, &place, level);
                self.end_line(place.depth);
                self.next = None;
            }
            "ul" | "ol" => {
                self.end_line(place.depth);
                self.next = None;
                place.ordered = name == "ol";
                self.read_children(node, &place, level);
            }
            "li" => {
                let kind = match attribute("aria-checked") {
                    Some(checked) => TextKind::ToDo {
                        checked: checked == "true",
                    },
                    None if place.ordered => TextKind::Number,
                    None => TextKind::Bullet,
                };
                self.read_item(node, kind, &place, level);
            }
            "blockquote" => self.read_item(node, TextKind::Quote, &place, level),
            "details" => self.read_item(node, TextKind::Toggle { open: true }, &place, level),
            "input" if attribute("type").as_deref() == Some("checkbox") => {
                let checked = attribute("checked").is_some();
                let depth = self.next.as_ref().map_or(place.depth, |(_, depth)| *depth);
                self.next = Some((TextKind::ToDo { checked }, depth));
            }
            "img" => {
                let source = attribute("src").and_then(|source| normalize_link(&source));
                if let Some(link) = source {
                    place.style.link = Some(link.into());
                    let name = attribute("alt").filter(|alt| !alt.trim().is_empty());
                    self.add_text(name.as_deref().unwrap_or("Image"), &place);
                }
            }
            "td" | "th" => {
                if !self.line.is_empty() {
                    self.line.push(" | ", &Style::default());
                }
                self.read_children(node, &place, level);
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "nav"
            | "aside" | "figure" | "figcaption" | "address" | "form" | "table" | "tr" | "dl"
            | "dt" | "dd" | "summary" | "body" | "pre" => {
                if name == "pre" {
                    place.exact = true;
                    place.style.marks.set(Mark::Code, true);
                }
                self.end_line(place.depth);
                self.read_children(node, &place, level);
                self.end_line(place.depth);
            }
            _ => {
                match name {
                    // Google Docs wraps everything in a `b` that is not bold.
                    "b" | "strong" if attribute("style").is_none_or(|css| !is_normal(&css)) => {
                        place.style.marks.set(Mark::Bold, true);
                    }
                    "i" | "em" => place.style.marks.set(Mark::Italic, true),
                    "u" | "ins" => place.style.marks.set(Mark::Underline, true),
                    "s" | "del" | "strike" => place.style.marks.set(Mark::Strikethrough, true),
                    "code" | "kbd" | "samp" => place.style.marks.set(Mark::Code, true),
                    "a" => {
                        place.style.link = attribute("href")
                            .and_then(|address| normalize_link(&address))
                            .map(Into::into);
                    }
                    _ => {}
                }
                self.read_children(node, &place, level);
            }
        }
    }
}

fn css_values(css: &str) -> impl Iterator<Item = (String, String)> {
    css.split(';').filter_map(|rule| {
        let (name, value) = rule.split_once(':')?;
        Some((
            name.trim().to_ascii_lowercase(),
            value.trim().to_ascii_lowercase(),
        ))
    })
}

fn is_normal(css: &str) -> bool {
    css_values(css)
        .any(|(name, value)| name == "font-weight" && matches!(value.as_str(), "normal" | "400"))
}

fn apply_css(css: &str, style: &mut Style) {
    for (name, value) in css_values(css) {
        match name.as_str() {
            "font-weight" => {
                let bold = value.parse::<u16>().map_or(value == "bold", |w| w >= 600);
                style.marks.set(Mark::Bold, bold);
            }
            "font-style" => style.marks.set(Mark::Italic, value == "italic"),
            "text-decoration" | "text-decoration-line" => {
                if value.contains("line-through") {
                    style.marks.set(Mark::Strikethrough, true);
                }
                // Every link is underlined already.
                if value.contains("underline") && style.link.is_none() {
                    style.marks.set(Mark::Underline, true);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_for_other_apps;

    fn read(html: &str) -> String {
        text_for_other_apps(&from_html(html).unwrap_or_default())
    }

    #[test]
    fn web_pages_become_blocks() {
        let html = "<html><head><title>No</title><style>p{}</style></head><body>
            <h2>Plan</h2>
            <p>Some   <b>bold</b>
               text<br>here &amp; there</p>
            <ul><li>one<ul><li><p>deep</p><p>more</p></li></ul></li><li>two</li></ul>
            <ol><li>first</li></ol>
            <ul><li><input type=checkbox checked> done</li></ul>
            <blockquote><p>wise</p></blockquote><hr>
            <table><tr><td>a</td><td>b</td></tr></table>
            <script>alert(1)</script></body></html>";
        assert_eq!(
            read(html),
            "## Plan\nSome bold text\nhere & there\n- one\n    - deep\n        more\n- two\n\
             1. first\n- [x] done\n> wise\n---\na | b"
        );
        let blocks = from_html(html).unwrap();
        assert!(
            blocks[1]
                .text()
                .unwrap()
                .style_for_typing(7)
                .marks
                .has(Mark::Bold)
        );
    }

    #[test]
    fn code_keeps_its_indent() {
        assert_eq!(read("<pre>\n  a\n    b\n</pre>"), "  a\n    b");
        let editor =
            "<div style='white-space: pre;'><div>if x</div><div><span>    y</span></div></div>";
        assert_eq!(read(editor), "if x\n    y");
    }

    #[test]
    fn styles_from_google_docs_are_understood() {
        let html = "<b style=\"font-weight:normal;\"><p><span style=\"font-weight:700\">big</span> \
                    <span style=\"font-style:italic\">thin</span></p></b>";
        let blocks = from_html(html).unwrap();
        let text = blocks[0].text().unwrap();
        let marks: Vec<Vec<_>> = text.runs().map(|(_, s)| s.marks.iter().collect()).collect();
        assert_eq!(marks, [vec![Mark::Bold], vec![], vec![Mark::Italic]]);
    }

    #[test]
    fn unsafe_links_and_very_deep_pages_do_no_harm() {
        let blocks = from_html("<a href='javascript:alert(1)'>x</a>").unwrap();
        assert_eq!(blocks[0].text(), Some(&RichText::from("x")));
        assert_eq!(from_html("<p> </p>"), None);
        let deep = format!("top{}", "<div><span>".repeat(5_000));
        assert_eq!(read(&deep), "top");
    }
}
