use std::{
    backtrace::Backtrace,
    fs, io,
    panic::{self, PanicHookInfo},
    path::{Path, PathBuf},
    process,
    time::{SystemTime, UNIX_EPOCH},
};

/// Saves a report in `directory` whenever Tars panics, then runs the previous hook.
///
/// Reports stay on this computer. A panic message can quote text from a note, so
/// it goes in the report but never in the log.
pub(crate) fn install_hook(directory: PathBuf) {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        match write_report(&directory, info) {
            Ok(path) => tracing::error!(report = %path.display(), "Tars crashed"),
            Err(error) => tracing::error!("Tars crashed and could not save a report: {error}"),
        }
        previous(info);
    }));
}

fn write_report(directory: &Path, info: &PanicHookInfo<'_>) -> io::Result<PathBuf> {
    fs::create_dir_all(directory)?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let path = directory.join(format!("crash-{millis}-{}.txt", process::id()));
    let report = format!(
        "Tars {} on {}\nThis report may contain text from a note.\n\n{info}\n\n{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        Backtrace::force_capture(),
    );
    fs::write(&path, report)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_leaves_a_report() {
        let directory = tempfile::tempdir().unwrap();
        let crashes = directory.path().join("crashes");
        install_hook(crashes.clone());

        let result = panic::catch_unwind(|| panic!("test panic"));
        assert!(result.is_err());

        let reports: Vec<_> = fs::read_dir(crashes).unwrap().collect();
        assert_eq!(reports.len(), 1);
        let report = fs::read_to_string(reports[0].as_ref().unwrap().path()).unwrap();
        assert!(report.contains("test panic"));
        assert!(report.contains("crash.rs"));
    }
}
