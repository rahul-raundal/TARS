//! The folder with pictures and other files.

use std::{
    fs,
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
};

use sha2::{Digest as _, Sha256};
use tars_core::{FileHash, StoredFile};

use crate::{Result, StoreError, relocate::ATTACHMENTS};

/// The attachments folder. Files are named by their content, so the same file
/// is only stored once, and a stored file never changes.
#[derive(Debug, Clone)]
pub struct Files {
    folder: Arc<Path>,
}

impl Files {
    /// The attachments of the notes in `data_folder`.
    pub fn new(data_folder: &Path) -> Self {
        Self {
            folder: data_folder.join(ATTACHMENTS).into(),
        }
    }

    /// Where a file is, or would be if it is missing.
    pub fn path(&self, hash: &FileHash) -> PathBuf {
        self.folder.join(hash.as_str())
    }

    /// Copies a file into the folder. Reads all of it, so call it off the UI
    /// thread, and then tell the database with
    /// [`Database::add_attachment`](crate::Database::add_attachment).
    pub fn add(&self, path: &Path) -> Result<StoredFile> {
        let name = path
            .file_name()
            .map_or_else(|| "file".into(), |name| name.to_string_lossy());
        let read = |source| StoreError::ReadFile {
            path: path.to_owned(),
            source,
        };
        let mut file = fs::File::open(path).map_err(read)?;
        self.write(&name, |chunk| file.read(chunk).map_err(read))
    }

    /// Like [`Self::add`], for a file that is already in memory.
    pub fn add_bytes(&self, name: &str, mut bytes: &[u8]) -> Result<StoredFile> {
        self.write(name, |chunk| {
            bytes.read(chunk).map_err(|source| StoreError::WriteFile {
                path: self.folder.to_path_buf(),
                source,
            })
        })
    }

    fn write(
        &self,
        name: &str,
        mut next: impl FnMut(&mut [u8]) -> Result<usize>,
    ) -> Result<StoredFile> {
        fs::create_dir_all(&self.folder).map_err(|source| StoreError::CreateFolder {
            path: self.folder.to_path_buf(),
            source,
        })?;
        let write = |source| StoreError::WriteFile {
            path: self.folder.to_path_buf(),
            source,
        };
        // It only gets its real name once all of it is there.
        let mut copy = tempfile::NamedTempFile::new_in(&self.folder).map_err(write)?;
        let mut hash = Sha256::new();
        let mut size = 0;
        let mut chunk = vec![0; 64 * 1024];
        loop {
            let length = next(&mut chunk)?;
            if length == 0 {
                break;
            }
            hash.update(&chunk[..length]);
            copy.write_all(&chunk[..length]).map_err(write)?;
            size += length as u64;
        }
        copy.as_file().sync_all().map_err(write)?;
        let name_on_disk: String = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let hash: FileHash = name_on_disk
            .parse()
            .map_err(|_| write(io::Error::other("the file's name could not be worked out")))?;
        match copy.persist_noclobber(self.path(&hash)) {
            Ok(_) => {}
            // The same content is there already.
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(write(error.error)),
        }
        Ok(StoredFile {
            hash,
            name: name.into(),
            size,
        })
    }

    /// Removes a file. One that is already gone is fine.
    pub(crate) fn remove(&self, hash: &FileHash) -> io::Result<()> {
        match fs::remove_file(self.path(hash)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            Ok(()) | Err(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_content_is_stored_once() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::new(folder.path());
        let source = folder.path().join("फोटो 🙂.png");
        fs::write(&source, "content").unwrap();
        let first = files.add(&source).unwrap();
        let second = files.add_bytes("other.png", b"content").unwrap();
        assert_eq!(first.name.as_ref(), "फोटो 🙂.png");
        assert_eq!(first.size, 7);
        assert_eq!(first.hash, second.hash);
        assert_eq!(fs::read(files.path(&first.hash)).unwrap(), b"content");
        let count = fs::read_dir(folder.path().join("attachments"))
            .unwrap()
            .count();
        assert_eq!(count, 1, "nothing half-written is left behind");
        files.remove(&first.hash).unwrap();
        files.remove(&first.hash).unwrap();
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::new(folder.path());
        assert!(matches!(
            files.add(&folder.path().join("nothing")),
            Err(StoreError::ReadFile { .. })
        ));
    }
}
