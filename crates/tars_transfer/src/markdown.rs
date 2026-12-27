//! Writes pages as Markdown that Notion, Obsidian and GitHub understand.

use tars_core::{
    Block, BlockKind, Level, MENTION, Mark, Marks, Mention, PageId, PageLink, Resolver, RichText,
    StoredFile, Style, TextKind, read_markdown_line,
};

use crate::{ExportPage, Lost, book::Places, html::styled_text, lost::Losses};

/// How far things inside a list are moved to the right.
const INDENT: usize = 4;
/// Stands for text that is empty, where Markdown needs some.
const NOTHING: &str = "&nbsp;";

struct Writer<'a> {
    page: PageId,
    places: &'a Places,
    losses: &'a Losses,
}

/// `row` has the values of the page, if it is a row of a database.
pub(crate) fn page(
    page: &ExportPage,
    row: Option<&[(String, String)]>,
    places: &Places,
    losses: &Losses,
) -> String {
    let writer = Writer {
        page: page.note.id,
        places,
        losses,
    };
    if page.note.icon.is_some() || page.note.cover.is_some() {
        losses.add(Lost::IconsAndCovers);
    }
    let mut out = format!("# {}\n", escaped(page.title()).replace('\n', " "));
    let row = row.unwrap_or_default();
    if !row.is_empty() {
        out.push('\n');
    }
    for (name, value) in row {
        let line = format!("{name}: {value}").replace(['\n', '\r'], " ");
        out.push_str(&line);
        out.push('\n');
    }
    let body = writer.blocks(&page.blocks);
    if !body.is_empty() {
        out.push('\n');
        out.push_str(&body);
        out.push('\n');
    }
    out
}

/// What has to be next to each other to be one list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Bullets,
    Numbers,
    Alone,
}

/// The first block and everything inside it.
pub(crate) fn split_whole(blocks: &[Block]) -> (&Block, &[Block], &[Block]) {
    let depth = blocks[0].depth;
    let end = blocks[1..]
        .iter()
        .position(|block| block.depth <= depth)
        .map_or(blocks.len(), |inside| inside + 1);
    (&blocks[0], &blocks[1..end], &blocks[end..])
}

