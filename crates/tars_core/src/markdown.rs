//! Turns Markdown into blocks.

use std::collections::HashMap;

use markdown::{ParseOptions, mdast::Node, to_mdast};

use crate::{
    Block, BlockKind, CodeView, Level, Mark, Mention, Resolver, RichText, Style, TextKind, WebOnly,
    html::{read_html, style_of_tag},
    resolve::{callout, media_blocks, picture_link},
    structure::tidy,
    tables::{TableCell, table_blocks},
};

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
    let blocks = read_markdown(text, &WebOnly).blocks;
    (!blocks.is_empty()).then_some(blocks)
}

/// A Markdown file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownPage {
    /// What is between lines of `---` at the start of the file.
    pub front_matter: Option<String>,
    pub blocks: Vec<Block>,
}

/// Reads a Markdown file and the files that belong to it.
pub fn read_markdown(text: &str, resolver: &dyn Resolver) -> MarkdownPage {
    let mut options = ParseOptions::gfm();
    options.constructs.frontmatter = true;
    options.constructs.math_flow = true;
    options.constructs.math_text = true;
    // Only MDX has mistakes, and it is off.
    let Ok(tree) = to_mdast(text, &options) else {
        return MarkdownPage::default();
    };
    let mut definitions = HashMap::new();
    find_definitions(&tree, &mut definitions);
    let mut reader = Reader {
        resolver,
        definitions,
        out: Vec::new(),
        front_matter: None,
    };
    reader.add_all(std::slice::from_ref(&tree), 0);
    MarkdownPage {
        front_matter: reader.front_matter,
        blocks: tidy(&reader.out),
    }
}

/// Reads one line of Markdown.
pub fn read_markdown_line(text: &str, resolver: &dyn Resolver) -> RichText {
    let blocks = read_markdown(text, resolver).blocks;
    let text = blocks.first().and_then(Block::text);
    text.cloned().unwrap_or_default()
}

/// Addresses that are written once and used by name.
fn find_definitions<'a>(node: &'a Node, found: &mut HashMap<&'a str, &'a str>) {
    if let Node::Definition(definition) = node {
        found.insert(&definition.identifier, &definition.url);
    }
    for child in node.children().into_iter().flatten() {
        find_definitions(child, found);
    }
}

struct Reader<'a> {
    resolver: &'a dyn Resolver,
    definitions: HashMap<&'a str, &'a str>,
    out: Vec<Block>,
    front_matter: Option<String>,
}

/// A line of text, and the pictures and files that were in it.
#[derive(Default)]
struct Line {
    text: RichText,
    media: Vec<Block>,
}

/// A tag that holds the Markdown up to its end tag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holder {
    Details,
    Aside,
}

impl Holder {
    /// The tag that some HTML starts with, if it is still open at the end.
    fn opened_by(html: &str) -> Option<Self> {
        let html = html.trim_start().to_ascii_lowercase();
        [(Self::Details, "details"), (Self::Aside, "aside")]
            .into_iter()
            .find(|(_, name)| {
                let after = html
                    .strip_prefix('<')
                    .and_then(|html| html.strip_prefix(name));
                let is_tag = after.is_some_and(|after| after.starts_with(['>', ' ', '\n']));
                let opens = html.matches(&format!("<{name}")).count();
                is_tag && opens > html.matches(&format!("</{name}")).count()
            })
            .map(|(holder, _)| holder)
    }

    const fn end(self) -> &'static str {
        match self {
            Self::Details => "</details",
            Self::Aside => "</aside",
        }
    }

    const fn start(self) -> &'static str {
        match self {
            Self::Details => "<details",
            Self::Aside => "<aside",
        }
    }

    /// Where its end tag is among the nodes that follow.
    fn end_among(self, nodes: &[Node]) -> Option<usize> {
        let mut open = 1_usize;
        for (index, node) in nodes.iter().enumerate() {
            if let Node::Html(html) = node {
                let html = html.value.to_ascii_lowercase();
                open += html.matches(self.start()).count();
                open = open.saturating_sub(html.matches(self.end()).count());
                if open == 0 {
                    return Some(index);
                }
            }
        }
        None
    }
}

