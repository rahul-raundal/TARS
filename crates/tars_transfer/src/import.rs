//! Makes pages from files of other apps.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use jiff::{Timestamp, civil::Date};
use tars_core::{
    Block, Cover, CoverPicture, PageIcon, PageId, PageLink, Resolver, StoredFile, is_safe_link,
    read_html_page, read_markdown,
};
use tars_data::{CellFile, PropertyKind, PropertyType, RowValues, Schema, Value};

use crate::{
    Result, TransferError,
    book::{decoded, short_name},
    polish::{Finished, Polish, front_matter},
    source::{Source, SourceFile, path_key, text_of},
    word,
};

/// Text of this size already makes a very long page.
const LONGEST_TEXT: usize = 64 << 20;
/// What a page without a title is called in files.
const UNTITLED: [&str; 2] = ["New Note", "Untitled"];

/// What the user chose to import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    Files,
    Folder,
    Zip,
}

/// Everything that was read. Nothing of it is saved yet, except files.
#[derive(Debug, Clone, Default)]
pub struct Imported {
    /// Folders come before those inside them.
    pub folders: Vec<NewFolder>,
    /// Pages come before those inside them.
    pub pages: Vec<NewPage>,
    /// Files that could not be read.
    pub unread: Vec<String>,
    /// How many files no page shows, so they were left out.
    pub unused: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFolder {
    pub name: String,
    /// Its place in [`Imported::folders`].
    pub parent: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct NewPage {
    pub id: PageId,
    pub title: String,
    pub icon: Option<PageIcon>,
    pub cover: Option<Cover>,
    pub parent: Option<PageId>,
    /// Its place in [`Imported::folders`]. Pages in other pages have none.
    pub folder: Option<usize>,
    pub blocks: Vec<Block>,
    pub modified: Option<Timestamp>,
    pub kind: NewKind,
}

#[derive(Debug, Clone)]
pub enum NewKind {
    Text,
    Database(Box<Schema>),
    /// A row of the database that it is in.
    Row(RowValues),
}

/// Keeps a file with the notes. `None` if that failed.
pub type Keep<'a> = &'a dyn Fn(&str, &[u8]) -> Option<StoredFile>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextFile {
    Markdown,
    Html,
    Plain,
    Word,
}

impl TextFile {
    fn of(name: &str) -> Option<Self> {
        match extension(name).as_str() {
            "md" | "markdown" => Some(Self::Markdown),
            "html" | "htm" => Some(Self::Html),
            "txt" => Some(Self::Plain),
            "docx" => Some(Self::Word),
            _ => None,
        }
    }
}

fn extension(name: &str) -> String {
    let end = Path::new(name).extension();
    end.map(|end| end.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn is_table(name: &str) -> bool {
    matches!(extension(name).as_str(), "csv" | "tsv")
}

/// Whether a file with this name can be imported by itself.
pub fn is_importable(name: &str) -> bool {
    TextFile::of(name).is_some() || is_table(name)
}

/// One page or database, and the files that it is made from.
struct Item {
    id: PageId,
    /// Its folder, without a `/` at the end.
    folder: String,
    /// The file's name, without its extension and Notion's ID.
    name: String,
    notion_id: Option<String>,
    text: Option<(usize, TextFile)>,
    table: Option<usize>,
    parent: Option<usize>,
}

/// What a file says about its page.
#[derive(Default)]
struct Read {
    title: Option<String>,
    icon: Option<PageIcon>,
    cover: Option<Cover>,
    properties: Vec<(String, String)>,
    blocks: Vec<Block>,
}

struct Table {
    header: Vec<String>,
    rows: Vec<Vec<String>>,
}

/// Notion ends names of files with a space and 32 digits.
fn split_notion_id(stem: &str) -> (&str, Option<String>) {
    let start = stem
        .len()
        .checked_sub(32)
        .filter(|at| stem.is_char_boundary(*at));
    let Some((name, id)) = start.map(|at| stem.split_at(at)) else {
        return (stem, None);
    };
    let is_id = id.bytes().all(|byte| byte.is_ascii_hexdigit());
    if is_id && (name.is_empty() || name.ends_with([' ', '-'])) {
        (name.trim_end_matches([' ', '-']), Some(id.to_lowercase()))
    } else {
        (stem, None)
    }
}

fn split_path(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn stem_of(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

/// Finds what addresses in a file lead to.
pub(crate) struct Links<'a> {
    source: &'a Source,
    keep: Keep<'a>,
    /// The page that each file belongs to.
    pages: HashMap<usize, PageId>,
    by_notion_id: HashMap<String, PageId>,
    by_name: HashMap<String, Vec<usize>>,
    kept: RefCell<HashMap<usize, Option<StoredFile>>>,
    /// The folder of the file that is read now.
    folder: RefCell<String>,
    pictures: Cell<usize>,
}

/// A path from the start of the source. `None` if it leads out of it.
fn full_path(folder: &str, address: &str) -> Option<String> {
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    if address.starts_with('/') {
        parts.clear();
    }
    for part in address.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn has_scheme(address: &str) -> bool {
    address.contains("://") || address.starts_with("mailto:") || address.starts_with("data:")
}

impl<'a> Links<'a> {
    fn new(source: &'a Source, keep: Keep<'a>, items: &[Item]) -> Self {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, file) in source.files.iter().enumerate() {
            by_name
                .entry(path_key(file.name()))
                .or_default()
                .push(index);
        }
        let by_notion_id = items
            .iter()
            .filter_map(|item| Some((item.notion_id.clone()?, item.id)))
            .collect();
        Self {
            source,
            keep,
            pages: HashMap::new(),
            by_notion_id,
            by_name,
            kept: RefCell::default(),
            folder: RefCell::default(),
            pictures: Cell::new(0),
        }
    }

    fn is_from(&self, folder: &str) {
        folder.clone_into(&mut self.folder.borrow_mut());
    }

    fn find(&self, address: &str) -> Option<usize> {
        if address.is_empty() || has_scheme(address) {
            return None;
        }
        let address = address.split(['#', '?']).next().unwrap_or_default();
        let address = decoded(address).replace('\\', "/");
        self.source
            .find(&full_path(&self.folder.borrow(), &address)?)
    }

    /// Finds a file as Obsidian does: by its path or only by its name, where
    /// `.md` can be left out.
    pub(crate) fn find_named(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        let folder = self.folder.borrow().clone();
        for end in ["", ".md"] {
            let name = format!("{name}{end}");
            let nearby = full_path(&folder, &name).and_then(|path| self.source.find(&path));
            if nearby.is_some() {
                return nearby;
            }
            let (_, last) = split_path(&name);
            let wanted = path_key(&name);
            let all = self.by_name.get(&path_key(last)).into_iter().flatten();
            let is_wanted = |index: &&usize| {
                let path = path_key(&self.source.files[**index].path);
                path.strip_suffix(&*wanted)
                    .is_some_and(|before| before.is_empty() || before.ends_with('/'))
            };
            if let Some(found) =
                all.copied()
                    .filter(|index| is_wanted(&index))
                    .min_by_key(|index| {
                        // The shortest path wins.
                        self.source.files[*index].path.len()
                    })
            {
                return Some(found);
            }
        }
        None
    }

    pub(crate) fn page_of(&self, file: usize) -> Option<PageId> {
        self.pages.get(&file).copied()
    }

    pub(crate) fn keep_file(&self, file: usize) -> Option<StoredFile> {
        if let Some(kept) = self.kept.borrow().get(&file) {
            return kept.clone();
        }
        let name = self.source.files[file].name();
        let bytes = self.source.read(file).ok();
        let kept = bytes.and_then(|bytes| (self.keep)(name, &bytes));
        self.kept.borrow_mut().insert(file, kept.clone());
        kept
    }

    /// A picture that is written into the file itself.
    fn keep_data(&self, address: &str) -> Option<StoredFile> {
        let (kind, data) = address.strip_prefix("data:")?.split_once(',')?;
        let kind = kind.strip_suffix(";base64")?;
        let end = match kind {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/svg+xml" => "svg",
            _ => return None,
        };
        let data: String = data.chars().filter(|char| !char.is_whitespace()).collect();
        let bytes = STANDARD.decode(data).ok()?;
        (self.keep)(&self.picture_name(end), &bytes)
    }

    pub(crate) fn picture_name(&self, end: &str) -> String {
        self.pictures.set(self.pictures.get() + 1);
        format!("Picture {}.{end}", self.pictures.get())
    }

    pub(crate) fn keep_bytes(&self, name: &str, bytes: &[u8]) -> Option<StoredFile> {
        (self.keep)(name, bytes)
    }
}

impl Resolver for Links<'_> {
    fn file(&self, address: &str) -> Option<StoredFile> {
        if address.starts_with("data:") {
            return self.keep_data(address);
        }
        let file = self.find(address).or_else(|| {
            let is_relative = !has_scheme(address);
            is_relative.then(|| self.find_named(&decoded(address)))?
        })?;
        // A page is never a picture.
        let is_page = TextFile::of(self.source.files[file].name()) == Some(TextFile::Markdown);
        if is_page { None } else { self.keep_file(file) }
    }

    fn link(&self, address: &str) -> Option<Arc<str>> {
        if has_scheme(address) {
            let path = address.split(['?', '#']).next().unwrap_or_default();
            if path.contains("notion.") {
                let (_, last) = split_path(path);
                let page = split_notion_id(last)
                    .1
                    .and_then(|id| self.by_notion_id.get(&id));
                if let Some(page) = page {
                    return Some(PageLink::page(*page).to_string().into());
                }
            }
            return is_safe_link(address).then(|| address.into());
        }
        let page = self.page_of(self.find(address)?)?;
        Some(PageLink::page(page).to_string().into())
    }
}

/// Reads a CSV file. The first line has the names of the columns.
pub fn read_table(bytes: &[u8]) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let table = Table::read(bytes)?;
    Ok((table.header, table.rows))
}

impl Table {
    fn read(bytes: &[u8]) -> Result<Self> {
        let text = text_of(bytes);
        let first = text.lines().next().unwrap_or_default();
        // Excel uses what the country of the user uses.
        let count = |sign: char| first.matches(sign).count();
        let delimiter = [',', ';', '\t']
            .into_iter()
            .max_by_key(|sign| (count(*sign), *sign == ','))
            .unwrap_or(',');
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .delimiter(delimiter as u8)
            .from_reader(text.as_bytes());
        let mut lines = Vec::new();
        for line in reader.records() {
            let line: Vec<_> = line?.iter().map(str::to_owned).collect();
            if line.iter().any(|cell| !cell.trim().is_empty()) {
                lines.push(line);
            }
        }
        if lines.is_empty() {
            return Err(TransferError::Nothing);
        }
        let mut header = lines.remove(0);
        // Some rows can be longer than the names.
        let columns = lines.iter().map(Vec::len).max().unwrap_or_default();
        header.resize(header.len().max(columns), String::new());
        Ok(Self {
            header,
            rows: lines,
        })
    }

    /// A database that was exported as a table in a web page: the first cell of
    /// every row leads to the row's page.
    fn from_blocks(blocks: &[Block], is_inside: impl Fn(PageId) -> bool) -> Option<Self> {
        let first = blocks.iter().position(
            |block| matches!(&block.kind, tars_core::BlockKind::Table(table) if table.header_row),
        )?;
        let mut lines: Vec<Vec<&Block>> = Vec::new();
        for block in blocks[first + 1..]
            .iter()
            .take_while(|block| block.depth > 0)
        {
            if block.depth == 1 {
                lines.push(Vec::new());
            } else {
                lines.last_mut()?.push(block);
            }
        }
        let leads_inside = |line: &Vec<&Block>| {
            let text = line.first().and_then(|cell| cell.text());
            let link = text.and_then(|text| text.link_at(0));
            let link = link.and_then(|(_, link)| link.parse::<PageLink>().ok());
            link.is_some_and(|link| is_inside(link.page))
        };
        let rows = lines.get(1..).filter(|rows| !rows.is_empty())?;
        if !rows.iter().all(leads_inside) {
            return None;
        }
        let texts = |line: &Vec<&Block>| {
            let text = |cell: &&Block| cell.text().map(|text| text.to_text().into_owned());
            line.iter()
                .map(|cell| text(cell).unwrap_or_default())
                .collect()
        };
        Some(Self {
            header: texts(&lines[0]),
            rows: rows.iter().map(texts).collect(),
        })
    }
}

/// Imports files, a folder or a ZIP file. `keep` stores the pictures and files
/// that pages use.
pub fn import(
    kind: ImportKind,
    paths: &[PathBuf],
    today: Date,
    keep: Keep<'_>,
) -> Result<Imported> {
    let first = paths.first().ok_or(TransferError::Nothing)?;
    let (source, name) = match kind {
        ImportKind::Files => (Source::files(paths)?, None),
        ImportKind::Folder => (Source::folder(first)?, first.file_name()),
        ImportKind::Zip => (Source::zip(first)?, first.file_stem()),
    };
    let name = name.map(|name| name.to_string_lossy().into_owned());
    Importer::new(&source, keep, today).run(name)
}

struct Importer<'a> {
    source: &'a Source,
    today: Date,
    items: Vec<Item>,
    links: Links<'a>,
    unread: Vec<String>,
}

/// Groups files into pages and databases.
fn find_items(source: &Source) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    let mut tables: HashMap<String, usize> = HashMap::new();
    let mut sheets: Vec<(usize, &str, &str)> = Vec::new();
    let new_item = |folder: &str, stem: &str| {
        let (name, notion_id) = split_notion_id(stem);
        Item {
            id: PageId::new(),
            folder: folder.to_owned(),
            name: name.to_owned(),
            notion_id,
            text: None,
            table: None,
            parent: None,
        }
    };
    for (index, file) in source.files.iter().enumerate() {
        let (folder, name) = split_path(&file.path);
        let stem = stem_of(name);
        if let Some(kind) = TextFile::of(name) {
            if kind == TextFile::Html {
                tables.insert(path_key(&format!("{folder}/{stem}")), items.len());
            }
            items.push(Item {
                text: Some((index, kind)),
                ..new_item(folder, stem)
            });
        } else if is_table(name) {
            sheets.push((index, folder, stem));
        }
    }
    // Notion writes a table twice: with all rows, and with those of a view.
    sheets.sort_by_key(|(_, _, stem)| !stem.ends_with("_all"));
    for (index, folder, stem) in sheets {
        let stem = stem.strip_suffix("_all").unwrap_or(stem);
        let key = path_key(&format!("{folder}/{stem}"));
        let item = *tables.entry(key).or_insert_with(|| {
            items.push(new_item(folder, stem));
            items.len() - 1
        });
        items[item].table.get_or_insert(index);
    }
    items
}

impl<'a> Importer<'a> {
    fn new(source: &'a Source, keep: Keep<'a>, today: Date) -> Self {
        let mut items = find_items(source);
        find_parents(&mut items);
        // Those outside come first, as rows need to know about their database.
        let depth = |item: &Item| {
            item.folder
                .split('/')
                .filter(|part| !part.is_empty())
                .count()
        };
        let mut order: Vec<_> = (0..items.len()).collect();
        order.sort_by_key(|index| depth(&items[*index]));
        let mut new_place = vec![0; items.len()];
        for (new, old) in order.iter().enumerate() {
            new_place[*old] = new;
        }
        let mut old: Vec<_> = items.into_iter().map(Some).collect();
        let mut items: Vec<_> = order
            .iter()
            .filter_map(|index| old[*index].take())
            .collect();
        for item in &mut items {
            item.parent = item.parent.map(|parent| new_place[parent]);
        }
        let mut links = Links::new(source, keep, &items);
        for item in &items {
            let files = item
                .text
                .map(|(file, _)| file)
                .into_iter()
                .chain(item.table);
            links.pages.extend(files.map(|file| (file, item.id)));
        }
        // Both tables of one database lead to it.
        for (index, file) in source.files.iter().enumerate() {
            if is_table(file.name()) && !links.pages.contains_key(&index) {
                let (folder, name) = split_path(&file.path);
                let all = format!("{folder}/{}_all.{}", stem_of(name), extension(name));
                let all = source.find(all.trim_start_matches('/'));
                if let Some(page) = all.and_then(|all| links.pages.get(&all).copied()) {
                    links.pages.insert(index, page);
                }
            }
        }
        Self {
            source,
            today,
            items,
            links,
            unread: Vec::new(),
        }
    }

