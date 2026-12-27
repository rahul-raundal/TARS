//! The user's own pictures for the glass look. They are kept beside the notes,
//! so they stay when the first file is moved or deleted.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use gpui::{AppContext as _, Context, Task};
use tars_editor::Failure;

use super::Library;

/// The folder with pictures, in the folder of the notes.
const FOLDER: &str = "backdrops";

pub(crate) fn backdrops_folder(notes: &Path) -> PathBuf {
    notes.join(FOLDER)
}

/// Where a picture is, unless its name points outside of the folder.
pub(crate) fn backdrop_path(notes: &Path, name: &str) -> Option<PathBuf> {
    let is_plain = Path::new(name)
        .file_name()
        .is_some_and(|plain| plain == name);
    is_plain.then(|| backdrops_folder(notes).join(name))
}

fn names(folder: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    match fs::read_dir(folder) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                if entry.file_type()?.is_file()
                    && let Ok(name) = entry.file_name().into_string()
                {
                    names.push(name);
                }
            }
        }
        // It is made with the first picture.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    names.sort_unstable_by_key(|name| name.to_lowercase());
    Ok(names)
}

/// Copies a picture into the folder, and says what it is called there.
fn keep(folder: &Path, picture: &Path) -> io::Result<String> {
    fs::create_dir_all(folder)?;
    let part = |part: Option<&std::ffi::OsStr>| {
        part.map(|part| part.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let (name, kind) = (part(picture.file_stem()), part(picture.extension()));
    let mut source = fs::File::open(picture)?;
    for number in 1.. {
        let number = if number == 1 {
            String::new()
        } else {
            format!(" {number}")
        };
        let name = format!("{name}{number}.{kind}");
        // Never writes over a picture that is there.
        match fs::File::create_new(folder.join(&name)) {
            Ok(mut copy) => {
                if let Err(error) = io::copy(&mut source, &mut copy) {
                    // Half a picture is of no use.
                    drop(copy);
                    fs::remove_file(folder.join(&name))?;
                    return Err(error);
                }
                return Ok(name);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

impl Library {
    /// The names of the user's own pictures.
    pub(crate) fn backdrops(&self, cx: &Context<Self>) -> Task<Vec<String>> {
        let folder = backdrops_folder(self.store.folder());
        cx.background_spawn(async move {
            names(&folder).unwrap_or_else(|error| {
                tracing::error!("could not list the background pictures: {error}");
                Vec::new()
            })
        })
    }

    /// Keeps a copy of a picture. Gives its name.
    pub(crate) fn add_backdrop(
        &self,
        picture: PathBuf,
        cx: &Context<Self>,
    ) -> Task<Result<String, Failure>> {
        let folder = backdrops_folder(self.store.folder());
        cx.background_spawn(async move {
            // Read once, so that something else is refused before it's copied.
            if let Err(error) = tars_media::thumbnail(&picture, 8) {
                tracing::warn!("could not read a background picture: {error}");
                return Err("Tars can't read this picture.".into());
            }
            keep(&folder, &picture).map_err(|error| {
                tracing::error!("could not keep a background picture: {error}");
                "The picture could not be copied.".into()
            })
        })
    }

    pub(crate) fn remove_backdrop(&self, name: &str, cx: &Context<Self>) -> Task<()> {
        let path = backdrop_path(self.store.folder(), name);
        cx.background_spawn(async move {
            if let Some(path) = path
                && let Err(error) = fs::remove_file(path)
            {
                tracing::error!("could not remove a background picture: {error}");
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_copied_and_never_replaced() {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("backdrops");
        assert!(names(&folder).unwrap().is_empty());
        let picture = place.path().join("Lake.png");
        fs::write(&picture, "one").unwrap();
        assert_eq!(keep(&folder, &picture).unwrap(), "Lake.png");
        fs::write(&picture, "two").unwrap();
        assert_eq!(keep(&folder, &picture).unwrap(), "Lake 2.png");
        assert_eq!(names(&folder).unwrap(), ["Lake 2.png", "Lake.png"]);
        assert_eq!(fs::read(folder.join("Lake.png")).unwrap(), b"one");
    }

    #[test]
    fn a_name_never_leads_out_of_the_folder() {
        let notes = Path::new("notes");
        assert!(backdrop_path(notes, "Lake.png").is_some());
        for name in ["../tars.db", "..", "", "a/b.png", "/b.png"] {
            assert_eq!(backdrop_path(notes, name), None, "{name}");
        }
    }
}
