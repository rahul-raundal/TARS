//! Reads Word documents: text, headings, lists, tables, links and pictures.

use std::{
    collections::HashMap,
    io::{Cursor, Read as _},
};

use quick_xml::{
    XmlVersion,
    events::{BytesStart, Event},
};
use tars_core::{
    Block, BlockKind, Color, Level, Mark, Media, Resolver as _, RichText, Span, Style, TableCell,
    TextKind, Tint, table_blocks, tidy_blocks,
};
use zip::ZipArchive;

use crate::{Result, TransferError, import::Links};

/// Part of a document can't be larger than this when it is unpacked.
const LARGEST_PART: u64 = 256 << 20;
/// Real documents are far less deep. More could use up the stack.
const DEEPEST: usize = 200;

pub(crate) struct Document {
    pub title: Option<String>,
    pub blocks: Vec<Block>,
}

/// An element with the names of tags and attributes as Word writes them.
#[derive(Default)]
struct Node {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Node>,
    /// Only of elements that hold nothing else.
    text: String,
}

impl Node {
    fn start(tag: &BytesStart<'_>) -> Self {
        let mut attributes = tag.attributes();
        let attributes = attributes.with_checks(false).flatten();
        let read = |one: quick_xml::events::attributes::Attribute<'_>| {
            let value = one.normalized_value(XmlVersion::Implicit1_0).ok()?;
            Some((one.key.as_ref().to_owned(), value.into_owned()))
        };
        Self {
            name: tag.name().as_ref().to_owned(),
            attributes: attributes.filter_map(read).collect(),
            ..Self::default()
        }
    }

    fn parse(xml: &str) -> Result<Self> {
        let mut reader = quick_xml::Reader::from_str(xml);
        let mut open = vec![Self::default()];
        loop {
            match reader.read_event()? {
                Event::Start(tag) => {
                    if open.len() > DEEPEST {
                        return Err(TransferError::TooLarge);
                    }
                    open.push(Self::start(&tag));
                }
                Event::Empty(tag) => {
                    if let Some(parent) = open.last_mut() {
                        parent.children.push(Self::start(&tag));
                    }
                }
                Event::End(_) => {
                    if open.len() > 1
                        && let Some(done) = open.pop()
                        && let Some(parent) = open.last_mut()
                    {
                        parent.children.push(done);
                    }
                }
                Event::Text(text) => {
                    if let Some(parent) = open.last_mut() {
                        parent
                            .text
                            .push_str(&text.xml_content(XmlVersion::Implicit1_0));
                    }
                }
                Event::CData(text) => {
                    if let Some(parent) = open.last_mut() {
                        parent
                            .text
                            .push_str(&text.xml_content(XmlVersion::Implicit1_0));
                    }
                }
                Event::GeneralRef(name) => {
                    let sign = match name.resolve_char_ref() {
                        Ok(Some(char)) => Some(char),
                        _ => match name.xml_content(XmlVersion::Implicit1_0).as_ref() {
                            "amp" => Some('&'),
                            "lt" => Some('<'),
                            "gt" => Some('>'),
                            "quot" => Some('"'),
                            "apos" => Some('\''),
                            _ => None,
                        },
                    };
                    if let (Some(sign), Some(parent)) = (sign, open.last_mut()) {
                        parent.text.push(sign);
                    }
                }
                Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
                Event::Eof => break,
            }
        }
        // What is still open was cut off, but its start can be read.
        while open.len() > 1 {
            if let (Some(done), Some(parent)) = (open.pop(), open.last_mut()) {
                parent.children.push(done);
            }
        }
        Ok(open.pop().unwrap_or_default())
    }

    fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|child| child.name == name)
    }

    fn at(&self, path: &[&str]) -> Option<&Self> {
        path.iter().try_fold(self, |node, name| node.child(name))
    }

    /// Any element inside with this name.
    fn find(&self, name: &str) -> Option<&Self> {
        self.children.iter().find_map(|child| {
            if child.name == name {
                Some(child)
            } else {
                child.find(name)
            }
        })
    }

    fn attribute(&self, name: &str) -> Option<&str> {
        let found = self.attributes.iter().find(|(other, _)| other == name);
        found.map(|(_, value)| value.as_str())
    }

    fn value(&self) -> Option<&str> {
        self.attribute("w:val")
    }

    /// Something that is on when it is there, unless it says otherwise.
    fn is_on(&self, name: &str) -> Option<bool> {
        let node = self.child(name)?;
        Some(!matches!(
            node.value(),
            Some("0" | "false" | "off" | "none")
        ))
    }
}