    fn read_text(&mut self, item: usize, columns: Option<&[String]>) -> Option<Read> {
        let (file, kind) = self.items[item].text?;
        let bytes = match self.source.read(file) {
            Ok(bytes) if bytes.len() <= LONGEST_TEXT || kind == TextFile::Word => bytes,
            _ => {
                self.unread.push(self.source.files[file].path.clone());
                return None;
            }
        };
        self.links.is_from(&self.items[item].folder);
        let read = match kind {
            TextFile::Markdown => self.read_markdown(item, &text_of(&bytes), columns),
            TextFile::Html => self.read_html(&text_of(&bytes)),
            TextFile::Plain => Read {
                blocks: text_of(&bytes)
                    .trim_end()
                    .split('\n')
                    .map(Block::paragraph)
                    .collect(),
                ..Read::default()
            },
            TextFile::Word => match word::read(&bytes, &self.links) {
                Ok(document) => Read {
                    title: document.title,
                    blocks: document.blocks,
                    ..Read::default()
                },
                Err(_) => {
                    self.unread.push(self.source.files[file].path.clone());
                    return None;
                }
            },
        };
        Some(read)
    }

    fn read_html(&self, text: &str) -> Read {
        let page = read_html_page(text, &self.links);
        let picture = |address: &str| Some(self.links.file(address)?.hash);
        let own_icon = page.icon.map(|icon| PageIcon::Emoji(icon.into()));
        let icon = page.icon_picture.and_then(|icon| picture(&icon));
        Read {
            title: page.title,
            icon: own_icon.or(icon.map(PageIcon::Image)),
            cover: page.cover.and_then(|(address, position)| {
                Some(Cover {
                    picture: CoverPicture::Image(picture(&address)?),
                    position,
                })
            }),
            properties: page.properties,
            blocks: page.blocks,
        }
    }

