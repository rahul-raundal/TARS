//! Turns web pages into blocks: what is pasted from a browser, and files that
//! Tars, Notion and others export.

use std::sync::Arc;

use html5ever::{ParseOpts, parse_document, tendril::TendrilSink as _};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

use crate::{
    Block, BlockKind, Bookmark, CodeView, Embed, Level, Mark, Mention, Resolver, RichText, Span,
    Style, TextKind, Tint, WebOnly,
    resolve::{callout, media_blocks, picture_link},
    structure::tidy,
    tables::{TableCell, table_blocks},
};

/// Deeper parts of a page are read as text only, so a strange page can't use up
/// the stack.
const DEEPEST: usize = 256;

/// The blocks in some HTML, or `None` if it has no text.
pub fn from_html(html: &str) -> Option<Vec<Block>> {
    let blocks = read_html(html, &WebOnly);
    (!blocks.is_empty()).then_some(blocks)
}

/// The blocks in some HTML, with the files that belong to it.
pub fn read_html(html: &str, resolver: &dyn Resolver) -> Vec<Block> {
    read_nodes(&[parse(html).document], resolver)
}

/// A web page that another app exported.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HtmlPage {
    pub title: Option<String>,
    /// An emoji.
    pub icon: Option<String>,
    /// The address of a picture used as the icon.
    pub icon_picture: Option<String>,
    /// The address of the picture above the title, and which part of it is
    /// shown, in thousandths from the top.
    pub cover: Option<(String, u16)>,
    /// The name and the text of each property, if it is a row of a database.
    pub properties: Vec<(String, String)>,
    pub blocks: Vec<Block>,
}

/// Reads a whole page, with what Tars and Notion write above its text.
pub fn read_html_page(html: &str, resolver: &dyn Resolver) -> HtmlPage {
    let page = parse(html).document;
    let with_class = |class: &str| find(&page, &|node| has_class(node, class), 0);
    let title = with_class("page-title")
        .or_else(|| find(&page, &|node| name_of(node) == "title", 0))
        .or_else(|| find(&page, &|node| name_of(node) == "h1", 0));
    let icon_place = with_class("page-header-icon");
    let icon = icon_place.as_ref().map(text_of);
    let icon_picture = icon_place
        .and_then(|place| find(&place, &|node| name_of(node) == "img", 0))
        .and_then(|picture| attribute(&picture, "src"));
    let cover = with_class("page-cover-image").and_then(|cover| {
        let css = attribute(&cover, "style").unwrap_or_default();
        let position = css_values(&css)
            .find(|(name, _)| name == "object-position")
            .and_then(|(_, value)| {
                let percent = value.split(' ').next_back()?.strip_suffix('%')?;
                percent.parse::<f32>().ok()
            });
        let position = (position.unwrap_or(50.).clamp(0., 100.) * 10.).round() as u16;
        Some((attribute(&cover, "src")?, position))
    });
    let mut properties = Vec::new();
    if let Some(table) = with_class("properties") {
        for_each(&table, "tr", &mut |row| {
            let cell = |name| find(row, &|node| name_of(node) == name, 0);
            if let (Some(name), Some(value)) = (cell("th"), cell("td")) {
                properties.push((text_of(&name), text_of(&value)));
            }
        });
    }
    let body = with_class("page-body").unwrap_or_else(|| page.clone());
    HtmlPage {
        title: title
            .map(|title| text_of(&title))
            .filter(|title| !title.is_empty()),
        icon: icon.filter(|icon| !icon.is_empty() && icon.chars().count() <= 8),
        icon_picture,
        cover,
        properties,
        blocks: read_nodes(&[body], resolver),
    }
}

/// The style of text after a tag inside Markdown. `None` if the tag is not
/// about style.
pub(crate) fn style_of_tag(tag: &str, style: &Style, resolver: &dyn Resolver) -> Option<Style> {
    let name = tag.trim_start_matches('<').split(['>', ' ', '\n']).next()?;
    let is_style = matches!(
        name.to_ascii_lowercase().as_str(),
        "b" | "strong"
            | "i"
            | "em"
            | "u"
            | "ins"
            | "s"
            | "del"
            | "strike"
            | "code"
            | "kbd"
            | "samp"
            | "a"
            | "span"
            | "mark"
            | "font"
            | "sub"
            | "sup"
            | "small"
            | "big"
    );
    if !is_style {
        return None;
    }
    let page = parse(&format!("{tag}x"));
    let mut reader = Reader::new(resolver);
    let place = Place {
        style: style.clone(),
        ..Place::default()
    };
    reader.read(&page.document, &place, 0);
    reader.end_line(0);
    let (_, style) = reader.blocks.first()?.text()?.runs().next()?;
    Some(style.clone())
}

