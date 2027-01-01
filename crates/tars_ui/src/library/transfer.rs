//! Gathers pages for exports, and takes in pages from files.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use gpui::{AppContext as _, Context, Task};
use tars_core::{Folder, FolderId, NoteSummary, PageId, StoredFile, now, preview};
use tars_data::{DateFormat, NewCells, Property, PropertyType, Row, Schema, Value};
use tars_editor::Failure;
use tars_store::{Files, NewPages, StoredDatabase};
use tars_transfer::{
    Book, Cell, Draw, ExportPage, Format, ImportKind, Imported, Lost, NewFolder, NewKind,
    PaperLook, Sheet, SheetRow, TransferError, export, import, write_pdf,
};

use super::{
    Library, LibraryEvent,
    databases::{DatabaseState, RowsState, Tables, clock},
};
use crate::dates;

/// The size of text in exports, in pixels.
const TEXT_SIZE: f32 = 16.;

/// Which notes to export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExportScope {
    Page { page: PageId, with_inside: bool },
    Folder(FolderId),
    All,
}

/// Where an export goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExportTo {
    /// Files in this folder.
    Folder(Format, PathBuf),
    Pdf(PaperLook, PathBuf),
    /// A web page for the print window.
    Print,
}

/// What was exported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Exported {
    /// The first file, or the folder if there are several notes.
    pub path: PathBuf,
    pub pages: usize,
    pub lost: Vec<(Lost, usize)>,
    pub left_out: LeftOut,
}

/// Notes that an export doesn't have, although the user may expect them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct LeftOut {
    pub locked: usize,
    pub archived: usize,
}

/// What came out of an import.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ImportDone {
    pub pages: usize,
    pub first: Option<PageId>,
    pub unread: Vec<String>,
    pub unused: usize,
}

#[derive(Default)]
struct Chosen {
    pages: Vec<(PageId, Option<usize>)>,
    folders: Vec<NewFolder>,
    left_out: LeftOut,
}

/// The rows of a database before they are worked out.
struct Unsorted {
    schema: Arc<Schema>,
    tables: Tables,
}

struct Drawings;

impl Draw for Drawings {
    fn equation(&self, source: &str, is_block: bool) -> Option<(String, f32)> {
        // What can't be drawn is written as it was typed.
        tars_media::equation_svg(source, TEXT_SIZE, is_block).ok()
    }

    fn diagram(&self, source: &str) -> Option<String> {
        tars_media::diagram_svg(source).ok()
    }
}

/// Not logged with the text of the error, as that has names of files.
fn transfer_failure(error: &TransferError) -> Failure {
    let (kind, text) = match error {
        TransferError::Read { source, .. } => {
            tracing::error!(kind = ?source.kind(), "could not read a file to import");
            return "This can't be read. Is it open in another app?".into();
        }
        TransferError::Write { source, .. } => {
            tracing::error!(kind = ?source.kind(), "could not write an export");
            return "It could not be written there. Is a file open in another app, or the disk \
                    full?"
                .into();
        }
        TransferError::Zip(_) => ("zip", "This ZIP file is damaged or has a password."),
        TransferError::Csv(_) => ("csv", "The table could not be written."),
        TransferError::Word(_) => ("word", "This Word document is damaged."),
        TransferError::TooLarge => ("size", "This is too large to import."),
        TransferError::NoBrowser => (
            "browser",
            "PDF files are made with Microsoft Edge, which is not installed. Export HTML \
             instead, and print it to PDF in your browser.",
        ),
        TransferError::Pdf => ("pdf", "The PDF could not be made."),
        TransferError::Nothing => ("nothing", "There is nothing here that Tars can import."),
    };
    tracing::error!(kind, "could not export or import");
    text.into()
}

const CLOSING: &str = "Tars is closing.";

