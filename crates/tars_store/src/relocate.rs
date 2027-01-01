//! Copies the notes to another folder, and removes them from the old one.
//!
//! Nobody may have the notes open meanwhile. The caller holds the lock of the
//! folder, and decides in between which of the two folders counts.

use std::{
    fs,
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OpenFlags};
use sha2::{Digest as _, Sha256};

use crate::{Result, StoreError};

pub(crate) const DATABASE: &str = "tars.db";
pub(crate) const ATTACHMENTS: &str = "attachments";
pub(crate) const BACKUPS: &str = "backups";
/// The user's own pictures for the glass look.
pub const BACKDROPS: &str = "backdrops";
/// What websites store on this computer.
pub const WEB: &str = "web";
/// Copies of notes while they are printed. They aren't worth moving.
pub const PRINTING: &str = "printing";

/// The folders that must arrive. `WEB` is copied too, but can be done without.
const FOLDERS: [&str; 3] = [ATTACHMENTS, BACKDROPS, BACKUPS];
/// A file has this at the end of its name until all of it is there.
const UNFINISHED: &str = ".part";
/// What SQLite puts beside a database.
const BESIDE_DATABASE: [&str; 3] = ["-wal", "-shm", "-journal"];

/// How much of the notes has been copied, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyProgress {
    pub done: u64,
    pub total: u64,
}

/// Whether there are notes in `folder`.
#[must_use]
pub fn has_notes(folder: &Path) -> bool {
    folder.join(DATABASE).is_file()
}

/// Copies all notes in `from` to `to`, and compares each copy with its original.
///
/// The database gets its name last, so [`has_notes`] is only true for `to` when
/// everything is there. A copy that was interrupted can be started again. After
/// an error `to` is as it was before. `from` always stays.
///
/// # Errors
///
/// [`StoreError::HasNotes`] if there are other notes in `to`,
/// [`StoreError::Damaged`] if the database is, and otherwise what went wrong
/// with reading or writing.
pub fn copy_notes(from: &Path, to: &Path, progress: impl FnMut(CopyProgress)) -> Result<()> {
    finish_database(&from.join(DATABASE))?;
    if has_notes(to) {
        // The last try may have ended just before the new folder was noted.
        return if hash_of(&from.join(DATABASE))? == hash_of(&to.join(DATABASE))? {
            Ok(())
        } else {
            Err(StoreError::HasNotes {
                path: to.to_owned(),
            })
        };
    }
    let mut copier = Copier {
        made: Vec::new(),
        progress,
        state: CopyProgress { done: 0, total: 0 },
    };
    let copied = copier.copy(from, to);
    if copied.is_err() {
        copier.undo();
    }
    copied
}

/// Removes the notes in `folder`, and the folder itself if nothing else is in it.
/// Files that Tars didn't make stay.
///
/// # Errors
///
/// If something could not be removed. It can be tried again.
pub fn remove_notes(folder: &Path) -> Result<()> {
    let gone = |path: PathBuf, removed: io::Result<()>| match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(StoreError::Remove { path, source }),
        Ok(()) => Ok(()),
    };
    // The database goes first. Without it nobody takes the rest for notes.
    let database = folder.join(DATABASE);
    gone(database.clone(), fs::remove_file(&database))?;
    for ending in BESIDE_DATABASE {
        let path = with_ending(&database, ending);
        gone(path.clone(), fs::remove_file(&path))?;
    }
    for name in FOLDERS.into_iter().chain([WEB, PRINTING]) {
        let path = folder.join(name);
        gone(path.clone(), fs::remove_dir_all(&path))?;
    }
    remove_if_empty(folder);
    Ok(())
}

/// Puts what is in the write-ahead log into the database itself.
fn finish_database(database: &Path) -> Result<()> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(database, flags)?;
    let is_busy: bool =
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    connection.close().map_err(|(_, error)| error)?;
    if is_busy {
        return Err(StoreError::InUse);
    }
    Ok(())
}

fn check_database(database: &Path) -> Result<()> {
    let connection = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let answer: String = connection.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    connection.close().map_err(|(_, error)| error)?;
    if answer == "ok" {
        Ok(())
    } else {
        Err(StoreError::Damaged)
    }
}