fn parse(html: &str) -> RcDom {
    parse_document(RcDom::default(), ParseOpts::default()).one(html)
}

fn read_nodes(nodes: &[Handle], resolver: &dyn Resolver) -> Vec<Block> {
    let mut reader = Reader::new(resolver);
    for node in nodes {
        reader.read_children(node, &Place::default(), 0);
        reader.end_line(0);
    }
    tidy(&reader.blocks)
}

// The tree of tags

fn name_of(node: &Handle) -> &str {
    match &node.data {
        NodeData::Element { name, .. } => &name.local,
        NodeData::Document
        | NodeData::Doctype { .. }
        | NodeData::Text { .. }
        | NodeData::Comment { .. }
        | NodeData::ProcessingInstruction { .. } => "",
    }
}

fn attribute(node: &Handle, wanted: &str) -> Option<String> {
    let NodeData::Element { attrs, .. } = &node.data else {
        return None;
    };
    let attributes = attrs.borrow();
    let mut attributes = attributes.iter();
    let found = attributes.find(|attribute| &*attribute.name.local == wanted)?;
    Some(found.value.to_string())
}

fn has_class(node: &Handle, class: &str) -> bool {
    attribute(node, "class").is_some_and(|all| all.split_whitespace().any(|one| one == class))
}

fn find(node: &Handle, wanted: &dyn Fn(&Handle) -> bool, level: usize) -> Option<Handle> {
    if wanted(node) {
        return Some(node.clone());
    }
    if level > DEEPEST {
        return None;
    }
    let children = node.children.borrow();
    children
        .iter()
        .find_map(|child| find(child, wanted, level + 1))
}

/// Calls back with every tag of this name, but not with those inside one.
fn for_each(node: &Handle, name: &str, found: &mut dyn FnMut(&Handle)) {
    fn walk(node: &Handle, name: &str, found: &mut dyn FnMut(&Handle), level: usize) {
        for child in node.children.borrow().iter() {
            if name_of(child) == name {
                found(child);
            } else if level < DEEPEST {
                walk(child, name, found, level + 1);
            }
        }
    }
    walk(node, name, found, 0);
}

/// All the text inside, as it is written.
fn exact_text(node: &Handle) -> String {
    fn walk(node: &Handle, out: &mut String, level: usize) {
        if let NodeData::Text { contents } = &node.data {
            out.push_str(&contents.borrow());
        }
        if name_of(node) == "br" {
            out.push('\n');
        }
        if level < DEEPEST {
            for child in node.children.borrow().iter() {
                walk(child, out, level + 1);
            }
        }
    }
    let mut out = String::new();
    walk(node, &mut out, 0);
    out
}

/// All the text inside, on one line.
/// Whether there is a space in it that browsers don't leave out.
fn has_blank(node: &Handle, level: usize) -> bool {
    let is_blank = matches!(
        &node.data,
        NodeData::Text { contents } if contents.borrow().contains('\u{a0}')
    );
    let children = node.children.borrow();
    is_blank || (level < DEEPEST && children.iter().any(|child| has_blank(child, level + 1)))
}

fn text_of(node: &Handle) -> String {
    let text = exact_text(node);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the tags around some text mean for it.
#[derive(Clone, Default)]
struct Place {
    style: Style,
    depth: usize,
    ordered: bool,
    /// Whether list items here only hold other blocks.
    is_shell: bool,
    /// Inside something where spaces and line breaks count.
    exact: bool,
}

struct Reader<'a> {
    resolver: &'a dyn Resolver,
    blocks: Vec<Block>,
    line: RichText,
    /// What the next line is, if a tag such as `li` said so.
    next: Option<(TextKind, usize)>,
    /// The colour of the next block.
    tint: Option<Tint>,
    /// Whether the text so far is code, whose spaces count.
    exact: bool,
}