fn cell(property: &Property, row: &Row, titles: &HashMap<PageId, String>) -> Cell {
    let clock = clock();
    let Some(value) = row.cell(property, &clock.zone) else {
        let is_checkbox = property.kind.kind() == PropertyType::Checkbox;
        return Cell::Text(if is_checkbox { "No" } else { "" }.into());
    };
    match &*value {
        Value::Files(files) => Cell::Files(files.clone()),
        Value::Pages(pages) => {
            let names = pages.iter().filter_map(|page| titles.get(page));
            Cell::Text(names.cloned().collect::<Vec<_>>().join(", "))
        }
        // "Tomorrow" means nothing later on.
        Value::Date(date) if property.kind.date_format() == Some(DateFormat::Relative) => {
            Cell::Text(date.text(DateFormat::Full, clock.today))
        }
        value => Cell::Text(property.text(value, clock.today)),
    }
}

impl Unsorted {
    fn sheet(self, titles: &HashMap<PageId, String>) -> Sheet {
        let mut rows = self.tables.rows();
        rows.sort_by(|a, b| {
            let order = a.values.position.total_cmp(&b.values.position);
            order.then_with(|| a.page.cmp(&b.page))
        });
        let title = self.schema.title();
        let others: Vec<_> = self.schema.live().filter(|one| !one.is_title()).collect();
        let names = others.iter().map(|property| property.name.clone());
        let first = title.map_or_else(|| "Name".into(), |title| title.name.clone());
        Sheet {
            columns: std::iter::once(first).chain(names).collect(),
            rows: rows
                .iter()
                .map(|row| SheetRow {
                    page: row.page,
                    title: row.title.clone(),
                    cells: others
                        .iter()
                        .map(|property| cell(property, row, titles))
                        .collect(),
                })
                .collect(),
        }
    }
}

fn write_export(
    book: &Book,
    to: ExportTo,
    files: &Files,
    printing: &Path,
) -> Result<(PathBuf, Vec<(Lost, usize)>), TransferError> {
    let failed = |path: &Path| {
        let path = path.to_owned();
        move |source| TransferError::Write { path, source }
    };
    let stored = |hash: &_| files.path(hash);
    match to {
        ExportTo::Folder(format, folder) => {
            fs::create_dir_all(&folder).map_err(failed(&folder))?;
            let mut done = export(book, format, &Drawings)?;
            let path = done.write(&folder, &stored)?;
            Ok((path, done.lost))
        }
        ExportTo::Print => {
            let folder = new_folder(printing).map_err(failed(printing))?;
            let mut done = export(book, Format::OneHtml, &Drawings)?;
            done.set_paper(PaperLook::default());
            Ok((done.write(&folder, &stored)?, done.lost))
        }
        ExportTo::Pdf(look, pdf) => {
            let folder = new_folder(printing).map_err(failed(printing))?;
            let made = (|| -> Result<_, TransferError> {
                let mut done = export(book, Format::OneHtml, &Drawings)?;
                done.set_paper(look);
                let web = folder.join("web");
                fs::create_dir_all(&web).map_err(failed(&web))?;
                let html = done.write(&web, &stored)?;
                write_pdf(&html, &pdf, &folder)?;
                Ok(done.lost)
            })();
            remove_printed(&folder);
            Ok((pdf, made?))
        }
    }
}

fn new_folder(printing: &Path) -> io::Result<PathBuf> {
    let folder = printing.join(PageId::new().to_string());
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

/// Removes a copy of notes that was only made for printing.
pub(crate) fn remove_printed(folder: &Path) {
    match fs::remove_dir_all(folder) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        // The next start of the app tries again.
        Err(error) => tracing::warn!("could not remove what was printed: {error}"),
    }
}

impl Library {
    /// The folder for copies of notes while they are printed.
    pub(super) fn printing_folder(store: &tars_store::Store) -> PathBuf {
        store.folder().join(tars_store::PRINTING)
    }

