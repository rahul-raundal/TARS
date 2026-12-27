//! Writes pages as web pages, with the class names that Notion uses too, so
//! that one reader understands both.

use std::fmt::Write as _;

use tars_core::{
    Align, Block, BlockKind, CoverPicture, FileHash, MENTION, Mark, Media, MediaKind, Mention,
    PageFont, PageIcon, PageLink, RichText, Shape, Style, TextKind, Tint,
};
use tars_data::CellFile;

use crate::{
    Book, Cell, ExportPage, Lost, Sheet,
    book::Places,
    lost::Losses,
    markdown::{date_text, split_whole},
    write::{cell_text, row_of},
};

const STYLE: &str = include_str!("page.css");

/// Draws what a web page can't show by itself.
pub trait Draw {
    /// An SVG picture of a formula, and how far it goes below the line of text,
    /// in pixels.
    fn equation(&self, source: &str, is_block: bool) -> Option<(String, f32)>;

    /// An SVG picture of a Mermaid diagram.
    fn diagram(&self, source: &str) -> Option<String>;
}

/// Leaves formulas and diagrams as they were typed.
#[derive(Debug, Clone, Copy)]
pub struct NoDrawing;

impl Draw for NoDrawing {
    fn equation(&self, _: &str, _: bool) -> Option<(String, f32)> {
        None
    }

    fn diagram(&self, _: &str) -> Option<String> {
        None
    }
}

/// One page while it is written.
#[derive(Clone, Copy)]
pub(crate) struct Document<'a> {
    pub page: &'a ExportPage,
    pub places: &'a Places,
    pub losses: &'a Losses,
    pub draw: &'a dyn Draw,
    /// Whether every page is in the same file.
    pub is_one_file: bool,
}

pub(crate) fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for char in text.chars() {
        match char {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            char => out.push(char),
        }
    }
    out
}

/// Keeps spaces that a web page would make one.
fn with_spaces(text: &str) -> String {
    escaped(text).replace("  ", "&nbsp; ").replace('\n', "<br>")
}

fn whole_file(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n<style>\n{STYLE}</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n",
        escaped(title),
    )
}

/// A file with one ordinary page. `row` has its values, if it is a row.
pub(crate) fn text_page(document: &Document<'_>, row: &[(String, String)]) -> String {
    whole_file(document.page.title(), &document.article(row))
}

/// A file with the rows of a database.
pub(crate) fn sheet_page(document: &Document<'_>, sheet: &Sheet) -> String {
    whole_file(document.page.title(), &document.table_article(sheet))
}

/// Every page one after the other, each on a new sheet of paper.
pub(crate) fn one_file(book: &Book, places: &Places, losses: &Losses, draw: &dyn Draw) -> String {
    let articles: Vec<_> = book
        .pages
        .iter()
        .map(|page| {
            let document = Document {
                page,
                places,
                losses,
                draw,
                is_one_file: true,
            };
            match &page.sheet {
                Some(sheet) => document.table_article(sheet),
                None => {
                    let row = row_of(book, page.note.id, places).unwrap_or_default();
                    document.article(&row)
                }
            }
        })
        .collect();
    let title = book.pages.first().map_or("", |page| page.title());
    whole_file(title, &articles.join("\n"))
}

fn tint_name(tint: Tint) -> String {
    tint.into()
}