/// What a paragraph looks like, by the name of its style.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Plain,
    Title,
    Heading(Level),
    Quote,
    Code,
    Bullet,
    Number,
}

struct Reader<'a> {
    links: &'a Links<'a>,
    zip: ZipArchive<Cursor<&'a [u8]>>,
    /// Where links and pictures lead, by their ID.
    targets: HashMap<String, String>,
    looks: HashMap<String, Look>,
    /// Whether each level of a list has numbers, by the ID of the list.
    lists: HashMap<String, Vec<bool>>,
    title: Option<String>,
    out: Vec<Block>,
    /// How deep the last item of a list was.
    list_depth: Option<usize>,
}

struct Line {
    text: RichText,
    media: Vec<Block>,
}

pub(crate) fn read(bytes: &[u8], links: &Links<'_>) -> Result<Document> {
    let zip = ZipArchive::new(Cursor::new(bytes))?;
    let mut reader = Reader {
        links,
        zip,
        targets: HashMap::new(),
        looks: HashMap::new(),
        lists: HashMap::new(),
        title: None,
        out: Vec::new(),
        list_depth: None,
    };
    let document = reader
        .part("word/document.xml")?
        .ok_or(TransferError::Nothing)?;
    reader.read_targets("word/_rels/document.xml.rels")?;
    reader.read_looks()?;
    reader.read_lists()?;
    if let Some(body) = document.at(&["w:document", "w:body"]) {
        reader.blocks(body);
    }
    if let Some(notes) = reader.part("word/footnotes.xml")? {
        reader.footnotes(&notes);
    }
    Ok(Document {
        title: reader.title,
        blocks: tidy_blocks(&reader.out),
    })
}

