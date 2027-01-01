//! Pictures and other files on the notes, what websites say about themselves,
//! and synced blocks.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{App, AppContext as _, Context, Entity, SharedString, Task};
use tars_core::{
    BlockId, Bookmark, Document, FileHash, PageFacts, PageFile, PageFileKind, PageId, Position,
    Selection, StoredFile, SyncId, is_program, name_from_address, safe_file_name, web_page_info,
};
use tars_editor::{Failure, NewFile};
use tars_media::MediaError;
use tars_store::{Copies, Files, StoreError};

use super::{Library, LibraryEvent, Source, now};

const MB: u64 = 1024 * 1024;
/// Limits for what is downloaded into memory.
const MOST_FOR_FILES: u64 = 500 * MB;
const MOST_FOR_PAGES: u64 = 4 * MB;
const MOST_FOR_PICTURES: u64 = 10 * MB;

/// What to put in the block of a drawing.
pub(crate) enum Drawing {
    File(StoredFile),
    /// A picture that is not stored yet.
    #[cfg_attr(
        not(any(windows, test)),
        expect(
            dead_code,
            reason = "drawing needs a web view, which is only there on Windows"
        )
    )]
    Picture {
        name: SharedString,
        bytes: Arc<[u8]>,
    },
    /// The block goes away.
    Nothing,
}

fn store_failure(error: &StoreError) -> Failure {
    tracing::error!(
        error = error as &dyn std::error::Error,
        "could not add a file"
    );
    match error {
        StoreError::ReadFile { .. } => "This file can't be read.".into(),
        _ => "This file could not be stored. Check that the disk isn't full.".into(),
    }
}

/// Addresses can be private, so they are not logged.
pub(super) fn web_failure(error: &MediaError) -> Failure {
    tracing::warn!("could not download: {error}");
    match error {
        MediaError::Status(404) => "There is nothing at this address.".into(),
        MediaError::Status(status) => format!("The website refused, with error {status}.").into(),
        MediaError::TooLarge(most) => format!("This is larger than {most} MB.").into(),
        _ => "The website can't be reached.".into(),
    }
}

/// Puts a new file in the attachments folder. Slow.
fn store(files: &Files, new: NewFile) -> Result<StoredFile, Failure> {
    match new {
        NewFile::Path(path) => {
            if path.is_dir() {
                return Err("Folders can't be added, only files.".into());
            }
            files.add(&path)
        }
        NewFile::Bytes { name, bytes } => files.add_bytes(&safe_file_name(&name), &bytes),
        NewFile::Web(url) => {
            let fetched =
                tars_media::fetch(&url, MOST_FOR_FILES).map_err(|error| web_failure(&error))?;
            if fetched.kind == "text/html" {
                return Err("This is a web page, not a file. Add it as a bookmark.".into());
            }
            let name = name_from_address(&fetched.url, &fetched.kind);
            files.add_bytes(&name, &fetched.bytes)
        }
    }
    .map_err(|error| store_failure(&error))
}

/// Downloads what a website says about itself. Its pictures are left out if
/// they can't be downloaded.
fn read_bookmark(files: &Files, url: &str) -> Result<(Bookmark, Vec<StoredFile>), Failure> {
    let page = tars_media::fetch(url, MOST_FOR_PAGES).map_err(|error| web_failure(&error))?;
    let mut bookmark = Bookmark {
        url: url.into(),
        ..Bookmark::default()
    };
    if page.kind != "text/html" && page.kind != "application/xhtml+xml" {
        let name = name_from_address(&page.url, &page.kind);
        bookmark.title = Some(name.into());
        return Ok((bookmark, Vec::new()));
    }
    let info = web_page_info(&String::from_utf8_lossy(&page.bytes), &page.url);
    let mut stored = Vec::new();
    let mut picture = |address: &str| -> Option<FileHash> {
        let fetched = tars_media::fetch(address, MOST_FOR_PICTURES).ok()?;
        // Some sites answer with a page that says "not found".
        if fetched.bytes.is_empty() || !fetched.kind.starts_with("image/") {
            return None;
        }
        let name = name_from_address(&fetched.url, &fetched.kind);
        let file = files.add_bytes(&name, &fetched.bytes).ok()?;
        let hash = file.hash.clone();
        stored.push(file);
        Some(hash)
    };
    bookmark.icon = info.icons.iter().find_map(|address| picture(address));
    bookmark.picture = info.picture.as_deref().and_then(&mut picture);
    bookmark.title = info.title.map(Arc::from);
    bookmark.description = info.description.map(Arc::from);
    Ok((bookmark, stored))
}

/// A copy of a stored file with its real name, for other apps. Changes there
/// don't reach the note, so it can't be changed.
fn copy_to_open(stored: &Path, file: &StoredFile) -> std::io::Result<PathBuf> {
    let folder = std::env::temp_dir()
        .join("Tars")
        .join(&file.hash.as_str()[..16]);
    fs::create_dir_all(&folder)?;
    let copy = folder.join(safe_file_name(&file.name));
    if !copy.exists() {
        fs::copy(stored, &copy)?;
        let mut permissions = fs::metadata(&copy)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&copy, permissions)?;
    }
    Ok(copy)
}