/// A file to copy, as a path inside of the folder with the notes.
struct Item {
    path: PathBuf,
    size: u64,
}

enum Made {
    File(PathBuf),
    Folder(PathBuf),
}

struct Copier<P> {
    made: Vec<Made>,
    progress: P,
    state: CopyProgress,
}

impl<P: FnMut(CopyProgress)> Copier<P> {
    fn copy(&mut self, from: &Path, to: &Path) -> Result<()> {
        let mut needed = Vec::new();
        for name in FOLDERS {
            list(from, Path::new(name), &mut needed)?;
        }
        let mut web = Vec::new();
        if let Err(error) = list(from, Path::new(WEB), &mut web) {
            tracing::warn!("what websites stored can't be listed: {error}");
            web.clear();
        }
        let database = from.join(DATABASE);
        let size = fs::metadata(&database).map_err(read_error(&database))?;
        self.state.total = needed
            .iter()
            .chain(&web)
            .map(|item| item.size)
            .sum::<u64>()
            .saturating_add(size.len());
        (self.progress)(self.state);

        self.make_folder(to)?;
        for item in &needed {
            self.copy_file(from, to, &item.path)?;
        }
        self.copy_web(from, to, &web);

        let unfinished = self.copy_unfinished(&database, &to.join(DATABASE))?;
        check_database(&unfinished)?;
        finish_file(&unfinished, &to.join(DATABASE))
    }

    /// Without this, websites in notes only ask to sign in again. So a file that
    /// a browser still holds must not stop the notes.
    fn copy_web(&mut self, from: &Path, to: &Path, items: &[Item]) {
        let before = self.made.len();
        for item in items {
            if let Err(error) = self.copy_file(from, to, &item.path) {
                tracing::warn!("what websites stored is left behind: {error}");
                let made = self.made.split_off(before);
                undo(made);
                return;
            }
        }
    }

    fn copy_file(&mut self, from: &Path, to: &Path, path: &Path) -> Result<()> {
        let goal = to.join(path);
        if let Some(folder) = goal.parent() {
            self.make_folder(folder)?;
        }
        let unfinished = self.copy_unfinished(&from.join(path), &goal)?;
        finish_file(&unfinished, &goal)
    }

    /// Copies a file under another name, and reads the copy again to compare it.
    fn copy_unfinished(&mut self, original: &Path, goal: &Path) -> Result<PathBuf> {
        let unfinished = with_ending(goal, UNFINISHED);
        let write = write_error(&unfinished);
        let mut source = fs::File::open(original).map_err(read_error(original))?;
        let mut copy = fs::File::create(&unfinished).map_err(&write)?;
        self.made.push(Made::File(unfinished.clone()));
        self.made.push(Made::File(goal.to_owned()));
        let mut hash = Sha256::new();
        let mut chunk = vec![0; 256 * 1024];
        loop {
            let length = source.read(&mut chunk).map_err(read_error(original))?;
            if length == 0 {
                break;
            }
            hash.update(&chunk[..length]);
            copy.write_all(&chunk[..length]).map_err(&write)?;
            self.state.done = self.state.done.saturating_add(length as u64);
            (self.progress)(self.state);
        }
        copy.sync_all().map_err(&write)?;
        drop(copy);
        if hash_of(&unfinished)? != <[u8; 32]>::from(hash.finalize()) {
            let source = io::Error::other("the copy is not the same as the original");
            return Err(write(source));
        }
        Ok(unfinished)
    }

    fn make_folder(&mut self, folder: &Path) -> Result<()> {
        if folder.is_dir() {
            return Ok(());
        }
        if let Some(parent) = folder.parent() {
            self.make_folder(parent)?;
        }
        fs::create_dir(folder).map_err(|source| StoreError::CreateFolder {
            path: folder.to_owned(),
            source,
        })?;
        self.made.push(Made::Folder(folder.to_owned()));
        Ok(())
    }

    fn undo(self) {
        undo(self.made);
    }
}