impl<'a> Reader<'a> {
    fn new(resolver: &'a dyn Resolver) -> Self {
        Self {
            resolver,
            blocks: Vec::new(),
            line: RichText::default(),
            next: None,
            tint: None,
            exact: false,
        }
    }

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
        self.push(Block::text_block(kind, line.slice(start..end)).at_depth(depth));
    }

    fn push(&mut self, mut block: Block) {
        block.tint = self.tint.take();
        self.blocks.push(block);
    }

    /// Adds a block that is not a line of text. An item of a list that starts
    /// with it comes first.
    fn push_whole(&mut self, blocks: Vec<Block>, depth: usize) {
        self.end_line(depth);
        self.end_item();
        let mut blocks = blocks.into_iter().map(|block| {
            let deeper = block.depth;
            block.at_depth(depth + deeper)
        });
        if let Some(first) = blocks.next() {
            self.push(first);
        }
        self.blocks.extend(blocks);
    }

    /// Adds the item of a list that has no text of its own.
    fn end_item(&mut self) {
        if let Some((kind, depth)) = self.next.take() {
            let tint = self.tint.take();
            self.blocks
                .push(Block::text_block(kind, "").at_depth(depth));
            self.tint = tint;
        }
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

    /// The blocks inside a tag, on their own.
    fn read_inside(&self, node: &Handle, depth: usize, level: usize) -> Vec<Block> {
        let mut reader = Reader::new(self.resolver);
        let place = Place {
            depth,
            ..Place::default()
        };
        reader.read_children(node, &place, level);
        reader.end_line(depth);
        reader.blocks
    }

    /// Only the text inside a tag, with its look.
    fn read_text(&self, node: &Handle, level: usize) -> RichText {
        let mut text = RichText::default();
        for block in self.read_inside(node, 0, level) {
            if let Some(line) = block.text() {
                if !text.is_empty() {
                    text.push("\n", &Style::default());
                }
                text.append(line);
            }
        }
        text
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
        // An item is empty on purpose if it has a space that takes room.
        if has_blank(node, 0) {
            self.end_item();
        }
        self.next = None;
    }

    /// `false` if the table only arranges other things.
    fn read_table(&mut self, table: &Handle, place: &Place, level: usize) -> bool {
        let arranges = |node: &Handle| {
            matches!(
                name_of(node),
                "table" | "ul" | "ol" | "blockquote" | "h1" | "h2" | "h3" | "form" | "details"
            )
        };
        let children = table.children.borrow();
        if children
            .iter()
            .any(|node| find(node, &arranges, 0).is_some())
        {
            return false;
        }
        let mut rows = Vec::new();
        let mut heads: Vec<Vec<bool>> = Vec::new();
        let mut media = Vec::new();
        for_each(table, "tr", &mut |row| {
            let mut cells = Vec::new();
            let mut head = Vec::new();
            for cell in row.children.borrow().iter() {
                let name = name_of(cell);
                if !matches!(name, "td" | "th") {
                    continue;
                }
                let count = |name| {
                    let count = attribute(cell, name).and_then(|count| count.trim().parse().ok());
                    count.unwrap_or(1)
                };
                head.push(name == "th");
                let blocks = self.read_inside(cell, 0, level);
                media.extend(blocks.into_iter().filter(|block| block.text().is_none()));
                cells.push(TableCell {
                    text: self.read_text(cell, level),
                    span: Span {
                        columns: count("colspan"),
                        rows: count("rowspan"),
                    },
                    tint: tint_of(cell, "block-color-"),
                });
            }
            rows.push(cells);
            heads.push(head);
        });
        // One cell is a box around some text.
        if rows.iter().map(Vec::len).sum::<usize>() < 2 {
            return false;
        }
        let header_row = heads
            .first()
            .is_some_and(|row| !row.is_empty() && row.iter().all(|is_head| *is_head));
        let mut others = heads.iter().skip(usize::from(header_row)).peekable();
        let header_column = others.peek().is_some() && others.all(|row| row.first() == Some(&true));
        self.push_whole(table_blocks(rows, header_row, header_column), place.depth);
        for block in media {
            self.blocks.push(block.at_depth(place.depth));
        }
        true
    }

    fn read_columns(&mut self, node: &Handle, place: &Place, level: usize) {
        let mut blocks = vec![Block::new(BlockKind::Columns)];
        for column in node.children.borrow().iter() {
            if !has_class(column, "column") {
                continue;
            }
            let css = attribute(column, "style").unwrap_or_default();
            let width = css_values(&css).find(|(name, _)| name == "width");
            let share = width
                .and_then(|(_, width)| width.trim_end_matches('%').trim().parse::<f32>().ok())
                .map_or(100, |percent| {
                    (percent.clamp(1., 100.) * 10.).round() as u32
                });
            blocks.push(Block::new(BlockKind::Column { share }).at_depth(1));
            blocks.extend(self.read_inside(column, 2, level));
        }
        self.push_whole(blocks, place.depth);
    }

    /// A picture, file, code or web page, with the text under it.
    fn read_figure(&mut self, node: &Handle, place: &Place, level: usize) {
        self.end_line(place.depth);
        let is_caption = |node: &Handle| name_of(node) == "figcaption";
        let caption = find(node, &is_caption, 0).map(|caption| self.read_text(&caption, level));
        let mut reader = Reader::new(self.resolver);
        for child in node.children.borrow().iter() {
            if !is_caption(child) {
                reader.read(child, &Place::default(), level + 1);
            }
        }
        reader.end_line(0);
        let mut blocks = reader.blocks;
        let caption = caption.filter(|caption| !caption.is_empty());
        if let (Some(caption), Some(last)) = (caption, blocks.last()) {
            let takes_it = last.depth == 0 && last.has_caption();
            let block = if takes_it {
                Block::text_block(TextKind::Caption, caption).at_depth(1)
            } else {
                Block::paragraph(caption)
            };
            blocks.push(block);
        }
        self.push_whole(blocks, place.depth);
    }

    fn read_callout(&mut self, node: &Handle, place: &Place, level: usize) {
        let inside = self.read_inside(node, 1, level);
        // Notion writes the emoji beside the text, as if it were a line.
        let inside = joined_icon(inside);
        let mut blocks = Vec::new();
        callout(inside, 0, &mut blocks);
        self.push_whole(blocks, place.depth);
    }

    /// The whole of a tag, if its class or name says that it is one block.
    fn read_special(&mut self, node: &Handle, place: &Place, level: usize) -> bool {
        let depth = place.depth;
        let name = name_of(node);
        if has_class(node, "column-list") {
            self.read_columns(node, place, level);
        } else if has_class(node, "callout") {
            self.read_callout(node, place, level);
        } else if has_class(node, "table_of_contents") {
            self.push_whole(vec![Block::new(BlockKind::Contents)], depth);
        } else if has_class(node, "equation") || name == "math" {
            let is_source = |node: &Handle| {
                name_of(node) == "annotation"
                    && attribute(node, "encoding").as_deref() == Some("application/x-tex")
            };
            let source = attribute(node, "data-latex")
                .or_else(|| find(node, &is_source, 0).map(|source| exact_text(&source)));
            let Some(source) = source else {
                return false;
            };
            let source: Arc<str> = source.trim().into();
            if matches!(name, "figure" | "div") {
                self.push_whole(vec![Block::new(BlockKind::Equation(source))], depth);
            } else {
                let equation = Mention::Equation { source };
                self.line.append(&RichText::mention(equation, &place.style));
            }
        } else if has_class(node, "bookmark") && find_link(node).is_some() {
            let url = find_link(node).and_then(|url| self.resolver.link(&url));
            let part = |class: &str| {
                let part = find(node, &|node| has_class(node, class), 0)?;
                Some(text_of(&part)).filter(|text| !text.is_empty())
            };
            let Some(url) = url else {
                return false;
            };
            let bookmark = Bookmark {
                title: part("bookmark-title").map(Into::into),
                description: part("bookmark-description").map(Into::into),
                url,
                ..Bookmark::default()
            };
            let block = Block::new(BlockKind::Bookmark(Box::new(bookmark)));
            self.push_whole(vec![block], depth);
        } else {
            return false;
        }
        true
    }

    fn read_media(&mut self, node: &Handle, place: &Place) {
        let is_source = |node: &Handle| attribute(node, "src").is_some();
        let source = find(node, &is_source, 0).and_then(|node| attribute(&node, "src"));
        let Some(source) = source else {
            return;
        };
        let alt = attribute(node, "alt");
        if let Some(blocks) = media_blocks(self.resolver, &source, alt.as_deref(), None) {
            self.push_whole(blocks, place.depth);
        } else if let Some((text, style)) =
            picture_link(self.resolver, &source, alt.as_deref(), &place.style)
            && style.link.is_some()
        {
            let place = Place {
                style,
                ..place.clone()
            };
            self.add_text(&text, &place);
        }
    }

    fn read(&mut self, node: &Handle, place: &Place, level: usize) {
        if level > DEEPEST {
            return;
        }
        match &node.data {
            NodeData::Text { contents } => return self.add_text(&contents.borrow(), place),
            NodeData::Document => return self.read_children(node, place, level),
            NodeData::Element { .. } => {}
            NodeData::Doctype { .. }
            | NodeData::Comment { .. }
            | NodeData::ProcessingInstruction { .. } => return,
        }
        let name = name_of(node);
        let mut place = place.clone();
        if let Some(css) = attribute(node, "style") {
            apply_css(&css, &mut place.style);
            place.exact |= css_values(&css)
                .any(|(name, value)| name == "white-space" && value.starts_with("pre"));
        }
        if let Some(tint) = tint_of(node, "highlight-") {
            place.style.tint = Some(tint);
        }
        if let Some(tint) = tint_of(node, "block-color-") {
            self.end_line(place.depth);
            self.tint = Some(tint);
        }
        if self.read_special(node, &place, level) {
            return;
        }
        match name {
            "head" | "script" | "style" | "template" | "noscript" | "title" => {}
            "br" => self.line.push("\n", &place.style),
            "hr" => self.push_whole(vec![Block::divider()], place.depth),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end_line(place.depth);
                let level_of = Level::from_number(name.as_bytes()[1] - b'0');
                // The summary of a toggle can be a heading.
                self.next = match self.next.take() {
                    Some((TextKind::Toggle { open }, depth)) => {
                        let level = level_of;
                        Some((TextKind::ToggleHeading { level, open }, depth))
                    }
                    Some(next) => Some(next),
                    None => Some((TextKind::Heading(level_of), place.depth)),
                };
                self.read_children(node, &place, level);
                self.end_line(place.depth);
                self.next = None;
            }
            "ul" | "ol" => {
                self.end_line(place.depth);
                self.end_item();
                place.ordered = name == "ol";
                place.is_shell = has_class(node, "toggle");
                self.read_children(node, &place, level);
            }
            "li" if place.is_shell => {
                place.is_shell = false;
                self.read_children(node, &place, level);
                self.end_line(place.depth);
            }
            "li" => {
                let is_box = |node: &Handle| has_class(node, "checkbox");
                let children = node.children.borrow();
                let ticked = children.iter().find(|child| is_box(child));
                let kind = match (attribute(node, "aria-checked"), ticked) {
                    (Some(checked), _) => TextKind::ToDo {
                        checked: checked == "true",
                    },
                    (None, Some(ticked)) => TextKind::ToDo {
                        checked: has_class(ticked, "checkbox-on"),
                    },
                    (None, None) if place.ordered => TextKind::Number,
                    (None, None) => TextKind::Bullet,
                };
                self.read_item(node, kind, &place, level);
            }
            "blockquote" => self.read_item(node, TextKind::Quote, &place, level),
            "details" => {
                let open = attribute(node, "open").is_some();
                self.read_item(node, TextKind::Toggle { open }, &place, level);
            }
            "input" if attribute(node, "type").as_deref() == Some("checkbox") => {
                let checked = attribute(node, "checked").is_some();
                let depth = self.next.as_ref().map_or(place.depth, |(_, depth)| *depth);
                self.next = Some((TextKind::ToDo { checked }, depth));
            }
            "img" | "video" | "audio" => self.read_media(node, &place),
            "iframe" => {
                let source = attribute(node, "src").and_then(|source| self.resolver.link(&source));
                if let Some(url) = source.filter(|url| url.starts_with("http")) {
                    let embed = Block::new(BlockKind::Embed(Box::new(Embed::new(url))));
                    self.push_whole(vec![embed], place.depth);
                }
            }
            "pre" => {
                let is_code = |node: &Handle| name_of(node) == "code";
                let class = find(node, &is_code, 0)
                    .and_then(|code| attribute(&code, "class"))
                    .or_else(|| attribute(node, "class"));
                let class = class.unwrap_or_default();
                let mut names = class.split_whitespace();
                let language = names.find_map(|name| name.strip_prefix("language-"));
                let kind = TextKind::Code {
                    language: language.unwrap_or_default().to_lowercase().into(),
                    wrap: false,
                    view: CodeView::default(),
                };
                let code = exact_text(node).replace('\r', "");
                let code = code.trim_start_matches('\n').trim_end_matches('\n');
                if !code.is_empty() {
                    self.push_whole(vec![Block::text_block(kind, code)], place.depth);
                }
            }
            "table" => {
                if !self.read_table(node, &place, level) {
                    self.end_line(place.depth);
                    self.read_children(node, &place, level);
                    self.end_line(place.depth);
                }
            }
            "td" | "th" => {
                if !self.line.is_empty() {
                    self.line.push(" | ", &Style::default());
                }
                self.read_children(node, &place, level);
            }
            "figure" => self.read_figure(node, &place, level),
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "nav"
            | "aside" | "figcaption" | "address" | "form" | "tr" | "dl" | "dt" | "dd"
            | "summary" | "body" => {
                self.end_line(place.depth);
                self.read_children(node, &place, level);
                self.end_line(place.depth);
            }
            _ => {
                let css = attribute(node, "style");
                match name {
                    // Google Docs wraps everything in a `b` that is not bold.
                    "b" | "strong" if css.as_deref().is_none_or(|css| !is_normal(css)) => {
                        place.style.marks.set(Mark::Bold, true);
                    }
                    "i" | "em" => place.style.marks.set(Mark::Italic, true),
                    "u" | "ins" => place.style.marks.set(Mark::Underline, true),
                    "s" | "del" | "strike" => place.style.marks.set(Mark::Strikethrough, true),
                    "code" | "kbd" | "samp" => place.style.marks.set(Mark::Code, true),
                    "a" => {
                        let address = attribute(node, "href").unwrap_or_default();
                        place.style.link = self.resolver.link(&address);
                        if place.style.link.is_none()
                            && let Some(blocks) = media_blocks(self.resolver, &address, None, None)
                        {
                            return self.push_whole(blocks, place.depth);
                        }
                    }
                    _ => {}
                }
                self.read_children(node, &place, level);
            }
        }
    }
}

