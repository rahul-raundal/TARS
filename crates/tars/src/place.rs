//! Which folder holds the notes, and what is left to do with it.
//!
//! Tars has a home of its own, `%LOCALAPPDATA%\Tars`, for logs, crash reports and
//! `location.json`. That file says where the notes are. Without it they are in the
//! home itself, where every version kept them before the user could choose.

use std::{
    env,
    fs::{self, File, TryLockError},
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};
use tars_store::has_notes;
use tars_ui::FolderChoice;

/// The folder with the notes. Nothing is asked then, and they can't be moved.
const DATA_DIR_VARIABLE: &str = "TARS_DATA_DIR";
/// Another home, to try out choosing and moving without touching real notes.
const HOME_DIR_VARIABLE: &str = "TARS_HOME_DIR";

const LOCATION: &str = "location.json";
const LOCK: &str = "tars.lock";
/// The folder that Tars makes in one that has other files.
const OWN_FOLDER: &str = "Tars";

/// What is in `location.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Location {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<PathBuf>,
    /// Where the next start moves the notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moving_to: Option<PathBuf>,
    /// Where the notes were before. That copy is still to be removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    left: Option<PathBuf>,
}

/// What to do at the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    Notes(PathBuf),
    /// Tars was never used here.
    Unknown,
    /// The notes should be in this folder, but it has none.
    Missing(PathBuf),
    Move {
        from: PathBuf,
        to: PathBuf,
    },
}

pub(crate) struct Home {
    folder: PathBuf,
    /// From `TARS_DATA_DIR`.
    fixed: Option<PathBuf>,
    /// Held while `location.json` is changed.
    changing: Mutex<()>,
}

