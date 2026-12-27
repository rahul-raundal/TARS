//! The files that the user chose, wherever they are.

use std::{
    cell::RefCell,
    collections::HashMap,
    fs::{self, File},
    io::{Cursor, Read, Seek},
    path::{Path, PathBuf},
};

use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use zip::ZipArchive;

use crate::{Result, TransferError};

/// More files than any real export has.
const MOST_FILES: usize = 200_000;
/// A ZIP in a ZIP is unpacked into memory.
const LARGEST_ARCHIVE: u64 = 1 << 30;
const LARGEST_FILE: u64 = 1 << 30;

trait ReadSeek: Read + Seek {}

impl<T: Read + Seek> ReadSeek for T {}

type Archive = RefCell<ZipArchive<Box<dyn ReadSeek>>>;

/// Files by their path, with `/` between the parts.
#[derive(Default)]
pub(crate) struct Source {
    pub files: Vec<SourceFile>,
    archives: Vec<Archive>,
    by_path: HashMap<String, usize>,
}

pub(crate) struct SourceFile {
    pub path: String,
    pub modified: Option<Timestamp>,
    place: FilePlace,
}

enum FilePlace {
    Disk(PathBuf),
    Zip { archive: usize, index: usize },
}

impl SourceFile {
    pub(crate) fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// How paths are compared. Links don't always have the right capital letters.
pub(crate) fn path_key(path: &str) -> String {
    path.to_lowercase()
}

fn read_error(path: &Path) -> impl FnOnce(std::io::Error) -> TransferError {
    let path = path.to_owned();
    move |source| TransferError::Read { path, source }
}

/// Whether other apps keep it for themselves.
fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "__MACOSX" | "node_modules" | "Thumbs.db" | "desktop.ini"
        )
}