fn find_link(node: &Handle) -> Option<String> {
    let link = find(node, &|node| attribute(node, "href").is_some(), 0)?;
    attribute(&link, "href")
}

/// Puts an emoji that is on a line of its own before the next line.
fn joined_icon(mut blocks: Vec<Block>) -> Vec<Block> {
    let icon = blocks.first().and_then(Block::text).cloned();
    let is_icon = icon.as_ref().is_some_and(|icon| {
        let text = icon.as_str().trim();
        !text.is_empty() && !text.contains(char::is_alphanumeric) && text.chars().count() <= 8
    });
    if !is_icon || blocks.len() < 2 || blocks[1].text_kind() != Some(&TextKind::Paragraph) {
        return blocks;
    }
    let mut line = icon.unwrap_or_default();
    line.push(" ", &Style::default());
    if let Some(text) = blocks[1].text_mut() {
        line.append(text);
        *text = line;
    }
    blocks.remove(0);
    blocks
}

/// The colour that a class such as `highlight-red_background` names.
fn tint_of(node: &Handle, start: &str) -> Option<Tint> {
    let classes = attribute(node, "class")?;
    let mut classes = classes.split_whitespace();
    classes.find_map(|class| {
        let name = class.strip_prefix(start)?;
        // Notion spells it the American way, and calls its green "teal".
        let name = name.replace("gray", "grey").replace("teal", "green");
        Tint::try_from(name).ok()
    })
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
             1. first\n- [x] done\n> wise\n---\n| a | b |\n| --- | --- |"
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
        assert_eq!(read("<pre>\n  a\n    b\n</pre>"), "```\n  a\n    b\n```");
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