impl Home {
    pub(crate) fn resolve() -> Result<Self> {
        let variable = |name| {
            env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let fixed = variable(DATA_DIR_VARIABLE);
        let folder = match fixed.clone().or_else(|| variable(HOME_DIR_VARIABLE)) {
            Some(folder) => folder,
            None => dirs::data_local_dir()
                .context("the local app data folder was not found")?
                .join("Tars"),
        };
        Ok(Self::new(folder, fixed))
    }

    fn new(folder: PathBuf, fixed: Option<PathBuf>) -> Self {
        Self {
            folder,
            fixed,
            changing: Mutex::new(()),
        }
    }

    /// The folder that Tars suggests for notes.
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    pub(crate) const fn is_fixed(&self) -> bool {
        self.fixed.is_some()
    }

    pub(crate) fn logs(&self) -> PathBuf {
        self.folder.join("logs")
    }

    pub(crate) fn crashes(&self) -> PathBuf {
        self.folder.join("crashes")
    }

    pub(crate) fn find(&self) -> Result<Place> {
        if let Some(fixed) = &self.fixed {
            return Ok(Place::Notes(fixed.clone()));
        }
        let location = self.read()?;
        let Some(notes) = self.notes_of(&location) else {
            return Ok(Place::Unknown);
        };
        Ok(if !has_notes(&notes) {
            Place::Missing(notes)
        } else if let Some(to) = location.moving_to {
            Place::Move { from: notes, to }
        } else {
            Place::Notes(notes)
        })
    }

    fn notes_of(&self, location: &Location) -> Option<PathBuf> {
        let at_home = || has_notes(&self.folder).then(|| self.folder.clone());
        location.notes.clone().or_else(at_home)
    }

    /// Notes down that the notes in `folder` were opened. Call it once they exist,
    /// so that a folder without notes always means that they are missing.
    pub(crate) fn opened(&self, folder: &Path) -> Result<()> {
        if self.is_fixed() {
            return Ok(());
        }
        self.change(|location| {
            // Nothing to note down for those who never chose.
            if location.notes.is_some() || !is_same(folder, &self.folder) {
                location.notes = Some(folder.to_owned());
            }
        })
    }

    /// Notes down that the notes are now in `to`, and that `from` can go.
    pub(crate) fn moved(&self, from: &Path, to: &Path) -> Result<()> {
        self.change(|location| {
            *location = Location {
                notes: Some(to.to_owned()),
                moving_to: None,
                left: Some(from.to_owned()),
            };
        })
    }

    /// Lets the notes stay where they are.
    pub(crate) fn cancel_move(&self) -> Result<()> {
        self.change(|location| location.moving_to = None)
    }

    pub(crate) fn plan_move(&self, to: &Path) -> Result<()> {
        self.change(|location| location.moving_to = Some(to.to_owned()))
    }

    /// Removes the notes that were moved away. What can't be removed now is tried
    /// again at the next start.
    pub(crate) fn remove_old_notes(&self) -> Result<()> {
        let location = self.read()?;
        let Some(left) = location.left.clone() else {
            return Ok(());
        };
        let Some(notes) = self.notes_of(&location).filter(|notes| has_notes(notes)) else {
            bail!("the moved notes are missing, so the old ones stay");
        };
        if left.exists() && !is_same(&left, &notes) {
            // An older Tars may have opened them again.
            let Some(lock) = lock(&left)? else {
                bail!("the old notes are open");
            };
            tars_store::remove_notes(&left)?;
            drop(lock);
            fs::remove_file(left.join(LOCK)).context("could not remove the old lock")?;
            remove_if_empty(&left)?;
        }
        self.change(|location| location.left = None)
    }

    /// What Tars would do with a folder that the user chose.
    pub(crate) fn check(&self, chosen: &Path) -> Result<FolderChoice, String> {
        let inner = chosen.join(OWN_FOLDER);
        if has_notes(chosen) {
            return Ok(FolderChoice::HasNotes(chosen.to_owned()));
        }
        if has_notes(&inner) {
            return Ok(FolderChoice::HasNotes(inner));
        }
        for folder in [chosen, &inner] {
            let is_free = is_free(folder).map_err(|error| {
                tracing::warn!("a chosen folder can't be read: {error}");
                "Tars can't read this folder. Choose another one.".to_owned()
            })?;
            if is_free || is_same(folder, &self.folder) {
                can_write(chosen).map_err(|error| {
                    tracing::warn!("a chosen folder can't be used: {error}");
                    "Tars can't write in this folder. Choose another one.".to_owned()
                })?;
                return Ok(FolderChoice::Free(folder.to_owned()));
            }
        }
        Err(
            "This folder has other files in it, and so does its folder “Tars”. Choose \
             another one."
                .into(),
        )
    }

    /// Where the notes in `current` would go if the user chose `chosen`.
    pub(crate) fn check_move(&self, current: &Path, chosen: &Path) -> Result<PathBuf, String> {
        let to = match self.check(chosen)? {
            FolderChoice::Free(folder) => folder,
            FolderChoice::HasNotes(folder) if is_same(&folder, current) => {
                return Err("Your notes are already in this folder.".into());
            }
            FolderChoice::HasNotes(_) => {
                return Err(
                    "There are already other notes in this folder. Choose another \
                            one."
                        .into(),
                );
            }
        };
        if is_inside(&to, current) {
            return Err(
                "This folder is inside of the one with your notes. Choose another \
                        one."
                    .into(),
            );
        }
        let location = self.read().map_err(|error| {
            tracing::error!("could not read where the notes are: {error:#}");
            "Tars can't read where your notes are.".to_owned()
        })?;
        if location.left.is_some_and(|left| is_same(&left, &to)) {
            return Err(
                "Tars is still removing your old notes from this folder. Start Tars again, \
                 then try once more."
                    .into(),
            );
        }
        Ok(to)
    }

    fn read(&self) -> Result<Location> {
        match fs::read(self.folder.join(LOCATION)) {
            Ok(text) => serde_json::from_slice(&text)
                .with_context(|| format!("{LOCATION} is damaged, so Tars can't find your notes")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Location::default()),
            Err(error) => Err(error).with_context(|| format!("could not read {LOCATION}")),
        }
    }

    fn change(&self, change: impl FnOnce(&mut Location)) -> Result<()> {
        // It protects no data of its own, so a panic elsewhere did no harm.
        let _changing = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let before = self.read()?;
        let mut location = before.clone();
        change(&mut location);
        if location == before {
            return Ok(());
        }
        let save = || -> Result<()> {
            let text = serde_json::to_vec_pretty(&location)?;
            fs::create_dir_all(&self.folder)?;
            // Renaming replaces the old file at once, so it is never half-written.
            let unfinished = self.folder.join(format!("{LOCATION}.part"));
            let mut file = File::create(&unfinished)?;
            file.write_all(&text)?;
            file.sync_all()?;
            drop(file);
            fs::rename(unfinished, self.folder.join(LOCATION))?;
            Ok(())
        };
        save().with_context(|| format!("could not save {LOCATION}"))
    }
}

/// Keeps other copies of Tars out of a folder, until the file is dropped. `None`
/// if one has it open.
pub(crate) fn lock(folder: &Path) -> Result<Option<File>> {
    let lock = File::create(folder.join(LOCK)).context("the notes folder is read-only")?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => {
            Err(error).context("the notes folder could not be locked")
        }
    }
}