fn is_zip(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|end| end.eq_ignore_ascii_case("zip"))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Source {
    /// One folder and everything in it.
    pub(crate) fn folder(folder: &Path) -> Result<Self> {
        let mut source = Self::default();
        source.add_folder(folder, "")?;
        source.finish()
    }

    /// Files that were chosen one by one. A folder with the name of a page has
    /// what is inside that page.
    pub(crate) fn files(paths: &[PathBuf]) -> Result<Self> {
        let mut source = Self::default();
        for path in paths {
            let name = file_name(path);
            source.add_disk(path, name)?;
            if let Some(stem) = path.file_stem() {
                let inside = path.with_file_name(stem);
                if inside.is_dir() {
                    let stem = stem.to_string_lossy();
                    source.add_folder(&inside, &format!("{stem}/"))?;
                }
            }
        }
        source.finish()
    }

    pub(crate) fn zip(path: &Path) -> Result<Self> {
        let mut source = Self::default();
        let file = File::open(path).map_err(read_error(path))?;
        source.add_archive(Box::new(file), 0)?;
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_lowercase());
        source.without_wrapper(stem.as_deref().unwrap_or_default());
        source.finish()
    }

    fn finish(mut self) -> Result<Self> {
        self.files.sort_by(|a, b| a.path.cmp(&b.path));
        self.files.dedup_by(|a, b| a.path == b.path);
        let paths = self.files.iter().enumerate();
        self.by_path = paths
            .map(|(index, file)| (path_key(&file.path), index))
            .collect();
        if self.files.is_empty() {
            return Err(TransferError::Nothing);
        }
        Ok(self)
    }

    fn push(&mut self, file: SourceFile) -> Result<()> {
        if self.files.len() >= MOST_FILES {
            return Err(TransferError::TooLarge);
        }
        self.files.push(file);
        Ok(())
    }

    fn add_disk(&mut self, path: &Path, name: String) -> Result<()> {
        let details = fs::metadata(path).map_err(read_error(path))?;
        let modified = details.modified().ok();
        self.push(SourceFile {
            path: name,
            modified: modified.and_then(|time| Timestamp::try_from(time).ok()),
            place: FilePlace::Disk(path.to_owned()),
        })
    }

    fn add_folder(&mut self, folder: &Path, start: &str) -> Result<()> {
        let mut next = vec![(folder.to_owned(), start.to_owned())];
        while let Some((folder, start)) = next.pop() {
            for entry in fs::read_dir(&folder).map_err(read_error(&folder))? {
                let entry = entry.map_err(read_error(&folder))?;
                let path = entry.path();
                let name = file_name(&path);
                let kind = entry.file_type().map_err(read_error(&path))?;
                // A link could lead out of the folder, or back into it.
                if is_hidden(&name) || kind.is_symlink() {
                    continue;
                }
                if kind.is_dir() {
                    next.push((path, format!("{start}{name}/")));
                } else {
                    self.add_disk(&path, format!("{start}{name}"))?;
                }
            }
        }
        Ok(())
    }

    /// Large exports of Notion are ZIP files in a ZIP file.
    fn add_archive(&mut self, file: Box<dyn ReadSeek>, depth: usize) -> Result<()> {
        let mut archive = ZipArchive::new(file)?;
        let number = self.archives.len();
        let mut inner = Vec::new();
        for index in 0..archive.len() {
            let entry = archive.by_index_data(index)?;
            // This also leaves out paths that lead out of the archive.
            let Some(path) = entry.enclosed_name() else {
                continue;
            };
            let parts: Vec<_> = path
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            if entry.is_dir() || entry.is_symlink() || parts.iter().any(|part| is_hidden(part)) {
                continue;
            }
            let path = parts.join("/");
            if depth == 0 && is_zip(&path) {
                inner.push(index);
                continue;
            }
            let modified = entry.last_modified().and_then(|time| {
                let time = DateTime::new(
                    time.year().try_into().ok()?,
                    time.month().try_into().ok()?,
                    time.day().try_into().ok()?,
                    time.hour().try_into().ok()?,
                    time.minute().try_into().ok()?,
                    time.second().try_into().ok()?,
                    0,
                );
                TimeZone::system().to_timestamp(time.ok()?).ok()
            });
            self.push(SourceFile {
                path,
                modified,
                place: FilePlace::Zip {
                    archive: number,
                    index,
                },
            })?;
        }
        let mut unpacked = Vec::with_capacity(inner.len());
        for index in inner {
            unpacked.push(read_most(archive.by_index(index)?, LARGEST_ARCHIVE)?);
        }
        self.archives.push(RefCell::new(archive));
        for bytes in unpacked {
            self.add_archive(Box::new(Cursor::new(bytes)), depth + 1)?;
        }
        Ok(())
    }

    /// Takes away a folder that only holds everything else.
    fn without_wrapper(&mut self, stem: &str) {
        let top = |file: &SourceFile| file.path.split_once('/').map(|(top, _)| top.to_owned());
        let Some(first) = self.files.first().and_then(top) else {
            return;
        };
        let name = first.to_lowercase();
        let is_wrapper = name == stem || name.starts_with("export-");
        if is_wrapper
            && self
                .files
                .iter()
                .all(|file| top(file).as_ref() == Some(&first))
        {
            for file in &mut self.files {
                file.path.drain(..=first.len());
            }
        }
    }

    pub(crate) fn find(&self, path: &str) -> Option<usize> {
        self.by_path.get(&path_key(path)).copied()
    }

    pub(crate) fn read(&self, file: usize) -> Result<Vec<u8>> {
        let file = &self.files[file];
        let failed = || read_error(Path::new(&file.path));
        match &file.place {
            FilePlace::Disk(path) => {
                let opened = File::open(path).map_err(failed())?;
                read_most(opened, LARGEST_FILE)
            }
            FilePlace::Zip { archive, index } => {
                let mut archive = self.archives[*archive].borrow_mut();
                read_most(archive.by_index(*index)?, LARGEST_FILE)
            }
        }
    }
}

/// The size that a ZIP file claims to have can be wrong, so what comes out of
/// it is counted.
fn read_most(from: impl Read, most: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let count = from
        .take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(read_error(Path::new("a file")))?;
    if count as u64 > most {
        return Err(TransferError::TooLarge);
    }
    Ok(bytes)
}

/// Text of a file. Old Windows apps don't write UTF-8.
pub(crate) fn text_of(bytes: &[u8]) -> String {
    let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let (pairs, _) = bytes.as_chunks::<2>();
        let units: Vec<_> = pairs.iter().map(|pair| read(*pair)).collect();
        String::from_utf16_lossy(&units)
    };
    let text = match bytes {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => bytes.iter().copied().map(western).collect(),
        },
    };
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\0', "")
}

/// A letter in the encoding of Windows for western languages.
fn western(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => HIGH[usize::from(byte - 0x80)],
        byte => char::from(byte),
    }
}