    /// `columns` are the names of the properties, if it is a row.
    fn read_markdown(&self, item: usize, text: &str, columns: Option<&[String]>) -> Read {
        let item = &self.items[item];
        let (front, text) = front_matter(text);
        let mut read = Read::default();
        let mut rest = text.trim_start_matches('\n');
        let heading = rest
            .strip_prefix("# ")
            .map(|rest| rest.split_once('\n').unwrap_or((rest, "")));
        if let Some((heading, after)) = heading {
            let title = tars_core::read_markdown_line(heading, &self.links);
            let title = title.to_text().trim().to_owned();
            let is_title =
                columns.is_some() || item.notion_id.is_some() || is_name_of(&item.name, &title);
            if is_title {
                read.title = Some(title);
                rest = after;
            }
        }
        if let Some(columns) = columns {
            rest = rest.trim_start_matches('\n');
            while let Some((name, value, after)) = property_line(rest, columns) {
                read.properties.push((name.to_owned(), value.to_owned()));
                rest = after;
            }
        }
        // A line at the start would be read as the edge of front matter.
        read.blocks = read_markdown(&format!("\n{rest}"), &self.links).blocks;
        if let Some(front) = front {
            front.apply(&mut read.title, &mut read.blocks);
        }
        read
    }

    fn run(mut self, name: Option<String>) -> Result<Imported> {
        let mut reads: Vec<Option<Read>> = (0..self.items.len()).map(|_| None).collect();
        let mut tables: HashMap<usize, Table> = HashMap::new();
        // Pages are read first, as they tell which other files are shown in one.
        let is_page = |item: &Item| match item.text {
            Some((_, kind)) => matches!(kind, TextFile::Markdown | TextFile::Html),
            None => false,
        };
        for index in 0..self.items.len() {
            if let Some(table) = self.items[index].table {
                match self
                    .source
                    .read(table)
                    .and_then(|bytes| Table::read(&bytes))
                {
                    Ok(table) => {
                        tables.insert(index, table);
                    }
                    // An empty table is an empty database.
                    Err(TransferError::Nothing) => {
                        let header = vec!["Name".to_owned()];
                        tables.insert(
                            index,
                            Table {
                                header,
                                rows: Vec::new(),
                            },
                        );
                    }
                    Err(_) => self.unread.push(self.source.files[table].path.clone()),
                }
            }
            if is_page(&self.items[index]) {
                let parent = self.items[index].parent;
                let columns = parent.and_then(|parent| tables.get(&parent));
                let columns = columns.map(|table| table.header.clone());
                reads[index] = self.read_text(index, columns.as_deref());
                if !tables.contains_key(&index)
                    && let Some(read) = &reads[index]
                {
                    let is_inside = |page| {
                        let mut others = self.items.iter();
                        others.any(|other| other.id == page && other.parent == Some(index))
                    };
                    if let Some(table) = Table::from_blocks(&read.blocks, is_inside) {
                        tables.insert(index, table);
                    }
                }
            }
        }
        // A file that a page shows is not a page itself.
        let mut is_left_out = vec![false; self.items.len()];
        for index in 0..self.items.len() {
            let item = &self.items[index];
            if is_page(item) {
                continue;
            }
            let file = item.text.map(|(file, _)| file).or(item.table);
            let is_shown = |file| self.links.kept.borrow().contains_key(&file);
            if file.is_some_and(is_shown) {
                is_left_out[index] = true;
                tables.remove(&index);
            } else if item.text.is_some() {
                reads[index] = self.read_text(index, None);
            }
        }
        self.assemble(reads, tables, &is_left_out, name)
    }

