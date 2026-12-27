//! The pages of an export, and where each one goes.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    sync::Arc,
};

use tars_core::{
    Block, BlockKind, CoverPicture, FileHash, NoteSummary, PageIcon, PageId, StoredFile,
    safe_file_name,
};
use tars_data::CellFile;

use crate::NewFolder;

/// Longer names make paths that some apps can't open.
const LONGEST_NAME: usize = 60;

/// One page to export.
#[derive(Debug, Clone)]
pub struct ExportPage {
    pub note: NoteSummary,
    /// Its place in [`Book::folders`]. Pages in other pages need none.
    pub folder: Option<usize>,
    pub blocks: Vec<Block>,
    pub comments: usize,
    /// The rows, if it is a database.
    pub sheet: Option<Sheet>,
}

/// The rows of a database, as they are shown.
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    /// The names of the properties. The first one is the title.
    pub columns: Vec<Arc<str>>,
    pub rows: Vec<SheetRow>,
}

#[derive(Debug, Clone)]
pub struct SheetRow {
    pub page: PageId,
    pub title: Arc<str>,
    /// The cells after the title.
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone)]
pub enum Cell {
    Text(String),
    Files(Vec<CellFile>),
}

/// Pages that are exported together. Every page comes after the one that it is
/// in, so the first one is what the user chose.
#[derive(Debug, Clone, Default)]
pub struct Book {
    pub pages: Vec<ExportPage>,
    /// Folders come before those inside them.
    pub folders: Vec<NewFolder>,
}

/// Where everything goes. Paths use `/` and start at the folder of the export.
#[derive(Debug, Default)]
pub(crate) struct Places {
    pages: HashMap<PageId, PagePlace>,
    files: HashMap<(PageId, FileHash), String>,
}

#[derive(Debug)]
struct PagePlace {
    path: String,
    title: Arc<str>,
    /// Where a row's values are: its database and its place there.
    row: Option<(PageId, usize)>,
}

impl ExportPage {
    pub(crate) fn title(&self) -> &str {
        self.note.display_title()
    }

    /// The files that this page shows.
    fn files(&self) -> Vec<&StoredFile> {
        let mut files: Vec<_> = self
            .blocks
            .iter()
            .filter_map(|block| match &block.kind {
                BlockKind::Media(media) => media.file.as_ref(),
                _ => None,
            })
            .collect();
        let cells = self.sheet.iter().flat_map(|sheet| &sheet.rows);
        for cell in cells.flat_map(|row| &row.cells) {
            if let Cell::Files(all) = cell {
                files.extend(all.iter().filter_map(|file| match file {
                    CellFile::Stored(file) => Some(file),
                    CellFile::Link(_) => None,
                }));
            }
        }
        files
    }
}

/// Finds names that no other file in the same folder has.
#[derive(Default)]
struct Names(HashSet<String>);

impl Names {
    fn free(&mut self, folder: &str, name: &str, end: &str) -> String {
        for number in 1_usize.. {
            let path = match number {
                1 => format!("{folder}{name}{end}"),
                _ => format!("{folder}{name} {number}{end}"),
            };
            // Windows does not tell capital letters apart. A page and the folder
            // of another one would mix up the pages inside.
            let key = path.strip_suffix(end).unwrap_or(&path).to_lowercase();
            if self.0.insert(key) {
                return path;
            }
        }
        unreachable!("some number is free")
    }
}

pub(crate) fn short_name(title: &str) -> String {
    let name = safe_file_name(title);
    let short: String = name.chars().take(LONGEST_NAME).collect();
    let short = short.trim_end_matches([' ', '.']);
    if short.is_empty() {
        "Untitled".into()
    } else {
        short.to_owned()
    }
}