impl Reader<'_> {
    fn push(&mut self, kind: TextKind, line: Line, depth: usize) {
        let is_only_media = line.text.as_str().trim().is_empty()
            && !line.media.is_empty()
            && kind == TextKind::Paragraph;
        let inside = usize::from(kind != TextKind::Paragraph && kind.accepts_children());
        if !is_only_media {
            self.out
                .push(Block::text_block(kind, line.text).at_depth(depth));
        }
        self.out.extend(line.media.into_iter().map(|block| {
            let deeper = block.depth;
            block.at_depth(depth + inside + deeper)
        }));
    }

    fn add_all(&mut self, mut nodes: &[Node], depth: usize) {
        while let Some((node, rest)) = nodes.split_first() {
            nodes = rest;
            let Node::Html(html) = node else {
                self.add(node, depth);
                continue;
            };
            let holder = Holder::opened_by(&html.value);
            let end = holder.and_then(|holder| Some((holder, holder.end_among(rest)?)));
            let Some((holder, end)) = end else {
                self.add_html(&html.value, depth);
                continue;
            };
            self.add_holder(holder, &html.value, &rest[..end], depth);
            nodes = &rest[end + 1..];
        }
    }

    fn add_holder(&mut self, holder: Holder, html: &str, nodes: &[Node], depth: usize) {
        let tag_end = html.find('>').map_or(html.len(), |end| end + 1);
        match holder {
            Holder::Details => {
                let lower = html.to_ascii_lowercase();
                let end = lower
                    .find("</summary>")
                    .map_or(html.len(), |end| end + "</summary>".len());
                // The rest is a summary, which is HTML even inside Markdown.
                let head = format!("{}</details>", &html[..end]);
                self.add_html(&head, depth);
                let after = read_markdown(&html[end..], self.resolver).blocks;
                self.extend(after, depth + 1);
                self.add_all(nodes, depth + 1);
            }
            Holder::Aside => {
                let start = self.out.len();
                let first = read_markdown(&html[tag_end..], self.resolver).blocks;
                self.extend(first, depth + 1);
                self.add_all(nodes, depth + 1);
                let inside = self.out.split_off(start);
                callout(inside, depth, &mut self.out);
            }
        }
    }

    fn extend(&mut self, blocks: Vec<Block>, depth: usize) {
        self.out.extend(blocks.into_iter().map(|block| {
            let deeper = block.depth;
            block.at_depth(depth + deeper)
        }));
    }

    fn add_html(&mut self, html: &str, depth: usize) {
        let blocks = read_html(html, self.resolver);
        self.extend(blocks, depth);
    }

    fn add(&mut self, node: &Node, depth: usize) {
        match node {
            Node::Paragraph(paragraph) => {
                let line = self.line(&paragraph.children);
                self.push(TextKind::Paragraph, line, depth);
            }
            Node::Heading(heading) => {
                let level = Level::from_number(heading.depth);
                let line = self.line(&heading.children);
                self.push(TextKind::Heading(level), line, depth);
            }
            Node::Code(code) => {
                let kind = TextKind::Code {
                    language: code.lang.as_deref().unwrap_or_default().into(),
                    wrap: false,
                    view: CodeView::default(),
                };
                let text = RichText::from(code.value.as_str());
                self.out.push(Block::text_block(kind, text).at_depth(depth));
            }
            Node::Math(math) => {
                let source = math.value.trim().into();
                self.out
                    .push(Block::new(BlockKind::Equation(source)).at_depth(depth));
            }
            Node::ThematicBreak(_) => self.out.push(Block::divider().at_depth(depth)),
            Node::Table(table) => {
                let mut rows: Vec<Vec<_>> = Vec::with_capacity(table.children.len());
                let mut media = Vec::new();
                for row in &table.children {
                    let cells = row.children().into_iter().flatten().map(|cell| {
                        let line = self.line(cell.children().map_or(&[][..], Vec::as_slice));
                        media.extend(line.media);
                        TableCell::from(line.text)
                    });
                    rows.push(cells.collect());
                }
                // A table must have a header, so one without any is left empty.
                let is_empty = |cell: &TableCell| cell.text.is_empty();
                let header_row = !rows.first().is_some_and(|row| row.iter().all(is_empty));
                if !header_row && rows.len() > 1 {
                    rows.remove(0);
                }
                let blocks = table_blocks(rows, header_row, false);
                self.extend(blocks, depth);
                self.extend(media, depth);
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
                    self.add_with_text(kind, &item.children, depth);
                }
            }
            Node::Blockquote(quote) => self.add_with_text(TextKind::Quote, &quote.children, depth),
            Node::Yaml(yaml) => self.front_matter = Some(yaml.value.clone()),
            Node::FootnoteDefinition(note) => {
                let start = self.out.len();
                self.add_all(&note.children, depth);
                let first = self.out.get_mut(start).and_then(Block::text_mut);
                if let Some(text) = first {
                    let mut marked = RichText::from(format!("[{}] ", note.identifier).as_str());
                    marked.append(text);
                    *text = marked;
                }
            }
            Node::Definition(_) => {}
            _ => {
                if let Some(children) = node.children() {
                    self.add_all(children, depth);
                }
            }
        }
    }

    /// A block whose text is the first paragraph, with the rest inside it.
    fn add_with_text(&mut self, kind: TextKind, children: &[Node], depth: usize) {
        let (mut line, rest) = match children.split_first() {
            Some((Node::Paragraph(first), rest)) => (self.line(&first.children), rest),
            _ => (Line::default(), children),
        };
        let mut kind = kind;
        if line.text.as_str().trim_matches([' ', '\u{a0}']).is_empty() {
            line.text = RichText::default();
        }
        // GitHub and Obsidian write callouts as quotes.
        if kind == TextKind::Quote
            && let Some((icon, text)) = marked_callout(&line.text)
        {
            kind = TextKind::Callout { icon: icon.into() };
            line.text = text;
        }
        self.push(kind, line, depth);
        self.add_all(rest, depth + 1);
    }

    fn line(&self, nodes: &[Node]) -> Line {
        let mut line = Line::default();
        self.inline(nodes, &Style::default(), &mut line);
        line
    }

    fn inline(&self, nodes: &[Node], style: &Style, out: &mut Line) {
        // Tags that are open, with the style before them.
        let mut open: Vec<(String, Style)> = Vec::new();
        let mut style = style.clone();
        for node in nodes {
            let Node::Html(html) = node else {
                self.inline_node(node, &style, out);
                continue;
            };
            let tag = html.value.trim_matches(['<', '>', '/', ' ']);
            let name = tag.split([' ', '\n']).next().unwrap_or_default();
            let name = name.to_ascii_lowercase();
            if html.value.starts_with("</") {
                if let Some(index) = open.iter().rposition(|(open, _)| *open == name) {
                    style = open.swap_remove(index).1;
                    open.truncate(index);
                }
            } else if name == "br" {
                out.text.push("\n", &style);
            } else if let Some(inside) = style_of_tag(&html.value, &style, self.resolver) {
                open.push((name, std::mem::replace(&mut style, inside)));
            } else if name == "img" {
                let blocks = read_html(&html.value, self.resolver);
                self.picture_blocks(blocks, out);
            }
        }
    }

    fn picture_blocks(&self, blocks: Vec<Block>, out: &mut Line) {
        for block in blocks {
            match block.text().filter(|_| block.depth == 0) {
                Some(text) => out.text.append(text),
                None => out.media.push(block),
            }
        }
    }

    fn picture(&self, url: &str, alt: &str, title: Option<&str>, style: &Style, out: &mut Line) {
        let caption = title.map(|title| read_caption(title, self.resolver));
        if let Some(blocks) = media_blocks(self.resolver, url, Some(alt), caption) {
            out.media.extend(blocks);
        } else if let Some((text, style)) = picture_link(self.resolver, url, Some(alt), style) {
            out.text.push(&text, &style);
        }
    }

    fn inline_node(&self, node: &Node, style: &Style, out: &mut Line) {
        let mut style = style.clone();
        let defined = |name: &str| self.definitions.get(name).copied().unwrap_or_default();
        let url = match node {
            // Long paragraphs are often wrapped by hand, which means nothing.
            Node::Text(text) => return out.text.push(&text.value.replace('\n', " "), &style),
            Node::Break(_) => return out.text.push("\n", &style),
            Node::InlineCode(code) => {
                style.marks.set(Mark::Code, true);
                return out.text.push(&code.value, &style);
            }
            Node::InlineMath(math) => {
                let source = math.value.as_str();
                // "$5 to $7" is about money.
                if source.trim() != source || source.is_empty() {
                    return out.text.push(&format!("${source}$"), &style);
                }
                let source = source.into();
                let equation = RichText::mention(Mention::Equation { source }, &style);
                return out.text.append(&equation);
            }
            Node::Image(image) => {
                return self.picture(&image.url, &image.alt, image.title.as_deref(), &style, out);
            }
            Node::ImageReference(image) => {
                return self.picture(defined(&image.identifier), &image.alt, None, &style, out);
            }
            Node::FootnoteReference(note) => {
                return out.text.push(&format!("[{}]", note.identifier), &style);
            }
            Node::Strong(_) => {
                style.marks.set(Mark::Bold, true);
                None
            }
            Node::Emphasis(_) => {
                style.marks.set(Mark::Italic, true);
                None
            }
            Node::Delete(_) => {
                style.marks.set(Mark::Strikethrough, true);
                None
            }
            Node::Link(link) => Some(link.url.as_str()),
            Node::LinkReference(link) => Some(defined(&link.identifier)),
            _ => None,
        };
        if let Some(url) = url {
            match self.resolver.link(url) {
                Some(link) => style.link = Some(link),
                None => {
                    if let Some(blocks) = media_blocks(self.resolver, url, None, None) {
                        return out.media.extend(blocks);
                    }
                }
            }
        }
        if let Some(children) = node.children() {
            self.inline(children, &style, out);
        }
    }
}