    fn assemble(
        mut self,
        mut reads: Vec<Option<Read>>,
        tables: HashMap<usize, Table>,
        is_left_out: &[bool],
        name: Option<String>,
    ) -> Result<Imported> {
        let count = self.items.len();
        let has_page = |index: usize| {
            !is_left_out[index] && (reads[index].is_some() || tables.contains_key(&index))
        };
        let is_there: Vec<_> = (0..count).map(has_page).collect();
        let mut titles: Vec<String> = (0..count)
            .map(|index| {
                let read = reads[index].as_ref().and_then(|read| read.title.clone());
                let title = read.unwrap_or_else(|| self.items[index].name.clone());
                if UNTITLED.contains(&&*title) {
                    String::new()
                } else {
                    title
                }
            })
            .collect();
        let mut kinds: Vec<NewKind> = vec![NewKind::Text; count];
        let mut added = Vec::new();
        for index in 0..count {
            let Some(table) = tables.get(&index).filter(|_| is_there[index]) else {
                continue;
            };
            self.links.is_from(&self.items[index].folder);
            let pages: Vec<_> = (0..count)
                .filter(|row| is_there[*row] && self.items[*row].parent == Some(index))
                .filter(|row| !tables.contains_key(row))
                .collect();
            let rows = self.rows(table, &pages, &mut titles, &reads);
            let (schema, rows) = rows;
            kinds[index] = NewKind::Database(Box::new(schema));
            for (row, values) in rows {
                match row {
                    RowPage::Item(row) => kinds[row] = NewKind::Row(values),
                    RowPage::New(title) => added.push((index, title, values)),
                }
            }
        }

        let mut out = Imported::default();
        let top = name.map(|name| {
            out.folders.push(NewFolder { name, parent: None });
            0
        });
        let mut folders: HashMap<String, usize> = HashMap::new();
        let mut inside: HashMap<usize, Vec<usize>> = HashMap::new();
        for index in (0..count).filter(|index| is_there[*index]) {
            if let Some(parent) = self.items[index].parent {
                inside.entry(parent).or_default().push(index);
            }
        }
        let shown: HashMap<PageId, String> = (0..count)
            .filter(|index| is_there[*index])
            .map(|index| (self.items[index].id, titles[index].clone()))
            .collect();
        for index in (0..count).filter(|index| is_there[*index]) {
            let item = &self.items[index];
            let read = reads[index].take().unwrap_or_default();
            let is_database = matches!(kinds[index], NewKind::Database(_));
            let own: Vec<_> = inside
                .get(&index)
                .into_iter()
                .flatten()
                .filter(|_| !is_database)
                .map(|child| self.items[*child].id)
                .collect();
            self.links.is_from(&item.folder);
            let kind = item.text.map(|(_, kind)| kind);
            let polish = Polish {
                links: &self.links,
                titles: &shown,
                own: &own,
                finds_words: matches!(kind, Some(TextFile::Markdown | TextFile::Html)),
                today: self.today,
            };
            let Finished { blocks } = if is_database {
                Finished::default()
            } else {
                polish.run(read.blocks)
            };
            let parent = item.parent.filter(|parent| is_there[*parent]);
            let folder = match parent {
                Some(_) => None,
                None => self.folder(&item.folder, top, &mut folders, &mut out.folders),
            };
            let file = item.text.map(|(file, _)| file).or(item.table);
            out.pages.push(NewPage {
                id: item.id,
                title: titles[index].clone(),
                icon: read.icon,
                cover: read.cover,
                parent: parent.map(|parent| self.items[parent].id),
                folder,
                blocks,
                modified: file.and_then(|file| self.source.files[file].modified),
                kind: std::mem::replace(&mut kinds[index], NewKind::Text),
            });
        }
        for (database, title, values) in added {
            out.pages.push(NewPage {
                id: PageId::new(),
                title,
                icon: None,
                cover: None,
                parent: Some(self.items[database].id),
                folder: None,
                blocks: Vec::new(),
                modified: None,
                kind: NewKind::Row(values),
            });
        }
        if out.pages.is_empty() {
            return Err(TransferError::Nothing);
        }
        let kept = self.links.kept.borrow();
        let is_unused = |(index, _): &(usize, &SourceFile)| {
            !kept.contains_key(index) && !self.links.pages.contains_key(index)
        };
        out.unused = self
            .source
            .files
            .iter()
            .enumerate()
            .filter(is_unused)
            .count();
        for (file, kept) in kept.iter() {
            if kept.is_none() {
                self.unread.push(self.source.files[*file].path.clone());
            }
        }
        out.unread = self.unread;
        Ok(out)
    }