/// Removes what was made, the newest first, so that folders are empty by then.
fn undo(made: Vec<Made>) {
    for made in made.into_iter().rev() {
        match made {
            Made::File(path) => match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => tracing::warn!("part of a copy is left: {error}"),
            },
            Made::Folder(path) => remove_if_empty(&path),
        }
    }
}

fn remove_if_empty(folder: &Path) {
    match fs::remove_dir(folder) {
        Ok(()) => {}
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound
            ) => {}
        Err(error) => tracing::warn!("an empty folder is left: {error}"),
    }
}

/// Lists all files in the folder `path`, which may be missing.
fn list(root: &Path, path: &Path, items: &mut Vec<Item>) -> Result<()> {
    let folder = root.join(path);
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(read_error(&folder)(error)),
    };
    for entry in entries {
        let entry = entry.map_err(read_error(&folder))?;
        let path = path.join(entry.file_name());
        // This follows links, so that their content arrives.
        let about = fs::metadata(entry.path()).map_err(read_error(&entry.path()))?;
        if about.is_dir() {
            list(root, &path, items)?;
        } else {
            items.push(Item {
                path,
                size: about.len(),
            });
        }
    }
    Ok(())
}

/// Gives a complete file its name. An older copy of the same file is replaced.
fn finish_file(unfinished: &Path, goal: &Path) -> Result<()> {
    fs::rename(unfinished, goal).map_err(write_error(goal))
}

fn hash_of(path: &Path) -> Result<[u8; 32]> {
    let mut file = fs::File::open(path).map_err(read_error(path))?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 256 * 1024];
    loop {
        let length = file.read(&mut chunk).map_err(read_error(path))?;
        if length == 0 {
            return Ok(hash.finalize().into());
        }
        hash.update(&chunk[..length]);
    }
}

fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(ending);
    path.into()
}

fn read_error(path: &Path) -> impl Fn(io::Error) -> StoreError + use<> {
    let path = path.to_owned();
    move |source| StoreError::ReadFile {
        path: path.clone(),
        source,
    }
}