    fn choose(&self, scope: ExportScope) -> Chosen {
        let mut chosen = Chosen::default();
        let mut inside: HashMap<PageId, Vec<&NoteSummary>> = HashMap::new();
        for note in self.notes.values() {
            if let Some(parent) = note.parent {
                inside.entry(parent).or_default().push(note);
            }
        }
        for notes in inside.values_mut() {
            notes.sort_by_key(|note| (note.created_at, note.id));
        }
        let mut roots: Vec<(&NoteSummary, Option<usize>)> = Vec::new();
        let in_folder = |folder: Option<FolderId>, index| {
            let notes = self.notes.values();
            let notes = notes.filter(|note| note.parent.is_none() && note.folder == folder);
            let mut notes: Vec<_> = notes.collect();
            notes.sort_by_key(|note| (note.created_at, note.id));
            notes.into_iter().map(move |note| (note, index))
        };
        let mut folders: Vec<(FolderId, Option<usize>)> = Vec::new();
        match scope {
            ExportScope::Page { page, .. } => {
                let note = self.note(page);
                roots.extend(note.map(|note| (note, None)));
            }
            ExportScope::Folder(folder) => folders.push((folder, None)),
            ExportScope::All => {
                roots.extend(in_folder(None, None));
                let top = self.folders_in(None);
                folders.extend(top.iter().map(|folder| (folder.id, None)));
            }
        }
        // A folder can only be reached once, as each is in one other at most.
        let mut next = 0;
        while let Some((id, parent)) = folders.get(next).copied() {
            next += 1;
            let folder = self.folders.iter().find(|folder| folder.id == id);
            let Some(folder) = folder.filter(|folder| folder.rules.is_none()) else {
                continue;
            };
            let index = chosen.folders.len();
            chosen.folders.push(NewFolder {
                name: folder.name.clone(),
                parent,
            });
            roots.extend(in_folder(Some(id), Some(index)));
            let within = self.folders_in(Some(id));
            folders.extend(within.iter().map(|folder| (folder.id, Some(index))));
        }
        let only = match scope {
            ExportScope::Page { page, .. } => Some(page),
            ExportScope::Folder(_) | ExportScope::All => None,
        };
        let with_inside = !matches!(
            scope,
            ExportScope::Page {
                with_inside: false,
                ..
            }
        );
        let mut seen = HashSet::new();
        for root in roots {
            let mut next = vec![root];
            while let Some((note, folder)) = next.pop() {
                if only != Some(note.id) {
                    if note.deleted_at.is_some() || note.is_template {
                        continue;
                    }
                    if note.archived_at.is_some() {
                        chosen.left_out.archived += 1;
                        continue;
                    }
                    if note.sealed {
                        chosen.left_out.locked += 1;
                        continue;
                    }
                }
                // Damaged data could have a page inside itself.
                if !seen.insert(note.id) {
                    continue;
                }
                chosen.pages.push((note.id, folder));
                if with_inside {
                    let inside = inside.get(&note.id).into_iter().flatten().rev();
                    next.extend(inside.map(|note| (*note, None)));
                }
            }
        }
        chosen
    }

    /// Writes notes as files of another format. Other pages in them are read
    /// from the disk, so what is being typed is saved first.
    pub(crate) fn export(
        &self,
        scope: ExportScope,
        to: ExportTo,
        cx: &mut Context<Self>,
    ) -> Task<Result<Exported, Failure>> {
        cx.emit(LibraryEvent::SaveNow);
        cx.spawn(async move |this, cx| {
            let closing = |_| Failure::from(CLOSING);
            let (chosen, rows) = this
                .update(cx, |this, cx| {
                    let chosen = this.choose(scope);
                    let pages = chosen.pages.iter().map(|(page, _)| *page);
                    let databases: Vec<_> = pages.filter(|page| this.is_database(*page)).collect();
                    let rows = this.read_rows(&databases, cx);
                    (chosen, rows)
                })
                .map_err(closing)?;
            rows.await;
            let work = this
                .update(cx, |this, cx| this.write_pages(chosen, to, cx))
                .map_err(closing)?;
            work.await
        })
    }