impl Writer<'_> {
    fn blocks(&self, mut blocks: &[Block]) -> String {
        let mut out = String::new();
        let mut before = None;
        let mut count = 0;
        while !blocks.is_empty() {
            let (block, inside, rest) = split_whole(blocks);
            blocks = rest;
            count = if block.text_kind() == Some(&TextKind::Number) {
                count + 1
            } else {
                0
            };
            let (text, family) = self.block(block, inside, count);
            if text.trim().is_empty() {
                if block.text_kind() == Some(&TextKind::Paragraph) && !blocks.is_empty() {
                    self.losses.add(Lost::EmptyLines);
                }
                continue;
            }
            if let Some(before) = before {
                let is_same_list = before == family && family != Family::Alone;
                out.push_str(if is_same_list { "\n" } else { "\n\n" });
            }
            out.push_str(&text);
            before = Some(family);
        }
        out
    }

    /// Text and then the blocks inside, moved to the right.
    fn item(&self, marker: &str, text: &str, inside: &[Block]) -> String {
        let indent = " ".repeat(marker.len().max(INDENT));
        let text = if text.is_empty() { NOTHING } else { text };
        // Further lines of the same text start below its first letter.
        let text = text.replace('\n', &format!("\n{}", " ".repeat(marker.len())));
        let mut out = format!("{marker}{text}");
        let inner = self.blocks(inside);
        if !inner.is_empty() {
            let is_list = inside
                .first()
                .and_then(Block::text_kind)
                .is_some_and(|kind| {
                    matches!(
                        kind,
                        TextKind::Bullet | TextKind::Number | TextKind::ToDo { .. }
                    )
                });
            out.push_str(if is_list { "\n" } else { "\n\n" });
            out.push_str(&with_start(&inner, &indent));
        }
        out
    }

    fn block(&self, block: &Block, inside: &[Block], count: usize) -> (String, Family) {
        if block.tint.is_some() {
            self.losses.add(Lost::Colors);
        }
        let text = match &block.kind {
            BlockKind::Text { kind, text } => return self.text_block(kind, text, inside, count),
            BlockKind::Divider => "---".into(),
            BlockKind::Page { page, title, .. } => match self.places.link(self.page, *page) {
                Some(link) => {
                    let title = self.places.title(*page).unwrap_or(title);
                    format!("[{}]({link})", escaped(title))
                }
                None => {
                    self.losses.add(Lost::PageLinks);
                    escaped(title)
                }
            },
            BlockKind::Media(media) => {
                let Some(file) = &media.file else {
                    return (String::new(), Family::Alone);
                };
                if media.width.is_some()
                    || media.crop.is_some()
                    || media.shape != tars_core::Shape::Rectangle
                    || media.align != tars_core::Align::Center
                {
                    self.losses.add(Lost::PictureLook);
                }
                let link = self
                    .places
                    .file_link(self.page, &file.hash)
                    .unwrap_or_default();
                let name = media.alt.as_ref().unwrap_or(&file.name);
                let caption = inside.first().and_then(Block::text);
                let caption = caption
                    .map(|caption| self.line(caption, Where::Text).replace('\n', " "))
                    .filter(|caption| !caption.is_empty())
                    .map(|caption| format!(" \"{}\"", caption.replace('"', "&quot;")))
                    .unwrap_or_default();
                format!("![{}]({link}{caption})", escaped(name).replace('\n', " "))
            }
            BlockKind::Bookmark(bookmark) => {
                self.losses.add(Lost::Bookmarks);
                web_link(bookmark.title.as_deref(), &bookmark.url)
            }
            BlockKind::Embed(embed) => {
                self.losses.add(Lost::Bookmarks);
                web_link(embed.title.as_deref(), &embed.url)
            }
            BlockKind::Equation(source) => format!("$$\n{}\n$$", source.trim()),
            BlockKind::Table(table) => {
                if table.header_column {
                    self.losses.add(Lost::TableLook);
                }
                self.table(table.header_row, inside)
            }
            BlockKind::Columns => {
                self.losses.add(Lost::Columns);
                self.blocks(inside)
            }
            BlockKind::Column { .. } | BlockKind::Row => self.blocks(inside),
            BlockKind::Synced { .. } => {
                self.losses.add(Lost::Synced);
                self.blocks(inside)
            }
            BlockKind::Contents | BlockKind::Breadcrumb => {
                self.losses.add(Lost::Contents);
                String::new()
            }
            BlockKind::Button(_) => {
                self.losses.add(Lost::Buttons);
                String::new()
            }
            BlockKind::Unknown { .. } => {
                self.losses.add(Lost::Unknown);
                String::new()
            }
        };
        (text, Family::Alone)
    }

    fn text_block(
        &self,
        kind: &TextKind,
        text: &RichText,
        inside: &[Block],
        count: usize,
    ) -> (String, Family) {
        let line = || self.line(text, Where::Text);
        let out = match kind {
            TextKind::Bullet => return (self.item("- ", &line(), inside), Family::Bullets),
            TextKind::Number => {
                let marker = format!("{count}. ");
                return (self.item(&marker, &line(), inside), Family::Numbers);
            }
            TextKind::ToDo { checked } => {
                let tick = if *checked { "x" } else { " " };
                let text = line();
                let text = if text.is_empty() { NOTHING } else { &text };
                let text = format!("[{tick}] {text}");
                return (self.item("- ", &text, inside), Family::Bullets);
            }
            TextKind::Paragraph | TextKind::Cell(_) | TextKind::Caption => {
                let inner = self.blocks(inside);
                if !inner.is_empty() {
                    self.losses.add(Lost::Indents);
                }
                joined(&line(), &inner)
            }
            TextKind::Heading(level) => {
                format!("{} {}", hashes(*level), line().replace("\\\n", " "))
            }
            TextKind::Quote => {
                let text = line();
                let text = if text.is_empty() { NOTHING } else { &text };
                with_start(&joined(text, &self.blocks(inside)), "> ")
            }
            TextKind::Callout { icon } => {
                let first = format!("{icon} {}", line());
                let inner = self.blocks(inside);
                format!("<aside>\n{}\n\n</aside>", joined(first.trim_end(), &inner))
            }
            TextKind::Toggle { open } => self.toggle(None, *open, text, inside),
            TextKind::ToggleHeading { level, open } => {
                self.toggle(Some(*level), *open, text, inside)
            }
            TextKind::Code { language, .. } => {
                let code = fenced(language, text.as_str());
                let caption = self.blocks(inside);
                joined(&code, &caption)
            }
        };
        (out, Family::Alone)
    }

    fn toggle(
        &self,
        level: Option<Level>,
        open: bool,
        text: &RichText,
        inside: &[Block],
    ) -> String {
        let text = styled_text(&self.flat(text), &|text| html_escaped(text));
        let text = match level {
            Some(level) => format!("<h{0}>{text}</h{0}>", level.number()),
            None => text,
        };
        let open = if open { " open" } else { "" };
        let inner = self.blocks(inside);
        let inner = if inner.is_empty() {
            inner
        } else {
            format!("{inner}\n\n")
        };
        format!("<details{open}>\n<summary>{text}</summary>\n\n{inner}</details>")
    }

    fn table(&self, header_row: bool, mut inside: &[Block]) -> String {
        let mut rows: Vec<Vec<String>> = Vec::new();
        while !inside.is_empty() {
            let (_, cells, rest) = split_whole(inside);
            inside = rest;
            let row = cells.iter().map(|cell| {
                if cell.span() != tars_core::Span::ONE {
                    self.losses.add(Lost::MergedCells);
                }
                if cell.tint.is_some() {
                    self.losses.add(Lost::Colors);
                }
                let text = cell.text().map(|text| self.line(text, Where::Cell));
                text.unwrap_or_default()
            });
            rows.push(row.collect());
        }
        let columns = rows.first().map(Vec::len).unwrap_or_default();
        // A table must have a header, so one without any gets an empty one.
        if !header_row {
            rows.insert(0, vec![String::new(); columns]);
        }
        let mut lines: Vec<_> = rows
            .iter()
            .map(|row| format!("| {} |", row.join(" | ")))
            .collect();
        lines.insert(1.min(lines.len()), format!("|{}", " --- |".repeat(columns)));
        lines.join("\n")
    }

    /// The text with only what Markdown has: marks, links and equations.
    fn flat(&self, text: &RichText) -> RichText {
        let mut out = RichText::default();
        for (range, style) in text.runs() {
            if style.tint.is_some() {
                self.losses.add(Lost::Colors);
            }
            let mut plain = Style {
                marks: style.marks,
                ..Style::default()
            };
            plain.link = style.link.as_ref().and_then(|link| {
                let Ok(page) = link.parse::<PageLink>() else {
                    return Some(link.clone());
                };
                let link = self.places.link(self.page, page.page);
                if link.is_none() {
                    self.losses.add(Lost::PageLinks);
                }
                link.map(Into::into)
            });
            let Some(mention) = &style.mention else {
                out.push(&text.as_str()[range], &plain);
                continue;
            };
            for _ in 0..range.len() / MENTION.len_utf8() {
                self.flat_mention(mention, &mut plain.clone(), &mut out);
            }
        }
        out
    }

    fn flat_mention(&self, mention: &Mention, style: &mut Style, out: &mut RichText) {
        match mention {
            Mention::Page { link, title } => {
                let address = self.places.link(self.page, link.page);
                if address.is_none() {
                    self.losses.add(Lost::PageLinks);
                }
                style.link = address.map(Into::into);
                let title = self.places.title(link.page).unwrap_or(title);
                out.push(title, style);
            }
            Mention::Date { .. } => {
                let (text, reminds) = date_text(mention);
                self.losses.add(Lost::DateMentions);
                if reminds {
                    self.losses.add(Lost::Reminders);
                }
                out.push(&text, style);
            }
            Mention::Equation { source } => {
                let source = source.trim();
                // Such a formula would end too early or not start at all.
                if source.is_empty() || source.contains(['$', '\n']) {
                    out.push(source, style);
                } else {
                    let equation = Mention::Equation {
                        source: source.into(),
                    };
                    out.append(&RichText::mention(equation, style));
                }
            }
            Mention::Web { url, title, .. } => {
                style.link = Some(url.clone());
                out.push(title, style);
            }
            Mention::Emoji { .. } => {
                self.losses.add(Lost::CustomEmoji);
                out.push(&mention.shown(), style);
            }
            Mention::NoPage { .. } | Mention::Tag(_) => out.push(&mention.shown(), style),
        }
    }

    fn line(&self, text: &RichText, place: Where) -> String {
        let flat = self.flat(text);
        let pretty = pretty(&flat, place);
        // Signs beside each other can mean something else together, such as
        // bold right before a letter. HTML always means the same.
        let wrapped = match place {
            Where::Text => pretty.clone(),
            Where::Cell => pretty.replace("\\|", "|").replace("<br>", "\\\n"),
        };
        if is_same(&read_markdown_line(&wrapped, &AsWritten), &flat) {
            return pretty;
        }
        styled_text(&flat, &|text| {
            let text = escaped(text);
            match place {
                Where::Text => at_line_starts(&text),
                Where::Cell => text.replace('|', "\\|"),
            }
        })
        .replace('\n', "<br>")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Where {
    Text,
    /// In a table, where a line can't end.
    Cell,
}

/// Keeps every address as it is, to compare what was written.
struct AsWritten;

impl Resolver for AsWritten {
    fn file(&self, _: &str) -> Option<StoredFile> {
        None
    }

    fn link(&self, address: &str) -> Option<std::sync::Arc<str>> {
        Some(address.into())
    }
}

/// The day and time of a date in the text, and whether it reminds.
pub(crate) fn date_text(mention: &Mention) -> (String, bool) {
    let Mention::Date {
        date, time, remind, ..
    } = mention
    else {
        return (mention.shown().into_owned(), false);
    };
    // Words such as "Today" would be wrong tomorrow.
    let date = date.strftime("%-d %B %Y");
    let text = match time {
        Some(time) => format!("{date} {}", time.strftime("%H:%M")),
        None => date.to_string(),
    };
    (text, remind.is_some())
}

/// Whether two texts look the same. Spaces have no look, and an address that is
/// its own link is only text in one of them.
pub(crate) fn is_same(a: &RichText, b: &RichText) -> bool {
    let plain = |text: &RichText| {
        let mut out = RichText::default();
        for (range, style) in text.runs() {
            let run = &text.as_str()[range];
            let mut style = style.clone();
            style.link = style.link.filter(|link| {
                !link.ends_with(run)
                    || !(run.contains("://") || run.starts_with("www.") || run.contains('@'))
            });
            for piece in run.split_inclusive(char::is_whitespace) {
                let word = piece.trim_end_matches(char::is_whitespace);
                out.push(word, &style);
                let space = Style {
                    link: style.link.clone(),
                    ..Style::default()
                };
                out.push(&piece[word.len()..], &space);
            }
        }
        out
    };
    plain(a) == plain(b)
}

fn hashes(level: Level) -> String {
    "#".repeat(level.number().into())
}

fn joined(first: &str, inner: &str) -> String {
    match (first.is_empty(), inner.is_empty()) {
        (_, true) => first.to_owned(),
        (true, false) => inner.to_owned(),
        (false, false) => format!("{first}\n\n{inner}"),
    }
}

/// Puts something before every line. Empty lines don't get spaces.
fn with_start(text: &str, start: &str) -> String {
    let lines: Vec<_> = text
        .split('\n')
        .map(|line| {
            if line.is_empty() {
                start.trim_end().to_owned()
            } else {
                format!("{start}{line}")
            }
        })
        .collect();
    lines.join("\n")
}

fn web_link(title: Option<&str>, url: &str) -> String {
    let title = title.map(str::trim).filter(|title| !title.is_empty());
    let url_part = url
        .replace('(', "%28")
        .replace(')', "%29")
        .replace(' ', "%20");
    format!(
        "[{}]({url_part})",
        escaped(title.unwrap_or(url)).replace('\n', " ")
    )
}

/// Code between lines of backticks, more of them than the code has itself.
fn fenced(language: &str, code: &str) -> String {
    let longest = code
        .split(|char| char != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{language}\n{code}\n{fence}")
}

fn html_escaped(text: &str) -> String {
    crate::html::escaped(text)
}

/// Text in which no sign means anything to Markdown.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut chars = text.chars().peekable();
    let mut before = ' ';
    while let Some(char) = chars.next() {
        let after = chars.peek().copied().unwrap_or(' ');
        let means_something = match char {
            '\\' | '`' | '*' | '[' | ']' | '<' | '$' => true,
            // Inside a word it is only a letter.
            '_' => !(before.is_alphanumeric() && after.is_alphanumeric()),
            '~' => before == '~' || after == '~',
            '&' => after.is_ascii_alphanumeric() || after == '#',
            _ => false,
        };
        if means_something {
            out.push('\\');
        }
        out.push(char);
        before = char;
    }
    out
}

/// Escapes signs that only mean something at the start of a line.
fn at_line_starts(text: &str) -> String {
    let lines: Vec<_> = text
        .split('\n')
        .map(|line| {
            let digits = line.len()
                - line
                    .trim_start_matches(|char: char| char.is_ascii_digit())
                    .len();
            let rest = &line[digits..];
            if digits > 0 && rest.starts_with(['.', ')']) {
                format!("{}\\{rest}", &line[..digits])
            } else if line.starts_with(['#', '+', '-', '>', '=', '|', '~', ':']) {
                format!("\\{line}")
            } else {
                line.to_owned()
            }
        })
        .collect();
    lines.join("\n")
}

/// Marks in the order that they are opened.
const ORDER: [Mark; 4] = [
    Mark::Bold,
    Mark::Italic,
    Mark::Strikethrough,
    Mark::Underline,
];

const fn signs(mark: Mark) -> (&'static str, &'static str) {
    match mark {
        Mark::Bold => ("**", "**"),
        Mark::Italic => ("*", "*"),
        Mark::Strikethrough => ("~~", "~~"),
        Mark::Underline => ("<u>", "</u>"),
        Mark::Code => ("`", "`"),
    }
}

/// A piece of text with one look, without spaces at its ends.
struct Piece<'a> {
    text: &'a str,
    style: &'a Style,
}