impl Library {
    pub(crate) fn files(&self) -> Files {
        self.store.files()
    }

    pub(crate) fn file_path(&self, hash: &FileHash) -> PathBuf {
        self.store.files().path(hash)
    }

    /// Where the notes are.
    pub(crate) fn data_folder(&self) -> PathBuf {
        self.store.folder().to_owned()
    }

    /// The folder for what websites store on this computer.
    pub(crate) fn web_folder(&self) -> PathBuf {
        self.store.folder().join(tars_store::WEB)
    }

    /// Copies or downloads a file, and keeps it with the notes.
    pub(crate) fn add_file(
        &self,
        new: NewFile,
        cx: &mut Context<Self>,
    ) -> Task<Result<StoredFile, Failure>> {
        let files = self.store.files();
        let database = self.store.clone();
        cx.background_spawn(async move {
            let file = store(&files, new)?;
            let added = file.clone();
            database
                .run(move |database| database.add_attachment(&added))
                .await
                .map_err(|error| store_failure(&error))?;
            Ok(file)
        })
    }

    pub(crate) fn read_web_page(
        &self,
        url: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<Bookmark, Failure>> {
        let files = self.store.files();
        let database = self.store.clone();
        cx.background_spawn(async move {
            let (bookmark, stored) = read_bookmark(&files, &url)?;
            database
                .run(move |database| {
                    stored
                        .iter()
                        .try_for_each(|file| database.add_attachment(file))
                })
                .await
                .map_err(|error| store_failure(&error))?;
            Ok(bookmark)
        })
    }

    /// The files and websites on the notes of a place, note by note.
    pub(crate) fn attachments(&self, source: &Source) -> Vec<(PageId, &PageFile)> {
        self.notes_in(source)
            .into_iter()
            .flat_map(|note| {
                let files = self.files_on(note.id);
                // The same picture twice on a page is one file.
                let is_first = |at: usize, file: &PageFile| {
                    file.hash.is_none() || !files[..at].iter().any(|old| old.hash == file.hash)
                };
                files
                    .iter()
                    .enumerate()
                    .filter(move |(at, file)| is_first(*at, file))
                    .map(|(_, file)| (note.id, file))
            })
            .filter(|(_, file)| match file.kind {
                PageFileKind::Media(_) | PageFileKind::Website => true,
                PageFileKind::Preview => false,
            })
            .collect()
    }

    pub(super) fn files_on(&self, page: PageId) -> &[PageFile] {
        self.files.get(&page).map_or(&[], Vec::as_slice)
    }

    /// A file by its content, with the name it has on one of the notes.
    pub(crate) fn stored_file(&self, hash: &FileHash) -> Option<StoredFile> {
        let mut files = self.files.values().flatten();
        let file = files.find(|file| file.hash.as_ref() == Some(hash))?;
        Some(StoredFile {
            hash: hash.clone(),
            name: file.title.clone(),
            size: file.size,
        })
    }

    /// Puts a drawing in a note that is not open. The change is queued before
    /// this returns, so it also works just before Tars quits or locks a note.
    pub(crate) fn set_drawing(
        &mut self,
        page: PageId,
        block: BlockId,
        drawing: Drawing,
        cx: &mut Context<Self>,
    ) {
        let has_something = !matches!(drawing, Drawing::Nothing);
        let lost = move |cx: &mut Context<Self>| {
            if has_something {
                let why = "The drawing was not kept, because it is not in its note any more.";
                cx.emit(LibraryEvent::Notice(why.into()));
            }
        };
        let Some(note) = self.notes.get_mut(&page) else {
            return lost(cx);
        };
        note.edited_at = now();
        let note = note.clone();
        let files = self.store.files();
        let saved = self.store.run(move |database| {
            let file = match drawing {
                Drawing::File(file) => Some(file),
                Drawing::Picture { name, bytes } => {
                    let file = files.add_bytes(&safe_file_name(&name), &bytes)?;
                    database.add_attachment(&file)?;
                    Some(file)
                }
                Drawing::Nothing => None,
            };
            let mut document = Document::new(database.blocks(page)?);
            let start = Selection::cursor(Position::default());
            if document.set_drawing(block, file.as_ref(), start).is_none() {
                return Ok(None);
            }
            let saved = database.save_note(&note, document.blocks())?;
            Ok(Some((saved, PageFacts::new(document.blocks()))))
        });
        cx.spawn(async move |this, cx| {
            let saved = saved.await;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| match saved {
                Ok(Some((saved, facts))) => {
                    if !this.is_sealed(page) {
                        this.set_facts(page, facts);
                    }
                    this.others_changed(saved, None, cx);
                    cx.emit(LibraryEvent::ContentChanged { page, by: None });
                    cx.notify();
                }
                Ok(None) => lost(cx),
                Err(error) => Self::save_failed(&error, cx),
            })
            .ok();
        })
        .detach();
    }