impl Reader<'_> {
    fn bytes(&mut self, name: &str) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        let file = self.zip.by_name(name).ok()?;
        let count = file.take(LARGEST_PART + 1).read_to_end(&mut bytes).ok()?;
        (count as u64 <= LARGEST_PART).then_some(bytes)
    }

    fn part(&mut self, name: &str) -> Result<Option<Node>> {
        let bytes = self.bytes(name);
        bytes
            .map(|bytes| Node::parse(&crate::source::text_of(&bytes)))
            .transpose()
    }

    fn read_targets(&mut self, name: &str) -> Result<()> {
        let Some(part) = self.part(name)? else {
            return Ok(());
        };
        for one in part.children.iter().flat_map(|all| &all.children) {
            if let (Some(id), Some(target)) = (one.attribute("Id"), one.attribute("Target")) {
                self.targets.insert(id.to_owned(), target.to_owned());
            }
        }
        Ok(())
    }

    fn read_looks(&mut self) -> Result<()> {
        let Some(part) = self.part("word/styles.xml")? else {
            return Ok(());
        };
        let styles = part.child("w:styles").map(|styles| &styles.children[..]);
        for style in styles
            .unwrap_or_default()
            .iter()
            .filter(|one| one.name == "w:style")
        {
            let name = style
                .child("w:name")
                .and_then(Node::value)
                .unwrap_or_default();
            if let Some(id) = style.attribute("w:styleId") {
                self.looks.insert(id.to_owned(), look_of(name));
            }
        }
        Ok(())
    }

    fn read_lists(&mut self) -> Result<()> {
        let Some(part) = self.part("word/numbering.xml")? else {
            return Ok(());
        };
        let Some(part) = part.child("w:numbering") else {
            return Ok(());
        };
        let mut kinds: HashMap<&str, Vec<bool>> = HashMap::new();
        for list in part
            .children
            .iter()
            .filter(|one| one.name == "w:abstractNum")
        {
            let levels = list.children.iter().filter(|one| one.name == "w:lvl");
            let levels = levels.map(|level| {
                let format = level.child("w:numFmt").and_then(Node::value);
                !matches!(format, Some("bullet" | "none"))
            });
            if let Some(id) = list.attribute("w:abstractNumId") {
                kinds.insert(id, levels.collect());
            }
        }
        for list in part.children.iter().filter(|one| one.name == "w:num") {
            let kind = list.child("w:abstractNumId").and_then(Node::value);
            if let (Some(id), Some(kind)) = (list.attribute("w:numId"), kind)
                && let Some(levels) = kinds.get(kind)
            {
                self.lists.insert(id.to_owned(), levels.clone());
            }
        }
        Ok(())
    }

    fn blocks(&mut self, parent: &Node) {
        for node in &parent.children {
            match node.name.as_str() {
                "w:p" => self.paragraph(node),
                "w:tbl" => self.table(node),
                "w:sdt" => {
                    if let Some(inside) = node.child("w:sdtContent") {
                        self.blocks(inside);
                    }
                }
                "w:ins" | "w:moveTo" | "w:customXml" | "w:smartTag" => self.blocks(node),
                _ => {}
            }
        }
    }

    fn paragraph(&mut self, node: &Node) {
        let details = node.child("w:pPr");
        let style = details
            .and_then(|one| one.child("w:pStyle"))
            .and_then(Node::value);
        let mut look = style
            .and_then(|style| self.looks.get(style).copied())
            .unwrap_or(Look::Plain);
        let outline = details
            .and_then(|one| one.child("w:outlineLvl"))
            .and_then(Node::value)
            .and_then(|level| level.parse::<u8>().ok())
            .filter(|level| *level < 9);
        if let (Look::Plain, Some(level)) = (look, outline) {
            look = Look::Heading(Level::from_number(level + 1));
        }
        let mut line = Line {
            text: RichText::default(),
            media: Vec::new(),
        };
        self.inline(node, &Style::default(), &mut line);
        let Line { text, media } = line;

        let list = details.and_then(|one| one.child("w:numPr"));
        let list_id = list
            .and_then(|list| list.child("w:numId"))
            .and_then(Node::value);
        let level = list
            .and_then(|list| list.child("w:ilvl"))
            .and_then(Node::value)
            .and_then(|level| level.parse::<usize>().ok())
            .unwrap_or_default();
        let mut kind = match look {
            Look::Title => {
                let title = text.to_text().trim().to_owned();
                if self.title.is_none() && !title.is_empty() && self.out.is_empty() {
                    self.title = Some(title);
                    self.out.extend(media);
                    return;
                }
                TextKind::Heading(Level::One)
            }
            Look::Heading(level) => TextKind::Heading(level),
            Look::Quote => TextKind::Quote,
            Look::Code => TextKind::code(),
            Look::Bullet => TextKind::Bullet,
            Look::Number => TextKind::Number,
            Look::Plain => TextKind::Paragraph,
        };
        // Headings can have numbers too, but they are not lists.
        if let (TextKind::Paragraph | TextKind::Bullet | TextKind::Number, Some(id)) =
            (&kind, list_id)
            && id != "0"
        {
            let has_numbers = self.lists.get(id).and_then(|levels| levels.get(level));
            kind = if has_numbers.copied().unwrap_or(false) {
                TextKind::Number
            } else {
                TextKind::Bullet
            };
        }
        let mut text = text;
        let first = text.as_str().chars().next();
        if let Some(checked) = match first {
            Some('☐') => Some(false),
            Some('☑' | '☒') => Some(true),
            _ => None,
        } && matches!(kind, TextKind::Paragraph | TextKind::Bullet)
        {
            kind = TextKind::ToDo { checked };
            let rest = text.as_str()['☐'.len_utf8()..].trim_start().len();
            text = text.slice(text.len() - rest..text.len());
        }
        let depth = if kind.is_list() {
            let deepest = self.list_depth.map_or(0, |depth| depth + 1);
            let depth = level.min(deepest);
            self.list_depth = Some(depth);
            depth
        } else {
            self.list_depth = None;
            0
        };
        if kind == TextKind::code() {
            let text = text.to_text().into_owned();
            // Every line of code is a paragraph.
            if let Some(Block {
                kind: BlockKind::Text { kind, text: before },
                ..
            }) = self.out.last_mut()
                && *kind == TextKind::code()
            {
                before.push(&format!("\n{text}"), &Style::default());
                return;
            }
            self.out.push(Block::text_block(kind, text.as_str()));
            return;
        }
        let is_empty = text.as_str().trim().is_empty();
        // Word uses empty lines as space, so only one of them stays.
        let is_space = is_empty && kind == TextKind::Paragraph;
        let last_is_space = self
            .out
            .last()
            .is_none_or(|last| last.text().is_some_and(RichText::is_empty) && last.depth == 0);
        if !(is_space && (last_is_space || !media.is_empty())) {
            self.out
                .push(Block::text_block(kind.clone(), text).at_depth(depth));
        }
        let inside = depth + usize::from(kind.is_list());
        self.out
            .extend(media.into_iter().map(|block| block.at_depth(inside)));
    }

    fn inline(&mut self, parent: &Node, style: &Style, out: &mut Line) {
        for node in &parent.children {
            match node.name.as_str() {
                "w:r" => self.run(node, style, out),
                "w:hyperlink" => {
                    let link = node.attribute("r:id").and_then(|id| self.targets.get(id));
                    let link = link.and_then(|link| self.links.link(link));
                    let style = Style {
                        link: link.or_else(|| style.link.clone()),
                        ..style.clone()
                    };
                    self.inline(node, &style, out);
                }
                "w:sdt" => {
                    if let Some(inside) = node.child("w:sdtContent") {
                        self.inline(inside, style, out);
                    }
                }
                "m:oMath" | "m:oMathPara" => {
                    let mut text = String::new();
                    collect_text(node, "m:t", &mut text);
                    out.text.push(&text, style);
                }
                "w:ins" | "w:moveTo" | "w:fldSimple" | "w:smartTag" | "w:customXml" => {
                    self.inline(node, style, out);
                }
                // Text that was deleted, comments, bookmarks and the like.
                _ => {}
            }
        }
    }

    fn run(&mut self, node: &Node, style: &Style, out: &mut Line) {
        let mut style = style.clone();
        if let Some(look) = node.child("w:rPr") {
            for (names, mark) in [
                (&["w:b"][..], Mark::Bold),
                (&["w:i"], Mark::Italic),
                (&["w:u"], Mark::Underline),
                (&["w:strike", "w:dstrike"], Mark::Strikethrough),
            ] {
                if names.iter().any(|name| look.is_on(name) == Some(true)) {
                    style.marks.set(mark, true);
                }
            }
            // Word underlines links by itself.
            if style.link.is_some() {
                style.marks.set(Mark::Underline, false);
            }
            let highlight = look.child("w:highlight").and_then(Node::value);
            if let Some(color) = highlight.and_then(highlight_color) {
                style.tint = Some(Tint::Background(color));
            }
        }
        for node in &node.children {
            match node.name.as_str() {
                "w:t" => out.text.push(&node.text, &style),
                "w:tab" => out.text.push("\t", &style),
                "w:br" | "w:cr" => {
                    // Other kinds are ends of pages and columns.
                    if !matches!(node.attribute("w:type"), Some("page" | "column")) {
                        out.text.push("\n", &style);
                    }
                }
                "w:noBreakHyphen" => out.text.push("-", &style),
                "w:footnoteReference" => {
                    let id = node.attribute("w:id").unwrap_or_default();
                    out.text.push(&format!("[{id}]"), &style);
                }
                "w:drawing" | "w:pict" | "w:object" => out.media.extend(self.picture(node)),
                // The same thing for new and for old versions of Word.
                "mc:AlternateContent" => {
                    let picture = node.child("mc:Choice").and_then(|node| self.picture(node));
                    let old = || node.child("mc:Fallback");
                    match picture {
                        Some(picture) => out.media.push(picture),
                        None => out.media.extend(old().and_then(|node| self.picture(node))),
                    }
                }
                _ => {}
            }
        }
    }

    fn picture(&mut self, node: &Node) -> Option<Block> {
        let id = node
            .find("a:blip")
            .and_then(|blip| blip.attribute("r:embed"))
            .or_else(|| node.find("v:imagedata")?.attribute("r:id"))?;
        let target = self.targets.get(id)?;
        let path = match target.strip_prefix('/') {
            Some(path) => path.to_owned(),
            None => format!("word/{target}"),
        };
        let bytes = self.bytes(&path)?;
        let end = path.rsplit('.').next().unwrap_or("png").to_lowercase();
        let file = self
            .links
            .keep_bytes(&self.links.picture_name(&end), &bytes)?;
        let mut media = Media::of(file);
        let alt = node.find("wp:docPr").and_then(|one| one.attribute("descr"));
        media.alt = alt.filter(|alt| !alt.trim().is_empty()).map(Into::into);
        Some(Block::media(media))
    }

    fn table(&mut self, node: &Node) {
        self.list_depth = None;
        let mut rows: Vec<Vec<TableCell>> = Vec::new();
        let mut media = Vec::new();
        let mut header_row = false;
        // Where each column's merged cell started: its row and its place there.
        let mut started: HashMap<usize, (usize, usize)> = HashMap::new();
        for (index, line) in rows_of(node).into_iter().enumerate() {
            if index == 0 {
                header_row = line
                    .child("w:trPr")
                    .is_some_and(|look| look.is_on("w:tblHeader") == Some(true));
            }
            let mut cells = Vec::new();
            let mut column = 0;
            for cell in line.children.iter().filter(|one| one.name == "w:tc") {
                let look = cell.child("w:tcPr");
                let columns = look
                    .and_then(|look| look.child("w:gridSpan"))
                    .and_then(Node::value)
                    .and_then(|count| count.parse().ok())
                    .unwrap_or(1);
                let merge = look.and_then(|look| look.child("w:vMerge"));
                let goes_on = merge.is_some_and(|merge| merge.value() != Some("restart"));
                if goes_on && let Some((row, place)) = started.get(&column) {
                    let above: Option<&mut TableCell> =
                        rows.get_mut(*row).and_then(|row| row.get_mut(*place));
                    if let Some(above) = above {
                        above.span.rows = index - row + 1;
                    }
                    column += columns;
                    continue;
                }
                if merge.is_some() {
                    started.insert(column, (index, cells.len()));
                } else {
                    started.remove(&column);
                }
                let (text, inside) = self.cell(cell);
                media.extend(inside);
                cells.push(TableCell {
                    text,
                    span: Span { columns, rows: 1 },
                    tint: None,
                });
                column += columns;
            }
            rows.push(cells);
        }
        self.out.extend(table_blocks(rows, header_row, false));
        self.out.extend(media);
    }

    /// The text of a cell, with a line for every paragraph.
    fn cell(&mut self, cell: &Node) -> (RichText, Vec<Block>) {
        let before = std::mem::take(&mut self.out);
        self.blocks(cell);
        let inside = std::mem::replace(&mut self.out, before);
        self.list_depth = None;
        let mut text = RichText::default();
        let mut media = Vec::new();
        for block in inside {
            match &block.kind {
                BlockKind::Text { kind, text: line } => {
                    if line.is_empty() {
                        continue;
                    }
                    if !text.is_empty() {
                        text.push("\n", &Style::default());
                    }
                    if let TextKind::Bullet | TextKind::Number = kind {
                        text.push("• ", &Style::default());
                    }
                    text.append(line);
                }
                BlockKind::Media(_) => media.push(block.at_depth(0)),
                _ => {}
            }
        }
        (text, media)
    }

    fn footnotes(&mut self, part: &Node) {
        self.list_depth = None;
        let notes = part.child("w:footnotes").map(|notes| &notes.children[..]);
        for note in notes.unwrap_or_default() {
            // The first two are lines that Word draws.
            if note.name != "w:footnote" || note.attribute("w:type").is_some() {
                continue;
            }
            let (text, _) = self.cell(note);
            let id = note.attribute("w:id").unwrap_or_default();
            let mut line = RichText::from(format!("[{id}] ").as_str());
            let start = text.len() - text.as_str().trim_start().len();
            line.append(&text.slice(start..text.len()));
            self.out.push(Block::paragraph(line));
        }
    }
}

