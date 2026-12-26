use std::{
    env,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};

/// Overrides the data folder, so development and tests never touch real notes.
const DATA_DIR_VARIABLE: &str = "TARS_DATA_DIR";

/// Where Tars keeps its files. On Windows this is `%LOCALAPPDATA%\Tars`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppPaths {
    root: PathBuf,
}

impl AppPaths {
    pub(crate) fn resolve() -> Result<Self> {
        let root = match env::var_os(DATA_DIR_VARIABLE).filter(|value| !value.is_empty()) {
            Some(path) => PathBuf::from(path),
            None => dirs::data_local_dir()
                .context("the local app data folder was not found")?
                .join("Tars"),
        };
        Ok(Self { root })
    }

    /// The folder that holds the database.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub(crate) fn crashes(&self) -> PathBuf {
        self.root.join("crashes")
    }
}
