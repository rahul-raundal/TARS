//! Turns pasted Markdown into blocks.

use markdown::{ParseOptions, mdast::Node, to_mdast};

use crate::{Block, Level, Mark, RichText, Style, TextKind, normalize_link};

/// Whether text has Markdown in it. Plain text must not be read as Markdown,
/// because that would join its lines.
pub fn looks_like_markdown(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim();
        let is_marker = |start: &str| {
            let digits = start.strip_suffix(['.', ')']).unwrap_or_default();
            matches!(start, "-" | "*" | "+" | ">")
                || (1..=6).contains(&start.len()) && start.chars().all(|char| char == '#')
                || !digits.is_empty() && digits.chars().all(|char| char.is_ascii_digit())
        };
        let starts = line
            .split_once(' ')
            .is_some_and(|(start, rest)| is_marker(start) && !rest.trim().is_empty());
        let is_rule = matches!(line, "---" | "***" | "___") || line.starts_with("```");
        let has_pair = |marker: &str| {
            let mut parts = line.split(marker);
            parts.next();
            parts.next().is_some_and(|inside| {
                !inside.is_empty() && inside.trim() == inside && parts.next().is_some()
            })
        };
        starts || is_rule || has_pair("**") || has_pair("`") || line.contains("](")
    })
}

/// `None` if the text can't be read as Markdown.
pub fn from_markdown(text: &str) -> Option<Vec<Block>> {
    let tree = to_mdast(text, &ParseOptions::gfm()).ok()?;
    let mut blocks = Vec::new();
    add(&tree, 0, &mut blocks);
    (!blocks.is_empty()).then_some(blocks)
}

fn add(node: &Node, depth: usize, out: &mut Vec<Block>) {
    let mut push = |kind, text| out.push(Block::text_block(kind, text).at_depth(depth));
    match node {
        Node::Paragraph(paragraph) => push(TextKind::Paragraph, line(&paragraph.children)),
        Node::Heading(heading) => push(
            TextKind::Heading(Level::from_number(heading.depth)),
            line(&heading.children),
        ),
        Node::Code(code) => push(TextKind::Paragraph, code_text(&code.value)),
        Node::Html(html) => push(TextKind::Paragraph, RichText::from(html.value.as_str())),
        Node::ThematicBreak(_) => out.push(Block::divider().at_depth(depth)),
        Node::TableRow(row) => {
            let mut text = RichText::default();
            for (index, cell) in row.children.iter().enumerate() {
                if index > 0 {
                    text.push(" | ", &Style::default());
                }
                inline(cell, &Style::default(), &mut text);
            }
            push(TextKind::Paragraph, text);
        }
        Node::List(list) => {
            for item in &list.children {
                let Node::ListItem(item) = item else {
                    continue;
                };
                let kind = match item.checked {
                    Some(checked) => TextKind::ToDo { checked },
                    None if list.ordered => TextKind::Number,
                    None => TextKind::Bullet,
                };
                add_with_text(kind, &item.children, depth, out);
            }
        }
        Node::Blockquote(quote) => add_with_text(TextKind::Quote, &quote.children, depth, out),
        _ => {
            for child in node.children().into_iter().flatten() {
                add(child, depth, out);
            }
        }
    }
}

/// A block whose text is the first paragraph, with the rest inside it.
fn add_with_text(kind: TextKind, children: &[Node], depth: usize, out: &mut Vec<Block>) {
    let (text, rest) = match children.split_first() {
        Some((Node::Paragraph(first), rest)) => (line(&first.children), rest),
        _ => (RichText::default(), children),
    };
    out.push(Block::text_block(kind, text).at_depth(depth));
    for child in rest {
        add(child, depth + 1, out);
    }
}

fn line(nodes: &[Node]) -> RichText {
    let mut text = RichText::default();
    for node in nodes {
        inline(node, &Style::default(), &mut text);
    }
    text
}

fn code_text(code: &str) -> RichText {
    let mut style = Style::default();
    style.marks.set(Mark::Code, true);
    RichText::styled(code, &style)
}

fn inline(node: &Node, style: &Style, out: &mut RichText) {
    let mut style = style.clone();
    match node {
        // Long paragraphs are often wrapped by hand, which means nothing.
        Node::Text(text) => out.push(&text.value.replace('\n', " "), &style),
        Node::Break(_) => out.push("\n", &style),
        Node::InlineCode(code) => {
            style.marks.set(Mark::Code, true);
            out.push(&code.value, &style);
        }
        Node::Html(html) => out.push(&html.value, &style),
        Node::Image(image) => {
            style.link = normalize_link(&image.url).map(Into::into);
            let name = if image.alt.is_empty() {
                "Image"
            } else {
                &image.alt
            };
            out.push(name, &style);
        }
        _ => {
            match node {
                Node::Strong(_) => style.marks.set(Mark::Bold, true),
                Node::Emphasis(_) => style.marks.set(Mark::Italic, true),
                Node::Delete(_) => style.marks.set(Mark::Strikethrough, true),
                Node::Link(link) => style.link = normalize_link(&link.url).map(Into::into),
                _ => {}
            }
            for child in node.children().into_iter().flatten() {
                inline(child, &style, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_for_other_apps;

    #[test]
    fn markdown_becomes_blocks() {
        let text = "# Trip\n\nPack **light** and [book](https://a.b)\nsoon.\n\n\
                    - socks\n  - wool\n- [x] ticket\n\n1. one\n2. two\n\n> wise\n\n---\n\nend";
        let blocks = from_markdown(text).unwrap();
        assert_eq!(
            text_for_other_apps(&blocks),
            "# Trip\nPack light and book soon.\n- socks\n    - wool\n- [x] ticket\n\
             1. one\n2. two\n> wise\n---\nend"
        );
        let text = blocks[1].text().unwrap();
        assert!(text.style_for_typing(7).marks.has(Mark::Bold));
        assert_eq!(text.link_at(16).unwrap().1.as_ref(), "https://a.b");
    }

    #[test]
    fn unsafe_links_become_plain_text() {
        let blocks = from_markdown("[x](file:///C:/a.exe)").unwrap();
        assert_eq!(blocks[0].text(), Some(&RichText::from("x")));
    }

    #[test]
    fn plain_text_is_not_mistaken_for_markdown() {
        for text in [
            "one\ntwo",
            "3 * 4 = 12",
            "a - b",
            "#tag",
            "-5",
            "1.5 kg",
            "x ** y",
        ] {
            assert!(!looks_like_markdown(text), "{text}");
        }
        for text in [
            "# Title",
            "a\n- b",
            "2. two",
            "> q",
            "a **b** c",
            "`x`",
            "[a](b)",
            "```",
        ] {
            assert!(looks_like_markdown(text), "{text}");
        }
    }
}