/// Cuts the text so that spaces are never at the edge of something bold.
fn pieces(text: &RichText) -> Vec<(Piece<'_>, bool)> {
    let mut out = Vec::new();
    for (range, style) in text.runs() {
        let run = &text.as_str()[range];
        if style.mention.is_some() || style.marks.has(Mark::Code) {
            out.push((Piece { text: run, style }, false));
            continue;
        }
        let start = run.len() - run.trim_start().len();
        let end = run.trim_end().len().max(start);
        for (part, is_space) in [
            (0..start, true),
            (start..end, false),
            (end..run.len(), true),
        ] {
            if !part.is_empty() {
                let text = &run[part];
                out.push((Piece { text, style }, is_space));
            }
        }
    }
    out
}

/// The text as people write Markdown.
fn pretty(text: &RichText, place: Where) -> String {
    let mut out = String::new();
    let mut open: Vec<Mark> = Vec::new();
    let mut link: Option<&str> = None;
    let close = |open: &mut Vec<Mark>, out: &mut String, keep: &dyn Fn(Mark) -> bool| {
        while let Some(at) = open.iter().position(|mark| !keep(*mark)) {
            // Everything that was opened after it ends too.
            while open.len() > at {
                if let Some(mark) = open.pop() {
                    out.push_str(signs(mark).1);
                }
            }
        }
    };
    let pieces = pieces(text);
    for (index, (piece, is_space)) in pieces.iter().enumerate() {
        let next = pieces[index..].iter().find(|(_, is_space)| !is_space);
        // A space belongs to a mark only if the text on both sides has it.
        let marks = match (is_space, next) {
            (true, Some((next, _))) => {
                let mut both = Marks::default();
                for mark in ORDER {
                    both.set(mark, next.style.marks.has(mark) && open.contains(&mark));
                }
                both
            }
            (true, None) => Marks::default(),
            (false, _) => piece.style.marks,
        };
        let wanted = piece.style.link.as_deref();
        if link != wanted {
            close(&mut open, &mut out, &|_| false);
            if let Some(link) = link {
                out.push_str(&format!("]({})", address(link)));
            }
            if wanted.is_some() {
                out.push('[');
            }
            link = wanted;
        }
        close(&mut open, &mut out, &|mark| marks.has(mark));
        for mark in ORDER {
            if marks.has(mark) && !open.contains(&mark) {
                out.push_str(signs(mark).0);
                open.push(mark);
            }
        }
        if let Some(Mention::Equation { source }) = &piece.style.mention {
            out.push_str(&format!("${source}$"));
        } else if piece.style.marks.has(Mark::Code) {
            out.push_str(&code_span(piece.text));
        } else {
            out.push_str(&escaped(piece.text));
        }
    }
    close(&mut open, &mut out, &|_| false);
    if let Some(link) = link {
        out.push_str(&format!("]({})", address(link)));
    }
    match place {
        Where::Text => at_line_starts(&out).replace('\n', "\\\n"),
        Where::Cell => out.replace('|', "\\|").replace('\n', "<br>"),
    }
}

fn address(link: &str) -> String {
    if link.contains(['(', ')', '<', '>', ' ']) {
        let link = link
            .replace('<', "%3C")
            .replace('>', "%3E")
            .replace(' ', "%20");
        return link.replace('(', "%28").replace(')', "%29");
    }
    link.to_owned()
}

fn code_span(code: &str) -> String {
    let longest = code
        .split(|char| char != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest + 1);
    let is_edge = code.starts_with(['`', ' ']) || code.ends_with(['`', ' ']);
    let space = if is_edge { " " } else { "" };
    format!("{fence}{space}{code}{space}{fence}")
}