    /// How many notes other than `page` show some synced blocks.
    pub(crate) fn synced_elsewhere(&self, sync: SyncId, page: Option<PageId>) -> usize {
        self.synced
            .iter()
            .filter(|(other, places)| {
                Some(**other) != page
                    && places.iter().any(|(found, _)| *found == sync)
                    && self
                        .note(**other)
                        .is_some_and(|note| note.deleted_at.is_none())
            })
            .count()
    }

    /// Ends the syncing of some blocks on every page except the open one, which
    /// its own editor changes.
    pub(crate) fn end_sync(
        &self,
        sync: SyncId,
        copies: Copies,
        open: Option<PageId>,
        cx: &mut Context<Self>,
    ) {
        let changed = self
            .store
            .run(move |database| database.end_sync(sync, copies, open));
        cx.spawn(async move |this, cx| {
            let changed = changed.await;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| match changed {
                Ok(pages) => {
                    for changed in pages {
                        this.set_facts(changed.page, changed.facts);
                        if let Some(note) = this.notes.get_mut(&changed.page) {
                            note.preview = changed.preview;
                        }
                        cx.emit(LibraryEvent::ContentChanged {
                            page: changed.page,
                            by: None,
                        });
                    }
                    cx.notify();
                }
                Err(error) => Self::save_failed(&error, cx),
            })
            .ok();
        })
        .detach();
    }
}

/// Opens a file with the app that Windows uses for it.
pub(crate) fn open_file(library: &Entity<Library>, file: &StoredFile, cx: &mut App) {
    if is_program(&file.name) {
        library.update(cx, |_, cx| {
            cx.emit(LibraryEvent::Notice(
                "Tars doesn't run programs. Download the file to use it.".into(),
            ));
        });
        return;
    }
    let stored = library.read(cx).file_path(&file.hash);
    let file = file.clone();
    let copy = cx.background_spawn(async move { copy_to_open(&stored, &file) });
    finish(
        library,
        copy,
        "This file can't be opened.",
        cx,
        |copy, cx| {
            cx.open_with_system(&copy);
        },
    );
}

/// Where files are usually saved.
pub(crate) fn downloads() -> std::path::PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

/// Asks where to save a copy of a file.
pub(crate) fn save_file(library: &Entity<Library>, file: &StoredFile, cx: &mut App) {
    let stored = library.read(cx).file_path(&file.hash);
    let place = cx.prompt_for_new_path(&downloads(), Some(&safe_file_name(&file.name)));
    let copy = cx.background_spawn(async move {
        // An error means that the dialog went away without an answer.
        if let Ok(Ok(Some(to))) = place.await {
            fs::copy(stored, to)?;
        }
        Ok(())
    });
    finish(
        library,
        copy,
        "This file could not be saved there.",
        cx,
        |(), _| {},
    );
}

/// Asks where to save a file that Tars makes itself. Making it can take a while.
pub(crate) fn save_new(
    library: &Entity<Library>,
    name: &str,
    make: impl FnOnce() -> std::io::Result<Vec<u8>> + Send + 'static,
    cx: &mut App,
) {
    let place = cx.prompt_for_new_path(&downloads(), Some(&safe_file_name(name)));
    let write = cx.background_spawn(async move {
        // An error means that the dialog went away without an answer.
        if let Ok(Ok(Some(to))) = place.await {
            fs::write(to, make()?)?;
        }
        Ok(())
    });
    finish(
        library,
        write,
        "This file could not be saved there.",
        cx,
        |(), _| {},
    );
}

/// Tells the user if something with a file went wrong.
fn finish<T: 'static>(
    library: &Entity<Library>,
    work: Task<std::io::Result<T>>,
    failure: &'static str,
    cx: &App,
    then: impl FnOnce(T, &mut App) + 'static,
) {
    let library = library.downgrade();
    cx.spawn(async move |cx| match work.await {
        Ok(done) => cx.update(|cx| then(done, cx)),
        Err(error) => {
            tracing::warn!("a file could not be copied: {error}");
            // An error here only means the app is closing.
            library
                .update(cx, |_, cx| cx.emit(LibraryEvent::Notice(failure.into())))
                .ok();
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_apps_get_a_copy_with_the_real_name() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::new(folder.path());
        let mut file = files.add_bytes("Plan: A?.txt", b"text").unwrap();
        file.name = "Plan: A?.txt".into();
        let copy = copy_to_open(&files.path(&file.hash), &file).unwrap();
        assert_eq!(copy.file_name().unwrap(), "Plan_ A_.txt");
        assert_eq!(fs::read(&copy).unwrap(), b"text");
        assert!(fs::metadata(&copy).unwrap().permissions().readonly());
        // Opening it again uses the same copy.
        assert_eq!(copy_to_open(&files.path(&file.hash), &file).unwrap(), copy);
    }
}