/// Whether nothing is in a folder, or it doesn't exist.
fn is_free(folder: &Path) -> io::Result<bool> {
    match fs::read_dir(folder) {
        Ok(entries) => {
            for entry in entries {
                if entry?.file_name() != LOCK {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

/// Tries it out in the nearest folder that exists.
fn can_write(folder: &Path) -> io::Result<()> {
    let Some(folder) = folder.ancestors().find(|folder| folder.is_dir()) else {
        return Err(io::ErrorKind::NotFound.into());
    };
    let path = folder.join(format!("tars-{}.part", std::process::id()));
    drop(File::create_new(&path)?);
    fs::remove_file(path)
}

/// The path as the disk has it, or as it is if there is no such folder.
fn real(path: &Path) -> PathBuf {
    for folder in path.ancestors() {
        if let Ok(real) = folder.canonicalize() {
            // Always fits, as `folder` comes from `path`.
            let rest = path.strip_prefix(folder).unwrap_or(Path::new(""));
            return if rest.as_os_str().is_empty() {
                real
            } else {
                real.join(rest)
            };
        }
    }
    path.to_owned()
}

fn is_same(one: &Path, other: &Path) -> bool {
    real(one) == real(other)
}

fn is_inside(inner: &Path, outer: &Path) -> bool {
    real(inner).starts_with(real(outer))
}

fn remove_if_empty(folder: &Path) -> Result<()> {
    match fs::remove_dir(folder) {
        Err(error)
            if !matches!(
                error.kind(),
                io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound
            ) =>
        {
            Err(error).context("could not remove the old folder")
        }
        Ok(()) | Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Disk {
        place: tempfile::TempDir,
        home: Home,
    }

    impl Disk {
        fn new() -> Self {
            let place = tempfile::tempdir().unwrap();
            let home = Home::new(place.path().join("home"), None);
            fs::create_dir_all(home.logs()).unwrap();
            Self { place, home }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.place.path().join(name)
        }

        fn with_notes(&self, name: &str) -> PathBuf {
            let folder = self.path(name);
            drop(tars_store::Database::open(&folder).unwrap());
            folder
        }

        /// What a start does with a move that was planned.
        fn move_notes(&self) {
            let Place::Move { from, to } = self.home.find().unwrap() else {
                panic!("no move was planned");
            };
            tars_store::copy_notes(&from, &to, |_| {}).unwrap();
            self.home.moved(&from, &to).unwrap();
        }
    }

    #[test]
    fn a_new_user_is_asked_and_the_answer_is_kept() {
        let disk = Disk::new();
        assert_eq!(disk.home.find().unwrap(), Place::Unknown);
        let notes = disk.with_notes("नोट 🙂");
        disk.home.opened(&notes).unwrap();
        assert_eq!(disk.home.find().unwrap(), Place::Notes(notes));
    }

    #[test]
    fn notes_from_before_stay_and_nothing_is_asked() {
        let disk = Disk::new();
        let notes = disk.with_notes("home");
        assert_eq!(disk.home.find().unwrap(), Place::Notes(notes.clone()));
        disk.home.opened(&notes).unwrap();
        assert!(!notes.join(LOCATION).exists());
    }

    #[test]
    fn a_folder_without_its_notes_is_missing_and_not_new() {
        let disk = Disk::new();
        let notes = disk.with_notes("notes");
        disk.home.opened(&notes).unwrap();
        fs::rename(&notes, disk.path("unplugged")).unwrap();
        assert_eq!(disk.home.find().unwrap(), Place::Missing(notes));
    }

    #[test]
    fn a_damaged_location_is_an_error() {
        let disk = Disk::new();
        fs::write(disk.home.folder().join(LOCATION), "{").unwrap();
        assert!(disk.home.find().is_err());
        assert!(disk.home.opened(&disk.path("other")).is_err());
    }

    #[test]
    fn notes_move_away_from_home_and_back() {
        let disk = Disk::new();
        let first = disk.with_notes("home");
        let chosen = disk.path("chosen");
        fs::create_dir(&chosen).unwrap();
        fs::write(chosen.join("other.txt"), "").unwrap();

        let to = disk.home.check_move(&first, &chosen).unwrap();
        assert_eq!(to, chosen.join("Tars"));
        disk.home.plan_move(&to).unwrap();
        disk.move_notes();
        assert!(
            has_notes(&first),
            "the old notes stay until the new ones open"
        );
        disk.home.remove_old_notes().unwrap();
        assert!(!has_notes(&first) && disk.home.logs().is_dir());
        assert_eq!(disk.home.find().unwrap(), Place::Notes(to.clone()));

        // The home isn't empty, but it is the usual folder.
        assert_eq!(disk.home.check_move(&to, &first).unwrap(), first);
        disk.home.plan_move(&first).unwrap();
        disk.move_notes();
        disk.home.remove_old_notes().unwrap();
        assert_eq!(disk.home.find().unwrap(), Place::Notes(first));
        assert!(!to.exists() && chosen.join("other.txt").exists());
    }

    #[test]
    fn a_move_can_be_cancelled() {
        let disk = Disk::new();
        let notes = disk.with_notes("home");
        disk.home.plan_move(&disk.path("new")).unwrap();
        disk.home.cancel_move().unwrap();
        assert_eq!(disk.home.find().unwrap(), Place::Notes(notes));
    }

    #[test]
    fn old_notes_stay_while_the_new_ones_are_missing_or_they_are_open() {
        let disk = Disk::new();
        let (old, new) = (disk.with_notes("old"), disk.path("new"));
        disk.home.moved(&old, &new).unwrap();
        assert!(disk.home.remove_old_notes().is_err());
        assert!(has_notes(&old));

        disk.with_notes("new");
        let open = lock(&old).unwrap().unwrap();
        assert!(disk.home.remove_old_notes().is_err());
        assert!(has_notes(&old));
        // Until they are gone, nothing can move there.
        assert!(disk.home.check_move(&new, &old).is_err());
        drop(open);
        disk.home.remove_old_notes().unwrap();
        assert!(!old.exists());
    }

    #[test]
    fn the_folder_in_use_is_never_removed() {
        let disk = Disk::new();
        let notes = disk.with_notes("notes");
        disk.home
            .moved(&disk.path("NOTES/../notes"), &notes)
            .unwrap();
        disk.home.remove_old_notes().unwrap();
        assert!(has_notes(&notes));
    }

    #[test]
    fn chosen_folders_are_checked() {
        let disk = Disk::new();
        let free = disk.path("free");
        fs::create_dir(&free).unwrap();
        let free_choice = Ok(FolderChoice::Free(free.clone()));
        assert_eq!(disk.home.check(&free), free_choice);
        assert_eq!(fs::read_dir(&free).unwrap().count(), 0);

        let notes = disk.with_notes("full/Tars");
        let found = Ok(FolderChoice::HasNotes(notes.clone()));
        assert_eq!(disk.home.check(&disk.path("full")), found);
        assert_eq!(disk.home.check(&notes), found);
        assert!(disk.home.check_move(&notes, &disk.path("full")).is_err());
        assert!(disk.home.check_move(&free, &notes).is_err());
        // This one is inside of the notes that would move.
        fs::create_dir(notes.join("attachments")).unwrap();
        let inside = disk.home.check_move(&notes, &notes.join("attachments"));
        assert!(inside.is_err());

        fs::create_dir_all(disk.path("taken/Tars")).unwrap();
        fs::write(disk.path("taken/Tars/other.txt"), "").unwrap();
        assert!(disk.home.check(&disk.path("taken")).is_err());
    }
}