    fn write_pages(
        &self,
        chosen: Chosen,
        to: ExportTo,
        cx: &mut Context<Self>,
    ) -> Task<Result<Exported, Failure>> {
        let ids: Vec<_> = chosen.pages.iter().map(|(page, _)| *page).collect();
        let content = self.store.run(move |database| {
            let read = ids.into_iter().map(|page| {
                let comments = database.comments(page)?.threads.len();
                Ok((database.blocks(page)?, comments))
            });
            read.collect::<tars_store::Result<Vec<_>>>()
        });
        let mut parts = Vec::with_capacity(chosen.pages.len());
        for (page, folder) in &chosen.pages {
            let Some(note) = self.note(*page) else {
                continue;
            };
            let unsorted = match self.schema(*page) {
                Some(_) if self.rows_state(*page) != RowsState::Ready => {
                    return Task::ready(Err("A database could not be read.".into()));
                }
                Some(schema) => Some(Unsorted {
                    schema: schema.clone(),
                    tables: self.tables(*page),
                }),
                None => None,
            };
            parts.push((note.clone(), *folder, unsorted));
        }
        if parts.len() != chosen.pages.len() || parts.is_empty() {
            return Task::ready(Err("There are no notes to export.".into()));
        }
        // Only relations need to know them.
        let needs_titles = parts.iter().any(|(_, _, sheet)| sheet.is_some());
        let titles: HashMap<_, _> = self
            .notes
            .values()
            .filter(|_| needs_titles)
            .map(|note| (note.id, note.display_title().to_owned()))
            .collect();
        let files = self.store.files();
        let printing = Self::printing_folder(&self.store);
        cx.background_spawn(async move {
            let content = content.await.map_err(|error| {
                tracing::error!(
                    error = &error as &dyn std::error::Error,
                    "could not read notes to export"
                );
                Failure::from("The notes could not be read. If one is locked, unlock it first.")
            })?;
            let pages = parts.into_iter().zip(content);
            let pages = pages.map(
                |((note, folder, unsorted), (blocks, comments))| ExportPage {
                    note,
                    folder,
                    blocks,
                    comments,
                    sheet: unsorted.map(|unsorted| unsorted.sheet(&titles)),
                },
            );
            let book = Book {
                pages: pages.collect(),
                folders: chosen.folders,
            };
            let done = write_export(&book, to, &files, &printing);
            let (path, lost) = done.map_err(|error| transfer_failure(&error))?;
            Ok(Exported {
                path,
                pages: book.pages.len(),
                lost,
                left_out: chosen.left_out,
            })
        })
    }

    /// Whether other pages are inside a page.
    pub(crate) fn has_pages_inside(&self, page: PageId) -> bool {
        let mut notes = self.notes.values();
        notes.any(|note| note.parent == Some(page) && note.is_listed() && !note.is_template)
    }

    /// Reads files of other apps and keeps what is in them, all or nothing.
    pub(crate) fn import(
        &self,
        kind: ImportKind,
        paths: Vec<PathBuf>,
        into: Option<FolderId>,
        cx: &mut Context<Self>,
    ) -> Task<Result<ImportDone, Failure>> {
        let files = self.store.files();
        let today = dates::today();
        let read = cx.background_spawn(async move {
            let kept = Mutex::new(Vec::new());
            let keep = |name: &str, bytes: &[u8]| -> Option<StoredFile> {
                let file = match files.add_bytes(name, bytes) {
                    Ok(file) => file,
                    Err(error) => {
                        tracing::error!(
                            error = &error as &dyn std::error::Error,
                            "could not keep an imported file"
                        );
                        return None;
                    }
                };
                let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                kept.push(file.clone());
                Some(file)
            };
            let read = import(kind, &paths, today, &keep);
            let read = read.map_err(|error| transfer_failure(&error))?;
            let kept = kept.into_inner().unwrap_or_else(PoisonError::into_inner);
            Ok::<_, Failure>((read, kept))
        });
        cx.spawn(async move |this, cx| {
            let (read, files) = read.await?;
            let closing = |_| Failure::from(CLOSING);
            let done = ImportDone {
                pages: read.pages.len(),
                first: read.pages.first().map(|page| page.id),
                unread: read.unread.clone(),
                unused: read.unused,
            };
            let (new, saved) = this
                .update(cx, |this, _| {
                    let new = Arc::new(this.new_pages(read, files, into));
                    let stored = new.clone();
                    let saved = this.store.run(move |database| database.add_pages(&stored));
                    (new, saved)
                })
                .map_err(closing)?;
            let facts = saved.await.map_err(|error| {
                tracing::error!(
                    error = &error as &dyn std::error::Error,
                    "could not save an import"
                );
                Failure::from("The notes could not be saved, so nothing was imported.")
            })?;
            this.update(cx, |this, cx| {
                // Only this holds it now, but a copy would do as well.
                let new = Arc::try_unwrap(new).unwrap_or_else(|new| NewPages::clone(&new));
                this.pages_added(new, facts, cx);
            })
            .map_err(closing)?;
            Ok(done)
        })
    }