impl Places {
    /// `page_end` is such as `.md`, and `sheet_end` is for databases.
    pub(crate) fn new(book: &Book, page_end: &str, sheet_end: &str) -> Self {
        let mut places = Self::default();
        let mut names = Names::default();
        let mut file_names = HashSet::new();
        let mut folders: Vec<String> = Vec::with_capacity(book.folders.len());
        for folder in &book.folders {
            let parent = folder.parent.and_then(|parent| folders.get(parent));
            let parent = parent.map_or("", String::as_str);
            let path = names.free(parent, &short_name(&folder.name), "");
            folders.push(format!("{path}/"));
        }
        for page in &book.pages {
            let parent = page.note.parent.and_then(|parent| places.folder_of(parent));
            let folder = page.folder.and_then(|folder| folders.get(folder).cloned());
            let folder = parent.or(folder).unwrap_or_default();
            let end = if page.sheet.is_some() {
                sheet_end
            } else {
                page_end
            };
            let path = names.free(&folder, &short_name(page.title()), end);
            let place = PagePlace {
                path,
                title: page.title().into(),
                row: None,
            };
            places.pages.insert(page.note.id, place);
        }
        for page in &book.pages {
            let rows = page.sheet.iter().flat_map(|sheet| &sheet.rows);
            for (index, row) in rows.enumerate() {
                if let Some(place) = places.pages.get_mut(&row.page) {
                    place.row = Some((page.note.id, index));
                }
            }
        }
        let pages: HashSet<_> = places
            .pages
            .values()
            .map(|page| page.path.to_lowercase())
            .collect();
        for page in &book.pages {
            let id = page.note.id;
            let folder = places.folder_of(id).unwrap_or_default();
            let cover = page
                .note
                .cover
                .as_ref()
                .and_then(|cover| match &cover.picture {
                    CoverPicture::Image(hash) => Some((hash, "cover.png")),
                    CoverPicture::Gradient(_) => None,
                });
            let icon = page.note.icon.as_ref().and_then(|icon| match icon {
                PageIcon::Image(hash) => Some((hash, "icon.png")),
                PageIcon::Emoji(_) | PageIcon::Symbol { .. } => None,
            });
            let files = page.files();
            let named = files.iter().map(|file| (&file.hash, &*file.name));
            for (hash, name) in named.chain(cover).chain(icon) {
                let key = (id, hash.clone());
                if places.files.contains_key(&key) {
                    continue;
                }
                let name = safe_file_name(name);
                let (stem, end) = match name.rfind('.') {
                    Some(dot) if dot > 0 => name.split_at(dot),
                    _ => (&*name, ""),
                };
                let stem: String = stem.chars().take(LONGEST_NAME).collect();
                let mut path = format!("{folder}{stem}{end}");
                let mut number = 2;
                // Databases have a second file with the same name.
                let is_page = |path: &str| {
                    let table = path.strip_suffix(".csv");
                    let table = table.map(|stem| format!("{stem}{sheet_end}").to_lowercase());
                    pages.contains(&path.to_lowercase())
                        || table.is_some_and(|table| pages.contains(&table))
                };
                while is_page(&path) || !file_names.insert(path.to_lowercase()) {
                    path = format!("{folder}{stem} {number}{end}");
                    number += 1;
                }
                places.files.insert(key, path);
            }
        }
        places
    }

    /// The folder of the pages and files inside a page, with a `/` at the end.
    fn folder_of(&self, page: PageId) -> Option<String> {
        let path = &self.pages.get(&page)?.path;
        let end = path.rfind('.').unwrap_or(path.len());
        Some(format!("{}/", &path[..end]))
    }

    pub(crate) fn page(&self, page: PageId) -> Option<&str> {
        Some(&self.pages.get(&page)?.path)
    }

    pub(crate) fn title(&self, page: PageId) -> Option<&Arc<str>> {
        Some(&self.pages.get(&page)?.title)
    }

    pub(crate) fn row(&self, page: PageId) -> Option<(PageId, usize)> {
        self.pages.get(&page)?.row
    }

    pub(crate) fn files(&self) -> impl Iterator<Item = (&FileHash, &str)> {
        self.files.iter().map(|((_, hash), path)| (hash, &**path))
    }

    /// The address of a page in a file of another one.
    pub(crate) fn link(&self, from: PageId, to: PageId) -> Option<String> {
        Some(relative(self.page(from)?, self.page(to)?))
    }

    pub(crate) fn file_link(&self, page: PageId, hash: &FileHash) -> Option<String> {
        let path = self.files.get(&(page, hash.clone()))?;
        Some(relative(self.page(page)?, path))
    }
}

/// The address of one path as seen from the file at another one.
fn relative(from: &str, to: &str) -> String {
    let from: Vec<_> = from.split('/').collect();
    let to: Vec<_> = to.split('/').collect();
    let from = &from[..from.len() - 1];
    let same = from
        .iter()
        .zip(&to[..to.len() - 1])
        .take_while(|(a, b)| a == b)
        .count();
    let mut out = "../".repeat(from.len() - same);
    out.push_str(&encoded(&to[same..].join("/")));
    out
}

/// Writes signs that mean something in an address as numbers.
fn encoded(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for char in path.chars() {
        let is_plain = char.is_ascii_alphanumeric()
            || matches!(char, '-' | '.' | '_' | '~' | '/')
            || !char.is_ascii();
        if is_plain && !char.is_whitespace() {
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

/// Undoes [`encoded`], also in addresses that others wrote.
pub(crate) fn decoded(address: &str) -> String {
    let mut out = Vec::with_capacity(address.len());
    let bytes = address.as_bytes();
    let mut index = 0;
    while let Some(byte) = bytes.get(index) {
        let number = (*byte == b'%')
            .then(|| address.get(index + 1..index + 3))
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match number {
            Some(number) => {
                out.push(number);
                index += 3;
            }
            None => {
                out.push(*byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