fn write_error(path: &Path) -> impl Fn(io::Error) -> StoreError + use<> {
    let path = path.to_owned();
    move |source| StoreError::WriteFile {
        path: path.clone(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use tars_core::{Block, NoteSummary, PageId, plain_text};

    use super::*;
    use crate::Database;

    const TEXT: &str = "नोट 🙂";

    /// Notes with a file of each kind. The database still has a log.
    fn notes(folder: &Path) -> (Database, PageId) {
        let mut database = Database::open(folder).unwrap();
        let note = NoteSummary::new(None);
        database
            .save_note(&note, &[Block::paragraph(TEXT)])
            .unwrap();
        for path in [
            "attachments/abc",
            "backdrops/फोटो.png",
            "backups/tars-1-v1.db",
            "web/EBWebView/Default/Cookies",
            "printing/note.html",
        ] {
            let path = folder.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, path.to_string_lossy().as_bytes()).unwrap();
        }
        (database, note.id)
    }

    fn text(folder: &Path, page: PageId) -> String {
        let database = Database::open(folder).unwrap();
        plain_text(&database.blocks(page).unwrap())
    }

    /// Every file and folder inside of `folder`.
    fn names(folder: &Path) -> Vec<String> {
        fn add(root: &Path, folder: &Path, names: &mut Vec<String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().to_string_lossy();
                names.push(name.replace('\\', "/"));
                if path.is_dir() {
                    add(root, &path, names);
                }
            }
        }
        let mut names = Vec::new();
        add(folder, folder, &mut names);
        names.sort();
        names
    }

    #[test]
    fn notes_move_with_everything_that_belongs_to_them() {
        let place = tempfile::tempdir().unwrap();
        let (from, to) = (place.path().join("old"), place.path().join("new/Tars"));
        let (database, page) = notes(&from);
        drop(database);
        fs::write(from.join("mine.txt"), "not from Tars").unwrap();

        let mut steps = Vec::new();
        copy_notes(&from, &to, |step| steps.push(step)).unwrap();
        assert_eq!(steps.first().unwrap().done, 0);
        let last = steps.last().unwrap();
        assert_eq!(last.done, last.total);
        assert_eq!(text(&to, page), TEXT);
        assert_eq!(text(&from, page), TEXT, "the old notes are still there");
        let copied = names(&to);
        for name in [
            "attachments/abc",
            "backdrops/फोटो.png",
            "backups/tars-1-v1.db",
            "web/EBWebView/Default/Cookies",
        ] {
            assert!(copied.iter().any(|copied| copied == name), "{name}");
            assert_eq!(
                fs::read(from.join(name)).unwrap(),
                fs::read(to.join(name)).unwrap()
            );
        }
        assert!(!copied.iter().any(|name| name.ends_with(UNFINISHED)));

        remove_notes(&from).unwrap();
        assert_eq!(names(&from), ["mine.txt"]);
        remove_notes(&from).unwrap();
        remove_notes(&to).unwrap();
        assert!(!to.exists(), "an empty folder goes too");
    }

    #[test]
    fn what_is_only_in_the_log_arrives() {
        let place = tempfile::tempdir().unwrap();
        let (from, to) = (place.path().join("old"), place.path().join("new"));
        let (database, page) = notes(&from);
        // As after a crash: the log was never put into the database.
        let crashed = place.path().join("crashed");
        fs::create_dir(&crashed).unwrap();
        for name in ["tars.db", "tars.db-wal"] {
            fs::copy(from.join(name), crashed.join(name)).unwrap();
        }
        assert!(fs::metadata(crashed.join("tars.db-wal")).unwrap().len() > 0);
        drop(database);
        copy_notes(&crashed, &to, |_| {}).unwrap();
        assert_eq!(text(&to, page), TEXT);
    }

    #[test]
    fn other_notes_are_never_replaced() {
        let place = tempfile::tempdir().unwrap();
        let (from, to) = (place.path().join("old"), place.path().join("new"));
        drop(notes(&from));
        let (database, page) = notes(&to);
        drop(database);
        let before = names(&to);
        let refused = copy_notes(&from, &to, |_| {});
        assert!(matches!(refused, Err(StoreError::HasNotes { .. })));
        assert_eq!(names(&to), before);
        assert_eq!(text(&to, page), TEXT);
    }

    #[test]
    fn a_copy_that_was_interrupted_can_be_started_again() {
        let place = tempfile::tempdir().unwrap();
        let (from, to) = (place.path().join("old"), place.path().join("new"));
        let (database, page) = notes(&from);
        drop(database);
        fs::create_dir_all(to.join("attachments")).unwrap();
        fs::write(to.join("attachments/abc.part"), "ha").unwrap();
        fs::write(to.join("tars.db.part"), "ha").unwrap();
        copy_notes(&from, &to, |_| {}).unwrap();
        assert!(!names(&to).iter().any(|name| name.ends_with(UNFINISHED)));
        // It may also have ended when everything was there.
        copy_notes(&from, &to, |_| {}).unwrap();
        assert_eq!(text(&to, page), TEXT);
    }

    #[test]
    fn after_an_error_nothing_has_changed() {
        let place = tempfile::tempdir().unwrap();
        let (from, to) = (place.path().join("old"), place.path().join("new"));
        drop(notes(&from));
        // The copy of this folder can't be made, because a file is in the way.
        fs::create_dir(&to).unwrap();
        fs::write(to.join("backups"), "a file").unwrap();
        assert!(copy_notes(&from, &to, |_| {}).is_err());
        assert_eq!(names(&to), ["backups"]);
        assert!(has_notes(&from));
    }

    #[test]
    fn a_damaged_database_is_not_moved() {
        let place = tempfile::tempdir().unwrap();
        let (from, to) = (place.path().join("old"), place.path().join("new"));
        drop(notes(&from));
        let mut bytes = fs::read(from.join(DATABASE)).unwrap();
        // The first page stays, so that it still opens.
        bytes[8192..].fill(7);
        fs::write(from.join(DATABASE), bytes).unwrap();
        assert!(copy_notes(&from, &to, |_| {}).is_err());
        assert!(!to.exists());
        assert!(has_notes(&from));
    }
}