    /// The folder for pages in a folder of the source, and those around it.
    fn folder(
        &self,
        path: &str,
        top: Option<usize>,
        known: &mut HashMap<String, usize>,
        out: &mut Vec<NewFolder>,
    ) -> Option<usize> {
        let mut parent = top;
        let mut so_far = String::new();
        for part in path.split('/').filter(|part| !part.is_empty()) {
            so_far.push_str(part);
            so_far.push('/');
            let new = out.len();
            let folder = *known.entry(so_far.clone()).or_insert(new);
            if folder == new {
                out.push(NewFolder {
                    name: split_notion_id(part).0.to_owned(),
                    parent,
                });
            }
            parent = Some(folder);
        }
        parent
    }

    /// Reads the rows of a database and finds their pages.
    fn rows(
        &self,
        table: &Table,
        pages: &[usize],
        titles: &mut [String],
        reads: &[Option<Read>],
    ) -> (Schema, Vec<(RowPage, RowValues)>) {
        let mut lines: Vec<Vec<String>> = table.rows.clone();
        for line in &mut lines {
            line.resize(table.header.len(), String::new());
            for cell in line.iter_mut().skip(1) {
                *cell = self.without_paths(cell);
            }
        }
        let is_same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        let mut free: HashSet<usize> = pages.iter().copied().collect();
        let mut row_pages = Vec::with_capacity(lines.len());
        for line in &mut lines {
            if UNTITLED.contains(&&*line[0]) {
                line[0].clear();
            }
            let properties = |page: usize| {
                let read = reads[page].iter().flat_map(|read| &read.properties);
                read.filter(|(name, value)| {
                    let mut cells = table.header.iter().zip(line.iter());
                    cells.any(|(column, cell)| is_same(column, name) && is_same(cell, value))
                })
                .count()
            };
            // Several rows can have the same title. Their values tell them apart.
            let found = pages
                .iter()
                .copied()
                .filter(|page| free.contains(page) && is_same(&titles[*page], &line[0]))
                .max_by_key(|page| (properties(*page), std::cmp::Reverse(*page)));
            row_pages.push(match found {
                Some(page) => {
                    free.remove(&page);
                    RowPage::Item(page)
                }
                None => RowPage::New(line[0].trim().replace('\n', " ")),
            });
        }
        // Pages that the table doesn't have, such as when it was of one view.
        for page in pages.iter().copied().filter(|page| free.contains(page)) {
            let properties = reads[page].as_ref().map(|read| &read.properties[..]);
            let properties = properties.unwrap_or_default();
            let cells = table.header.iter().enumerate().map(|(column, name)| {
                if column == 0 {
                    return titles[page].clone();
                }
                let value = properties.iter().find(|(other, _)| is_same(other, name));
                value
                    .map(|(_, value)| self.without_paths(value))
                    .unwrap_or_default()
            });
            lines.push(cells.collect());
            row_pages.push(RowPage::Item(page));
        }

        let files: Vec<_> = (0..table.header.len())
            .map(|column| self.file_cells(column, &lines))
            .collect();
        let (mut schema, mut columns) = Schema::for_table(&table.header, &lines, self.today);
        let mut file_columns = Vec::new();
        for (column, files) in columns.iter_mut().zip(files) {
            let property = column.and_then(|id| schema.property_mut(id));
            if let (Some(property), Some(files)) = (property, files) {
                property.kind = PropertyKind::new(PropertyType::Files);
                file_columns.push((property.id, files));
                *column = None;
            }
        }
        // Pages with these names can't be told apart, so relations stay text.
        let rows = schema.read_rows(&columns, &lines, self.today, &|_, _| None);
        let mut out = Vec::with_capacity(rows.len());
        for (index, (mut row, page)) in rows.into_iter().zip(row_pages).enumerate() {
            for (property, files) in &mut file_columns {
                let files = std::mem::take(&mut files[index]);
                if !files.is_empty() {
                    row.cells.insert(*property, Value::Files(files));
                }
            }
            if let RowPage::Item(page) = page {
                titles[page] = row.title.to_string();
            }
            let values = RowValues {
                number: index as u64 + 1,
                is_template: false,
                position: index as f64 + 1.,
                cells: row.cells,
            };
            out.push((page, values));
        }
        (schema, out)
    }