    fn new_pages(
        &self,
        read: Imported,
        files: Vec<StoredFile>,
        into: Option<FolderId>,
    ) -> NewPages {
        let ids: Vec<_> = read.folders.iter().map(|_| FolderId::new()).collect();
        let first = self.next_position(into);
        let folders = read.folders.into_iter().zip(&ids).zip(first..);
        let folders = folders.map(|((folder, id), position)| Folder {
            id: *id,
            parent: folder
                .parent
                .map_or(into, |parent| ids.get(parent).copied()),
            name: folder.name,
            position,
            sort: None,
            rules: None,
        });
        let now = now();
        let pages = read.pages.into_iter().map(|page| {
            let time = page.modified.unwrap_or(now).min(now);
            let folder = match page.folder {
                Some(folder) => ids.get(folder).copied(),
                None => into,
            };
            let mut note = NoteSummary::new(folder.filter(|_| page.parent.is_none()));
            note.id = page.id;
            note.parent = page.parent;
            note.title = page.title;
            note.preview = preview(&page.blocks);
            note.created_at = time;
            note.edited_at = time;
            note.icon = page.icon;
            note.cover = page.cover;
            tars_store::NewPage {
                note,
                blocks: page.blocks,
                kind: match page.kind {
                    NewKind::Text => tars_store::NewPageKind::Text,
                    NewKind::Database(schema) => tars_store::NewPageKind::Database(schema),
                    NewKind::Row(values) => tars_store::NewPageKind::Row(values),
                },
            }
        });
        NewPages {
            folders: folders.collect(),
            files,
            pages: pages.collect(),
        }
    }

    /// Shows pages that were just saved.
    fn pages_added(
        &mut self,
        new: NewPages,
        facts: Vec<tars_core::PageFacts>,
        cx: &mut Context<Self>,
    ) {
        self.folders.extend(new.folders);
        let mut next_numbers: HashMap<PageId, u64> = HashMap::new();
        let mut schemas = Vec::new();
        let mut found = Vec::with_capacity(facts.len());
        for (page, facts) in new.pages.into_iter().zip(facts) {
            let id = page.note.id;
            match page.kind {
                tars_store::NewPageKind::Text => {}
                tars_store::NewPageKind::Database(schema) => schemas.push((id, *schema)),
                tars_store::NewPageKind::Row(values) => {
                    if let Some(database) = page.note.parent {
                        let next = next_numbers.entry(database).or_insert(1);
                        *next = (*next).max(values.number + 1);
                    }
                }
            }
            self.notes.insert(id, page.note);
            found.push((id, facts));
        }
        for (page, facts) in found {
            self.set_facts(page, facts);
        }
        for (page, schema) in schemas {
            let stored = StoredDatabase {
                page,
                schema,
                next_number: next_numbers.get(&page).copied().unwrap_or(1),
                source: None,
            };
            self.databases.insert(page, DatabaseState::new(stored));
        }
        self.refresh_schemas(Some(cx));
        cx.notify();
    }

    /// Adds rows from a table of another app at the end of a database.
    /// `schema` may have new options for them.
    pub(crate) fn add_table_rows(
        &mut self,
        database: PageId,
        schema: Schema,
        rows: Vec<NewCells>,
        cx: &mut Context<Self>,
    ) {
        self.change_schema(database, cx, |old| *old = schema);
        let rows = rows
            .into_iter()
            .map(|row| (row.title.to_string(), row.cells));
        let added = self.insert_rows(database, rows.collect(), None, cx);
        self.can_undo_adding(database, &added);
        cx.notify();
    }
}
