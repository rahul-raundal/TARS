//! Makes files from pages.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use tars_core::{FileHash, PageId};
use tars_data::CellFile;

use crate::{
    Book, Cell, Draw, ExportPage, Lost, Result, Sheet, TransferError,
    book::Places,
    html::{Document, one_file, sheet_page, text_page},
    lost::Losses,
    markdown,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Markdown for pages and CSV for databases.
    Markdown,
    Html,
    /// All pages in one HTML file, for printing.
    OneHtml,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Text(String),
    /// A copy of a file that is kept with the notes.
    Stored(FileHash),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutFile {
    /// With `/`, from the folder of the export.
    pub path: String,
    pub content: Content,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Export {
    /// The page that the user chose is the first one.
    pub files: Vec<OutFile>,
    /// Whether the user chose more than one page.
    has_many: bool,
    /// What the format can't keep, and how often.
    pub lost: Vec<(Lost, usize)>,
}

/// Turns pages into files of another format.
pub fn export(book: &Book, format: Format, draw: &dyn Draw) -> Result<Export> {
    let losses = Losses::default();
    let (page_end, sheet_end) = match format {
        Format::Markdown => (".md", ".csv"),
        Format::Html | Format::OneHtml => (".html", ".html"),
    };
    let places = Places::new(book, page_end, sheet_end);
    let mut files = Vec::with_capacity(book.pages.len());
    if format == Format::OneHtml {
        if let Some(first) = book.pages.first() {
            let path = places.page(first.note.id).unwrap_or("Page.html").into();
            let content = Content::Text(one_file(book, &places, &losses, draw));
            files.push(OutFile { path, content });
        }
    } else {
        for page in &book.pages {
            let Some(path) = places.page(page.note.id) else {
                continue;
            };
            let content = match (format, &page.sheet) {
                (Format::Markdown, Some(sheet)) => {
                    losses.add(Lost::Views);
                    csv(sheet, page.note.id, &places)?
                }
                (Format::Markdown, None) => {
                    let row = row_of(book, page.note.id, &places);
                    markdown::page(page, row.as_deref(), &places, &losses)
                }
                (Format::Html | Format::OneHtml, sheet) => {
                    let document = Document {
                        page,
                        places: &places,
                        losses: &losses,
                        draw,
                        is_one_file: false,
                    };
                    match sheet {
                        Some(sheet) => {
                            losses.add(Lost::Views);
                            sheet_page(&document, sheet)
                        }
                        None => {
                            let row = row_of(book, page.note.id, &places);
                            text_page(&document, row.as_deref().unwrap_or_default())
                        }
                    }
                }
            };
            files.push(OutFile {
                path: path.into(),
                content: Content::Text(content),
            });
            // A table in a web page has no types that other apps could read.
            if let (Format::Html, Some(sheet)) = (format, &page.sheet) {
                files.push(OutFile {
                    path: format!("{}.csv", path.trim_end_matches(sheet_end)),
                    content: Content::Text(csv(sheet, page.note.id, &places)?),
                });
            }
        }
    }
    let mut stored: Vec<_> = places
        .files()
        .map(|(hash, path)| OutFile {
            path: path.into(),
            content: Content::Stored(hash.clone()),
        })
        .collect();
    stored.sort_by(|a, b| a.path.cmp(&b.path));
    files.extend(stored);
    let commented: usize = book.pages.iter().map(|page| page.comments).sum();
    losses.add_many(Lost::Comments, commented);
    let in_no_page = |page: &&ExportPage| page.note.parent.and_then(|id| places.page(id)).is_none();
    let has_many = book.pages.iter().filter(in_no_page).nth(1).is_some();
    Ok(Export {
        files,
        has_many,
        lost: losses.into_list(),
    })
}

/// The names and values of a row, without its title and empty values.
pub(crate) fn row_of(book: &Book, page: PageId, places: &Places) -> Option<Vec<(String, String)>> {
    let (database, index) = places.row(page)?;
    let sheet = book
        .pages
        .iter()
        .find(|other: &&ExportPage| other.note.id == database)?
        .sheet
        .as_ref()?;
    let cells = sheet
        .columns
        .iter()
        .skip(1)
        .zip(&sheet.rows.get(index)?.cells);
    Some(
        cells
            .map(|(name, cell)| (name.to_string(), cell_text(cell, database, page, places)))
            .filter(|(_, value)| !value.is_empty())
            .collect(),
    )
}

/// A cell as text. Files are written as addresses, seen from page `from`.
pub(crate) fn cell_text(cell: &Cell, database: PageId, from: PageId, places: &Places) -> String {
    match cell {
        Cell::Text(text) => text.clone(),
        Cell::Files(files) => {
            let addresses: Vec<_> = files
                .iter()
                .filter_map(|file| match file {
                    CellFile::Link(url) => Some(url.to_string()),
                    CellFile::Stored(file) => places.file_link(database, &file.hash).map(|link| {
                        // A row is in the folder where the files are too.
                        match link.rsplit_once('/') {
                            Some((_, name)) if from != database => name.to_owned(),
                            _ => link,
                        }
                    }),
                })
                .collect();
            addresses.join(", ")
        }
    }
}

fn csv(sheet: &Sheet, page: PageId, places: &Places) -> Result<String> {
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(sheet.columns.iter().map(|name| &**name))?;
    for row in &sheet.rows {
        let cells = row
            .cells
            .iter()
            .map(|cell| cell_text(cell, page, page, places));
        writer.write_record(std::iter::once(row.title.to_string()).chain(cells))?;
    }
    let bytes = writer
        .into_inner()
        .map_err(|error| csv::Error::from(error.into_error()))?;
    // Excel only reads other scripts right after this mark.
    Ok(format!("\u{feff}{}", String::from_utf8_lossy(&bytes)))
}

impl Export {
    /// Writes everything into `folder`, which must exist. `stored` says where a
    /// kept file is. Gives where the first page is now, or the folder if there
    /// are several that are in no other page.
    ///
    /// Nothing is ever replaced: if a name is taken, the export goes beside it.
    pub fn write(
        &mut self,
        folder: &Path,
        stored: &dyn Fn(&FileHash) -> PathBuf,
    ) -> Result<PathBuf> {
        let folder = self.free_folder(folder)?;
        let mut first = self.has_many.then(|| folder.clone());
        let mut missing = 0;
        for file in &self.files {
            let path = file
                .path
                .split('/')
                .fold(folder.clone(), |path, part| path.join(part));
            let failed = |source| TransferError::Write {
                path: path.clone(),
                source,
            };
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(failed)?;
            }
            match &file.content {
                Content::Text(text) => fs::write(&path, text).map_err(failed)?,
                Content::Stored(hash) => match fs::copy(stored(hash), &path) {
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => missing += 1,
                    Err(error) => return Err(failed(error)),
                },
            }
            first.get_or_insert(path);
        }
        if missing > 0 {
            self.lost.push((Lost::MissingFiles, missing));
        }
        first.ok_or(TransferError::Nothing)
    }

    /// The folder itself, or a new one in it if the names there are taken.
    fn free_folder(&self, folder: &Path) -> Result<PathBuf> {
        let tops: Vec<_> = self
            .files
            .iter()
            .filter_map(|file| file.path.split('/').next())
            .collect();
        let is_free = |folder: &Path| !tops.iter().any(|top| folder.join(top).exists());
        if is_free(folder) {
            return Ok(folder.to_owned());
        }
        for number in 1_usize.. {
            let name = match number {
                1 => "Tars export".to_owned(),
                _ => format!("Tars export {number}"),
            };
            let new = folder.join(name);
            if !new.exists() {
                fs::create_dir_all(&new).map_err(|source| TransferError::Write {
                    path: new.clone(),
                    source,
                })?;
                return Ok(new);
            }
        }
        unreachable!("some number is free")
    }
}