/// An SVG picture as the address of an image. Its inside is then apart from the
/// page and other pictures.
fn svg_address(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() * 5 / 4);
    out.push_str("data:image/svg+xml,");
    for char in svg.chars() {
        if char.is_ascii()
            && !matches!(char, '%' | '#' | '<' | '>' | '"' | '&')
            && !char.is_control()
        {
            out.push(char);
        } else {
            for byte in char.encode_utf8(&mut [0; 4]).bytes() {
                // Writing to a string can't fail.
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// Text with tags for its marks, links and colours. Mentions other than
/// equations are written as they are shown.
pub(crate) fn styled_text(text: &RichText, escape: &dyn Fn(&str) -> String) -> String {
    let mut out = String::new();
    for (range, style) in text.runs() {
        let inner = match &style.mention {
            Some(Mention::Equation { source }) => {
                let count = range.len() / MENTION.len_utf8();
                format!(
                    "<span class=\"equation\" data-latex=\"{0}\">{0}</span>",
                    escaped(source)
                )
                .repeat(count)
            }
            Some(mention) => escape(&mention.shown()),
            None => escape(&text.as_str()[range]),
        };
        out.push_str(&with_tags(inner, style, style.link.as_deref()));
    }
    out
}

fn with_tags(mut inner: String, style: &Style, link: Option<&str>) -> String {
    for mark in style.marks.iter() {
        let tag = match mark {
            Mark::Bold => "strong",
            Mark::Italic => "em",
            Mark::Underline => "u",
            Mark::Strikethrough => "del",
            Mark::Code => "code",
        };
        inner = format!("<{tag}>{inner}</{tag}>");
    }
    if let Some(tint) = style.tint {
        inner = format!(
            "<mark class=\"highlight-{}\">{inner}</mark>",
            tint_name(tint)
        );
    }
    if let Some(link) = link {
        inner = format!("<a href=\"{}\">{inner}</a>", escaped(link));
    }
    inner
}

/// The place of a table's first cell that covers each other one, so covered
/// cells can be left out.
fn covered_cells(rows: &[&[Block]]) -> Vec<Vec<bool>> {
    let columns = rows.iter().map(|row| row.len()).max().unwrap_or_default();
    let mut covered = vec![vec![false; columns]; rows.len()];
    for (row, cells) in rows.iter().enumerate() {
        for (column, cell) in cells.iter().enumerate() {
            if covered[row][column] {
                continue;
            }
            let span = cell.span();
            for (down, line) in covered.iter_mut().skip(row).take(span.rows).enumerate() {
                for (across, is_covered) in
                    line.iter_mut().skip(column).take(span.columns).enumerate()
                {
                    *is_covered = down > 0 || across > 0;
                }
            }
        }
    }
    covered
}

impl Document<'_> {
    fn page_address(&self, link: PageLink) -> Option<String> {
        if self.is_one_file {
            self.places.page(link.page)?;
            return Some(format!("#page-{}", link.page));
        }
        self.places.link(self.page.note.id, link.page)
    }

    fn file_address(&self, hash: &FileHash) -> String {
        let link = self.places.file_link(self.page.note.id, hash);
        let link = link.unwrap_or_default();
        if self.is_one_file {
            // Every page is read from where the first one is.
            return link.trim_start_matches("../").to_owned();
        }
        link
    }

    fn head(&self) -> String {
        let note = &self.page.note;
        let mut out = String::from("<header>\n");
        if let Some(cover) = &note.cover {
            let position = f32::from(cover.position) / 10.;
            match &cover.picture {
                CoverPicture::Image(hash) => {
                    let _ = writeln!(
                        out,
                        "<img class=\"page-cover-image\" src=\"{}\" alt=\"\" \
                         style=\"object-position: center {position}%\">",
                        escaped(&self.file_address(hash))
                    );
                }
                CoverPicture::Gradient(_) => self.losses.add(Lost::IconsAndCovers),
            }
        }
        match &note.icon {
            Some(PageIcon::Emoji(emoji)) => {
                let _ = writeln!(
                    out,
                    "<div class=\"page-header-icon\">{}</div>",
                    escaped(emoji)
                );
            }
            Some(PageIcon::Image(hash)) => {
                let _ = writeln!(
                    out,
                    "<div class=\"page-header-icon\"><img src=\"{}\" alt=\"\"></div>",
                    escaped(&self.file_address(hash))
                );
            }
            Some(PageIcon::Symbol { .. }) => self.losses.add(Lost::IconsAndCovers),
            None => {}
        }
        let _ = writeln!(
            out,
            "<h1 class=\"page-title\">{}</h1>",
            escaped(self.page.title())
        );
        out
    }

    fn article(&self, row: &[(String, String)]) -> String {
        let note = &self.page.note;
        let font = match note.look.font {
            PageFont::Default => "sans",
            PageFont::Serif => "serif",
            PageFont::Mono => "mono",
        };
        let small = if note.look.small_text {
            " small-text"
        } else {
            ""
        };
        let mut out = format!(
            "<article id=\"page-{}\" class=\"page {font}{small}\">\n{}",
            note.id,
            self.head()
        );
        if !row.is_empty() {
            out.push_str("<table class=\"properties\"><tbody>\n");
            for (name, value) in row {
                let _ = writeln!(
                    out,
                    "<tr><th>{}</th><td>{}</td></tr>",
                    escaped(name),
                    with_spaces(value)
                );
            }
            out.push_str("</tbody></table>\n");
        }
        out.push_str("</header>\n<div class=\"page-body\">\n");
        self.blocks(&self.page.blocks, &mut out);
        out.push_str("</div>\n</article>");
        out
    }

    fn table_article(&self, sheet: &Sheet) -> String {
        let id = self.page.note.id;
        let mut out = format!(
            "<article id=\"page-{id}\" class=\"page sans\">\n{}</header>\n\
             <div class=\"page-body\">\n<table class=\"collection-content\">\n<thead><tr>",
            self.head()
        );
        for name in &sheet.columns {
            let _ = write!(out, "<th>{}</th>", escaped(name));
        }
        out.push_str("</tr></thead>\n<tbody>\n");
        for row in &sheet.rows {
            let title = match row.title.trim() {
                "" => "Untitled",
                title => title,
            };
            let title = match self.page_address(PageLink::page(row.page)) {
                Some(link) => format!("<a href=\"{}\">{}</a>", escaped(&link), escaped(title)),
                None => escaped(title),
            };
            let _ = write!(out, "<tr><td>{title}</td>");
            for cell in &row.cells {
                let cell = match cell {
                    Cell::Text(_) => with_spaces(&cell_text(cell, id, id, self.places)),
                    Cell::Files(files) => self.cell_files(files),
                };
                let _ = write!(out, "<td>{cell}</td>");
            }
            out.push_str("</tr>\n");
        }
        out.push_str("</tbody>\n</table>\n</div>\n</article>");
        out
    }

    fn cell_files(&self, files: &[CellFile]) -> String {
        let links = files.iter().map(|file| {
            let address = match file {
                CellFile::Stored(file) => self.file_address(&file.hash),
                CellFile::Link(url) => url.to_string(),
            };
            format!(
                "<a href=\"{}\">{}</a>",
                escaped(&address),
                escaped(file.name())
            )
        });
        links.collect::<Vec<_>>().join(", ")
    }

    // Text

    fn text(&self, text: &RichText) -> String {
        let mut out = String::new();
        for (range, style) in text.runs() {
            let page = style
                .link
                .as_ref()
                .and_then(|link| link.parse::<PageLink>().ok());
            let link = match page {
                Some(page) => {
                    let link = self.page_address(page);
                    if link.is_none() {
                        self.losses.add(Lost::PageLinks);
                    }
                    link
                }
                None => style.link.as_ref().map(ToString::to_string),
            };
            let Some(mention) = &style.mention else {
                let inner = with_spaces(&text.as_str()[range]);
                out.push_str(&with_tags(inner, style, link.as_deref()));
                continue;
            };
            for _ in 0..range.len() / MENTION.len_utf8() {
                out.push_str(&self.mention(mention, style));
            }
        }
        out
    }

    fn mention(&self, mention: &Mention, style: &Style) -> String {
        let mut link = None;
        let inner = match mention {
            Mention::Page { link: page, title } => {
                link = self.page_address(*page);
                if link.is_none() {
                    self.losses.add(Lost::PageLinks);
                }
                escaped(self.places.title(page.page).unwrap_or(title))
            }
            Mention::Date { .. } => {
                let (text, reminds) = date_text(mention);
                self.losses.add(Lost::DateMentions);
                if reminds {
                    self.losses.add(Lost::Reminders);
                }
                format!("<time>{}</time>", escaped(&text))
            }
            Mention::Equation { source } => {
                let latex = escaped(source);
                match self.draw.equation(source, false) {
                    Some((svg, below)) => format!(
                        "<span class=\"equation\" data-latex=\"{latex}\">\
                         <img src=\"{}\" alt=\"{latex}\" style=\"vertical-align: -{below:.1}px\"></span>",
                        svg_address(&svg)
                    ),
                    None => {
                        format!("<span class=\"equation\" data-latex=\"{latex}\">{latex}</span>")
                    }
                }
            }
            Mention::Web { url, title, .. } => {
                link = Some(url.to_string());
                escaped(title)
            }
            Mention::Emoji { .. } => {
                self.losses.add(Lost::CustomEmoji);
                escaped(&mention.shown())
            }
            Mention::NoPage { .. } | Mention::Tag(_) => escaped(&mention.shown()),
        };
        with_tags(inner, style, link.as_deref())
    }

    // Blocks

    fn blocks(&self, mut blocks: &[Block], out: &mut String) {
        // The list that is open.
        let mut list: Option<&str> = None;
        while !blocks.is_empty() {
            let (block, inside, rest) = split_whole(blocks);
            blocks = rest;
            let wanted = match block.text_kind() {
                Some(TextKind::Bullet) => Some("ul"),
                Some(TextKind::Number) => Some("ol"),
                Some(TextKind::ToDo { .. }) => Some("ul class=\"to-do-list\""),
                _ => None,
            };
            if list != wanted {
                if let Some(list) = list {
                    let _ = writeln!(out, "</{}>", &list[..2]);
                }
                if let Some(wanted) = wanted {
                    let _ = writeln!(out, "<{wanted}>");
                }
                list = wanted;
            }
            // The last line is often only where the user would go on.
            let is_empty = block.text().is_some_and(RichText::is_empty);
            if is_empty
                && block.text_kind() == Some(&TextKind::Paragraph)
                && inside.is_empty()
                && !blocks.is_empty()
            {
                self.losses.add(Lost::EmptyLines);
            }
            self.block(block, inside, out);
        }
        if let Some(list) = list {
            let _ = writeln!(out, "</{}>", &list[..2]);
        }
    }

    fn block(&self, block: &Block, inside: &[Block], out: &mut String) {
        let tint = block
            .tint
            .map(|tint| format!("block-color-{}", tint_name(tint)));
        let class = |other: &str| match (&tint, other) {
            (None, "") => String::new(),
            (None, other) => format!(" class=\"{other}\""),
            (Some(tint), "") => format!(" class=\"{tint}\""),
            (Some(tint), other) => format!(" class=\"{other} {tint}\""),
        };
        // Writing to a string can't fail, so those results are dropped here.
        match &block.kind {
            BlockKind::Text { kind, text } => self.text_block(kind, text, inside, &class, out),
            BlockKind::Divider => out.push_str("<hr>\n"),
            BlockKind::Page { page, title, .. } => {
                let shown = escaped(self.places.title(*page).unwrap_or(title));
                match self.page_address(PageLink::page(*page)) {
                    Some(link) => {
                        let _ = writeln!(
                            out,
                            "<p class=\"link-to-page\"><a href=\"{}\">{shown}</a></p>",
                            escaped(&link)
                        );
                    }
                    None => {
                        self.losses.add(Lost::PageLinks);
                        let _ = writeln!(out, "<p>{shown}</p>");
                    }
                }
            }
            BlockKind::Columns => {
                let _ = writeln!(out, "<div{}>", class("column-list"));
                let shares = inside.iter().filter_map(|block| match block.kind {
                    BlockKind::Column { share } => Some(share),
                    _ => None,
                });
                let total = shares.sum::<u32>().max(1);
                let mut columns = inside;
                while !columns.is_empty() {
                    let (column, inner, rest) = split_whole(columns);
                    columns = rest;
                    if let BlockKind::Column { share } = column.kind {
                        let width = f64::from(share) * 100. / f64::from(total);
                        let _ = writeln!(out, "<div class=\"column\" style=\"width:{width:.2}%\">");
                    }
                    self.blocks(inner, out);
                    out.push_str("</div>\n");
                }
                out.push_str("</div>\n");
            }
            BlockKind::Column { .. } | BlockKind::Row => self.blocks(inside, out),
            BlockKind::Table(table) => self.table(table, inside, &class(""), out),
            BlockKind::Synced { .. } => {
                self.losses.add(Lost::Synced);
                self.blocks(inside, out);
            }
            BlockKind::Contents => self.contents(&class("table_of_contents"), out),
            BlockKind::Breadcrumb => self.losses.add(Lost::Contents),
            BlockKind::Media(media) => self.media(media, inside, out),
            BlockKind::Bookmark(bookmark) => {
                let title = bookmark.title.as_deref().unwrap_or(&bookmark.url);
                let description = bookmark.description.as_deref().unwrap_or_default();
                let _ = writeln!(
                    out,
                    "<figure{}><a href=\"{url}\"><div class=\"bookmark-title\">{}</div>\
                     <div class=\"bookmark-description\">{}</div>\
                     <div class=\"bookmark-href\">{url}</div></a></figure>",
                    class("bookmark"),
                    escaped(title),
                    escaped(description),
                    url = escaped(&bookmark.url),
                );
            }
            BlockKind::Embed(embed) => {
                self.losses.add(Lost::Bookmarks);
                let title = embed.title.as_deref().unwrap_or(&embed.url);
                let _ = writeln!(
                    out,
                    "<p><a href=\"{}\">{}</a></p>",
                    escaped(&embed.url),
                    escaped(title)
                );
                self.blocks(inside, out);
            }
            BlockKind::Equation(source) => {
                let latex = escaped(source);
                let picture = match self.draw.equation(source, true) {
                    Some((svg, _)) => {
                        format!("<img src=\"{}\" alt=\"{latex}\">", svg_address(&svg))
                    }
                    None => latex.clone(),
                };
                let _ = writeln!(
                    out,
                    "<figure{} data-latex=\"{latex}\">{picture}</figure>",
                    class("equation")
                );
            }
            BlockKind::Button(_) => self.losses.add(Lost::Buttons),
            BlockKind::Unknown { .. } => self.losses.add(Lost::Unknown),
        }
    }

    fn text_block(
        &self,
        kind: &TextKind,
        text: &RichText,
        inside: &[Block],
        class: &dyn Fn(&str) -> String,
        out: &mut String,
    ) {
        let line = self.text(text);
        let line = if line.is_empty() && kind.accepts_marks() {
            "&nbsp;".into()
        } else {
            line
        };
        let mut wrap = |start: String, end: &str| {
            out.push_str(&start);
            if !inside.is_empty() {
                out.push('\n');
                self.blocks(inside, out);
            }
            out.push_str(end);
            out.push('\n');
        };
        match kind {
            TextKind::Paragraph | TextKind::Cell(_) | TextKind::Caption => {
                if inside.is_empty() {
                    wrap(format!("<p{}>{line}</p>", class("")), "");
                } else {
                    self.losses.add(Lost::Indents);
                    wrap(
                        format!("<p{}>{line}</p>\n<div class=\"indented\">", class("")),
                        "</div>",
                    );
                }
            }
            TextKind::Heading(level) => {
                let level = level.number();
                wrap(format!("<h{level}{}>{line}</h{level}>", class("")), "");
            }
            TextKind::Bullet | TextKind::Number => {
                wrap(format!("<li{}>{line}", class("")), "</li>");
            }
            TextKind::ToDo { checked } => {
                let checked = if *checked { " checked" } else { "" };
                let start = format!(
                    "<li{}><input type=\"checkbox\" disabled{checked}> {line}",
                    class("to-do")
                );
                wrap(start, "</li>");
            }
            TextKind::Quote => wrap(format!("<blockquote{}>{line}", class("")), "</blockquote>"),
            TextKind::Callout { icon } => {
                let start = format!(
                    "<div{}><div class=\"icon\">{}</div><div class=\"callout-text\"><p>{line}</p>",
                    class("callout"),
                    escaped(icon)
                );
                wrap(start, "</div></div>");
            }
            TextKind::Toggle { open } => {
                let open = if self.is_one_file || *open {
                    " open"
                } else {
                    ""
                };
                wrap(
                    format!("<details{}{open}><summary>{line}</summary>", class("")),
                    "</details>",
                );
            }
            TextKind::ToggleHeading { level, open } => {
                let open = if self.is_one_file || *open {
                    " open"
                } else {
                    ""
                };
                let level = level.number();
                let start = format!(
                    "<details{}{open}><summary><h{level}>{line}</h{level}></summary>",
                    class("")
                );
                wrap(start, "</details>");
            }
            TextKind::Code { language, .. } => {
                let picture = kind
                    .is_diagram()
                    .then(|| self.draw.diagram(text.as_str()))
                    .flatten()
                    .map(|svg| {
                        format!(
                            "<img class=\"diagram\" src=\"{}\" alt=\"Diagram\">",
                            svg_address(&svg)
                        )
                    });
                let code = format!(
                    "<pre><code class=\"language-{}\">{}</code></pre>",
                    escaped(language),
                    escaped(text.as_str())
                );
                let caption = self.caption(inside);
                // The picture is drawn from the code, so only one is printed.
                let shown = match picture {
                    Some(picture) if self.is_one_file => picture,
                    Some(picture) => format!("{code}{picture}"),
                    None => code,
                };
                let _ = writeln!(out, "<figure{}>{shown}{caption}</figure>", class("code"));
            }
        }
    }

    fn caption(&self, inside: &[Block]) -> String {
        let text = inside.first().and_then(Block::text);
        let text = text.filter(|text| !text.is_empty());
        text.map(|text| format!("<figcaption>{}</figcaption>", self.text(text)))
            .unwrap_or_default()
    }

    fn media(&self, media: &Media, inside: &[Block], out: &mut String) {
        let Some(file) = &media.file else {
            return;
        };
        let address = escaped(&self.file_address(&file.hash));
        let name = escaped(&file.name);
        let can_play = !self.is_one_file;
        let shown = match media.kind {
            MediaKind::Image => {
                let alt = escaped(media.alt.as_deref().unwrap_or(&file.name));
                let mut css = Vec::new();
                if let Some(width) = media.width {
                    css.push(format!("width:{}%", f32::from(width) / 10.));
                }
                match media.shape {
                    Shape::Rectangle => {}
                    Shape::Rounded => css.push("border-radius:12px".into()),
                    Shape::Circle => css.push("border-radius:50%".into()),
                }
                if media.crop.is_some() {
                    self.losses.add(Lost::PictureLook);
                }
                let css = if css.is_empty() {
                    String::new()
                } else {
                    format!(" style=\"{}\"", css.join(";"))
                };
                let picture = format!("<img src=\"{address}\" alt=\"{alt}\"{css}>");
                match &media.link {
                    Some(link) => format!("<a href=\"{}\">{picture}</a>", escaped(link)),
                    None => picture,
                }
            }
            MediaKind::Video if can_play => {
                format!("<video controls src=\"{address}\"></video>")
            }
            MediaKind::Audio if can_play => {
                format!("<audio controls src=\"{address}\"></audio>")
            }
            MediaKind::Video | MediaKind::Audio | MediaKind::Pdf | MediaKind::File => {
                format!("<a class=\"file\" href=\"{address}\">{name}</a>")
            }
        };
        let align = match media.align {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        };
        let caption = self.caption(inside);
        let _ = writeln!(
            out,
            "<figure class=\"media {align}\">{shown}{caption}</figure>"
        );
    }

    fn table(&self, table: &tars_core::Table, mut inside: &[Block], class: &str, out: &mut String) {
        let mut rows = Vec::new();
        while !inside.is_empty() {
            let (_, cells, rest) = split_whole(inside);
            inside = rest;
            rows.push(cells);
        }
        let covered = covered_cells(&rows);
        let _ = writeln!(out, "<table{class}>");
        for (row, cells) in rows.iter().enumerate() {
            out.push_str("<tr>");
            for (column, cell) in cells.iter().enumerate() {
                if covered[row][column] {
                    continue;
                }
                let is_head =
                    (row == 0 && table.header_row) || (column == 0 && table.header_column);
                let tag = if is_head { "th" } else { "td" };
                let span = cell.span();
                let mut attributes = String::new();
                if span.columns > 1 {
                    let _ = write!(attributes, " colspan=\"{}\"", span.columns);
                }
                if span.rows > 1 {
                    let _ = write!(attributes, " rowspan=\"{}\"", span.rows);
                }
                if let Some(tint) = cell.tint {
                    let _ = write!(attributes, " class=\"block-color-{}\"", tint_name(tint));
                }
                let text = cell.text().map(|text| self.text(text)).unwrap_or_default();
                let _ = write!(out, "<{tag}{attributes}>{text}</{tag}>");
            }
            out.push_str("</tr>\n");
        }
        out.push_str("</table>\n");
    }

    fn contents(&self, class: &str, out: &mut String) {
        let _ = writeln!(out, "<nav{class}>");
        for block in &self.page.blocks {
            let level = match block.text_kind() {
                Some(TextKind::Heading(level) | TextKind::ToggleHeading { level, .. }) => level,
                _ => continue,
            };
            let text = block.text().map(RichText::to_text).unwrap_or_default();
            let _ = writeln!(
                out,
                "<div class=\"contents-{}\">{}</div>",
                level.number(),
                escaped(&text)
            );
        }
        out.push_str("</nav>\n");
    }
}
