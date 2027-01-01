use std::{io, path::PathBuf};

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the database could not be read or written")]
    Sqlite(#[from] rusqlite::Error),
    #[error("could not create {path}")]
    CreateFolder { path: PathBuf, source: io::Error },
    #[error("could not read {path}")]
    ReadFile { path: PathBuf, source: io::Error },
    #[error("could not save a file in {path}")]
    WriteFile { path: PathBuf, source: io::Error },
    #[error("could not remove {path}")]
    Remove { path: PathBuf, source: io::Error },
    #[error("there are already other notes in {path}")]
    HasNotes { path: PathBuf },
    #[error("another program is using the notes")]
    InUse,
    #[error("these notes were saved by a newer version of Tars. Update Tars to open them")]
    NewerDatabase { found: usize, supported: usize },
    #[error("the backup made before updating the database is damaged, so nothing was changed")]
    BackupDamaged,
    #[error("updating the database would have broken links between notes, so nothing was changed")]
    BrokenReferences,
    #[error("a stored setting is not valid")]
    Setting(#[from] serde_json::Error),
    #[error("the note is locked")]
    Locked,
    #[error(transparent)]
    CannotLock(#[from] crate::CannotLock),
    #[error("some saved data is damaged")]
    Damaged,
    #[error("the system has no random numbers for a key")]
    Random,
    #[error("could not start the storage thread")]
    Thread(#[source] io::Error),
    #[error("storage has stopped")]
    Stopped,
}
