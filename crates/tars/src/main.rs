// Release builds must not open a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_paths;
mod crash;
#[cfg(windows)]
mod desktop;
mod logging;

use std::{
    cell::Cell,
    fs::{self, File, TryLockError},
    path::Path,
    process::ExitCode,
    rc::Rc,
};

use anyhow::{Context as _, Result};
use gpui::{App, QuitMode};
use gpui_kit_assets::AllAssets;
use tars_store::Store;
use tars_ui::Library;

use crate::app_paths::AppPaths;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            tracing::error!("stopped by an error: {error:#}");
            #[expect(clippy::print_stderr, reason = "logging may not have started")]
            {
                eprintln!("Tars stopped: {error:#}");
            }
            ExitCode::FAILURE
        }
    }
}

/// The notes, held open for as long as the app runs.
struct OpenNotes {
    store: Store,
    /// Keeps a second copy of Tars from opening the same notes.
    _lock: File,
}

fn run() -> Result<ExitCode> {
    let paths = AppPaths::resolve()?;
    // Held until the app exits, so that the last log lines reach the file.
    let _log_guard = logging::init(&paths.logs())?;
    crash::install_hook(paths.crashes());
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");

    let (notes, library) = match open_notes(paths.root()) {
        Ok(Opened::Here(notes, library)) => (Some(notes), Ok(*library)),
        #[cfg(windows)]
        Ok(Opened::Elsewhere) if tars_system::show_running(&desktop::name_of(paths.root())) => {
            tracing::info!("showed the copy that is already open");
            return Ok(ExitCode::SUCCESS);
        }
        Ok(Opened::Elsewhere) => (None, Err(anyhow::anyhow!("Tars is already open."))),
        Err(error) => (None, Err(error)),
    };
    let failed = Rc::new(Cell::new(false));
    gpui_platform::application()
        .with_assets(AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run({
            let failed = failed.clone();
            let folder = paths.root().to_owned();
            move |cx| start(library, &folder, failed, cx)
        });

    if let Some(notes) = notes {
        // The window queues its last changes while closing.
        notes
            .store
            .finish()
            .context("could not finish saving the notes")?;
    }
    tracing::info!("stopped");
    Ok(if failed.get() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

enum Opened {
    Here(OpenNotes, Box<Library>),
    /// Another copy of Tars has these notes open.
    Elsewhere,
}

fn open_notes(folder: &Path) -> Result<Opened> {
    fs::create_dir_all(folder).context("the notes folder could not be created")?;
    let lock = File::create(folder.join("tars.lock")).context("the notes folder is read-only")?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(Opened::Elsewhere),
        Err(TryLockError::Error(error)) => {
            return Err(error).context("the notes folder could not be locked");
        }
    }
    let store = Store::open(folder.to_owned())?;
    let library = Library::load(store.clone())?;
    let notes = OpenNotes { store, _lock: lock };
    Ok(Opened::Here(notes, Box::new(library)))
}

/// Web content on the clipboard, if there is any.
#[cfg(windows)]
fn web_content() -> Option<String> {
    let html = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get().html());
    match html {
        Ok(html) => Some(html),
        // This includes ordinary text, for which arboard has no error of its own.
        Err(error) => {
            tracing::debug!("could not read web content from the clipboard: {error}");
            None
        }
    }
}

#[cfg_attr(
    not(windows),
    expect(unused_variables, reason = "only Windows has a tray")
)]
fn start(library: Result<Library>, folder: &Path, failed: Rc<Cell<bool>>, cx: &mut App) {
    tars_ui::init(cx);
    #[cfg(windows)]
    tars_ui::set_html_reader(cx, web_content);
    let window = match library {
        Ok(library) => {
            #[cfg(windows)]
            desktop::start(folder, cx);
            tars_ui::open_main_window(library, cx)
        }
        Err(error) => {
            tracing::error!("could not open the notes: {error:#}");
            failed.set(true);
            tars_ui::open_startup_error(format!("{error:#}"), cx)
        }
    };
    cx.spawn(async move |cx| match window.await {
        Ok(_) => tracing::info!("window opened"),
        // Without a window nothing would ever close the app, so quit here.
        Err(error) => {
            tracing::error!("could not open a window: {error:#}");
            failed.set(true);
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
    cx.activate(true);
}