    /// The files in a column, if every cell has addresses of files.
    fn file_cells(&self, column: usize, lines: &[Vec<String>]) -> Option<Vec<Vec<CellFile>>> {
        let mut has_any = false;
        let read = |text: &str| {
            if let Some(file) = self.links.find(text).filter(|_| !has_scheme(text)) {
                return Some(file);
            }
            None
        };
        // Nothing is kept until it is sure that all of them are files.
        for line in lines {
            for part in line[column]
                .split(", ")
                .filter(|part| !part.trim().is_empty())
            {
                if read(part.trim()).is_some() {
                    has_any = true;
                } else if !(is_safe_link(part.trim()) && !part.trim().contains(' ')) {
                    return None;
                }
            }
        }
        if !has_any || column == 0 {
            return None;
        }
        let cells = lines.iter().map(|line| {
            let parts = line[column].split(", ").map(str::trim);
            parts
                .filter(|part| !part.is_empty())
                .filter_map(|part| match read(part) {
                    Some(file) => self.links.keep_file(file).map(CellFile::Stored),
                    None => Some(CellFile::Link(part.into())),
                })
                .collect()
        });
        Some(cells.collect())
    }

    /// Notion writes a relation as `Title (path of the page)`.
    fn without_paths(&self, cell: &str) -> String {
        let mut out = String::with_capacity(cell.len());
        let mut rest = cell;
        while let Some(start) = rest.find(" (") {
            let after = &rest[start + 2..];
            let end = after.find(')').filter(|end| {
                let path = &after[..*end];
                matches!(extension(path).as_str(), "md" | "html" | "csv")
            });
            match end {
                Some(end) => {
                    out.push_str(&rest[..start]);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push_str(&rest[..start + 2]);
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }
}

enum RowPage {
    Item(usize),
    New(String),
}

/// Finds the page that each folder belongs to.
fn find_parents(items: &mut [Item]) {
    let mut owners: HashMap<String, usize> = HashMap::new();
    for with_id in [true, false] {
        for (index, item) in items.iter().enumerate() {
            let name = match (&item.notion_id, with_id) {
                (Some(id), true) => format!("{} {id}", item.name),
                _ => item.name.clone(),
            };
            // Names in different folders are apart, so the folder is kept.
            let key = path_key(&format!("{}/{name}", item.folder));
            owners.entry(key).or_insert(index);
        }
    }
    let parents: Vec<_> = items
        .iter()
        .map(|item| {
            if item.folder.is_empty() {
                return None;
            }
            let (outer, _) = split_path(&item.folder);
            let whole = if outer.is_empty() {
                format!("/{}", item.folder)
            } else {
                item.folder.clone()
            };
            owners.get(&path_key(&whole)).copied()
        })
        .collect();
    for (item, parent) in items.iter_mut().zip(parents) {
        item.parent = parent;
    }
}

/// Whether a file with this name can be of a page with this title.
fn is_name_of(name: &str, title: &str) -> bool {
    let wanted = short_name(title).to_lowercase();
    let name = name.to_lowercase();
    // Names that were taken get a number.
    let without_number = name
        .rsplit_once(' ')
        .filter(|(_, number)| number.bytes().all(|byte| byte.is_ascii_digit()))
        .map(|(name, _)| name.to_owned());
    name == wanted || without_number.is_some_and(|name| name == wanted)
}

/// A line such as `Due: 3 May 2026`, if there is a property with that name.
fn property_line<'a>(text: &'a str, columns: &[String]) -> Option<(&'a str, &'a str, &'a str)> {
    let (line, after) = text.split_once('\n').unwrap_or((text, ""));
    let name = columns
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .filter(|name| {
            line.strip_prefix(name)
                .is_some_and(|rest| rest.starts_with(": ") || rest == ":")
        })
        // One name can be the start of another.
        .max_by_key(|name| name.len())?;
    Some((&line[..name.len()], line[name.len() + 1..].trim(), after))
}