/// Text under a picture, which is written as its title.
fn read_caption(title: &str, resolver: &dyn Resolver) -> RichText {
    read_markdown_line(title, resolver)
}

/// Reads `[!note] Text`, with an emoji for the kind.
fn marked_callout(text: &RichText) -> Option<(&'static str, RichText)> {
    let (name, rest) = text.as_str().strip_prefix("[!")?.split_once(']')?;
    let icon = match name.to_ascii_lowercase().as_str() {
        "tip" | "hint" => "💡",
        "important" | "attention" => "❗",
        "warning" => "⚠️",
        "caution" | "danger" | "error" | "failure" | "bug" => "⛔",
        "question" | "help" | "faq" => "❓",
        "success" | "check" | "done" => "✅",
        "quote" | "cite" => "💬",
        "example" => "📋",
        _ => "ℹ️",
    };
    let rest = rest.trim_start_matches(['-', '+']).trim_start();
    let start = text.len() - rest.len();
    Some((icon, text.slice(start..text.len())))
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
    fn tags_and_special_blocks_are_read() {
        let text = "x <b>bold <u>both</u></b> end\n\n<details open>\n<summary>More</summary>\n\n\
                    - in\n\n</details>\n\n<aside>\n🔥 Hot\n\n</aside>\n\n> [!tip] Try\n\n$$\nx^2\n$$\n\n\
                    |  |  |\n| --- | --- |\n| 1 | 2 |";
        let blocks = from_markdown(text).unwrap();
        let line = blocks[0].text().unwrap();
        assert_eq!(line.as_str(), "x bold both end");
        let both = line.style_for_typing(9).marks;
        assert!(both.has(Mark::Bold) && both.has(Mark::Underline));
        assert!(!line.style_for_typing(14).marks.has(Mark::Bold));
        assert_eq!(
            blocks[1].text_kind(),
            Some(&TextKind::Toggle { open: true })
        );
        assert_eq!(
            (blocks[2].depth, blocks[2].text_kind()),
            (1, Some(&TextKind::Bullet))
        );
        let icons: Vec<_> = blocks
            .iter()
            .filter_map(|block| match block.text_kind()? {
                TextKind::Callout { icon } => Some(&**icon),
                _ => None,
            })
            .collect();
        assert_eq!(icons, ["🔥", "💡"]);
        assert_eq!(blocks[5].kind, BlockKind::Equation("x^2".into()));
        assert!(matches!(&blocks[6].kind, BlockKind::Table(table) if !table.header_row));
        assert_eq!(blocks.len(), 10);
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