/// The rows of a table, also those that are in other elements.
fn rows_of(table: &Node) -> Vec<&Node> {
    let mut rows = Vec::new();
    for node in &table.children {
        match node.name.as_str() {
            "w:tr" => rows.push(node),
            "w:sdt" | "w:sdtContent" | "w:ins" => rows.extend(rows_of(node)),
            _ => {}
        }
    }
    rows
}

fn collect_text(node: &Node, name: &str, out: &mut String) {
    if node.name == name {
        out.push_str(&node.text);
    }
    for child in &node.children {
        collect_text(child, name, out);
    }
}

fn look_of(name: &str) -> Look {
    let name = name.to_lowercase();
    if let Some(level) = name.strip_prefix("heading ") {
        return level.parse().map_or(Look::Plain, |level| {
            Look::Heading(Level::from_number(level))
        });
    }
    match name.as_str() {
        "title" => Look::Title,
        "quote" | "intense quote" => Look::Quote,
        "html preformatted" | "code" | "source code" | "plain text" => Look::Code,
        _ if name.starts_with("list bullet") => Look::Bullet,
        _ if name.starts_with("list number") => Look::Number,
        _ => Look::Plain,
    }
}

fn highlight_color(name: &str) -> Option<Color> {
    Some(match name {
        "yellow" | "darkYellow" => Color::Yellow,
        "green" | "darkGreen" => Color::Green,
        "cyan" | "blue" | "darkBlue" | "darkCyan" => Color::Blue,
        "magenta" => Color::Pink,
        "darkMagenta" => Color::Purple,
        "red" | "darkRed" => Color::Red,
        "lightGray" | "darkGray" => Color::Grey,
        _ => return None,
    })
}
