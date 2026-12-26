use std::{fs, path::Path};

use anyhow::{Context as _, Result};
use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};
use tracing_subscriber::{EnvFilter, Layer as _, fmt, prelude::*};

const FILTER_VARIABLE: &str = "TARS_LOG";
const DAYS_TO_KEEP: usize = 7;

/// Writes logs to a daily file, and to the terminal in debug builds.
///
/// Set `TARS_LOG` to change the detail, for example `TARS_LOG=debug`. Log lines
/// are written when the returned guard is dropped, so hold it until exit.
pub(crate) fn init(directory: &Path) -> Result<WorkerGuard> {
    fs::create_dir_all(directory)
        .with_context(|| format!("could not create {}", directory.display()))?;
    let file = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("tars")
        .filename_suffix("log")
        .max_log_files(DAYS_TO_KEEP)
        .build(directory)
        .context("could not open the log file")?;
    let (file, guard) = tracing_appender::non_blocking(file);

    let filter =
        EnvFilter::try_from_env(FILTER_VARIABLE).unwrap_or_else(|_| EnvFilter::new("info"));
    let terminal = cfg!(debug_assertions).then(|| fmt::layer().with_writer(std::io::stderr));
    tracing_subscriber::registry()
        .with(
            fmt::layer()
                .with_ansi(false)
                .with_writer(file)
                .and_then(terminal)
                .with_filter(filter),
        )
        .try_init()
        .context("could not start logging")?;
    Ok(guard)
}
