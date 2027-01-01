// Release builds must not open a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod crash;
#[cfg(windows)]
mod desktop;
mod logging;
mod place;
mod session;

use std::{
    env,
    fs::File,
    path::PathBuf,
    process::{Command, ExitCode},
    rc::Rc,
    sync::Arc,
};

use anyhow::{Context as _, Result};
use gpui::{App, QuitMode};
use gpui_kit_assets::AllAssets;
use tars_store::Store;
use tars_ui::{Library, WhyAsk};

use crate::{place::Home, session::Session};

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

/// What `start` shows first.
enum First {
    Notes(Box<Library>),
    Ask(WhyAsk),
    Move {
        from: PathBuf,
        to: PathBuf,
        lock: File,
    },
    Error(anyhow::Error),
}

fn run() -> Result<ExitCode> {
    let home = Arc::new(Home::resolve()?);
    // Held until the app exits, so that the last log lines reach the file.
    let _log_guard = logging::init(&home.logs())?;
    crash::install_hook(home.crashes());
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");

    let session = Rc::new(Session::new(home));
    let first = match session.first() {
        Ok(Some(first)) => first,
        // The copy that is already open was shown.
        Ok(None) => return Ok(ExitCode::SUCCESS),
        Err(error) => First::Error(error),
    };
    gpui_platform::application()
        .with_assets(AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run({
            let session = session.clone();
            move |cx| start(first, session, cx)
        });

    if let Some(notes) = session.notes.take() {
        // The window queues its last changes while closing.
        notes
            .store
            .finish()
            .context("could not finish saving the notes")?;
    }
    if session.restart.get() {
        // Everything is saved and the folder is unlocked, so the next copy can have it.
        let app = env::current_exe().context("could not find the app to start it again")?;
        Command::new(app)
            .spawn()
            .context("could not start the app again")?;
        tracing::info!("starting again");
    }
    tracing::info!("stopped");
    Ok(if session.failed.get() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

enum Opened {
    Here(Box<Library>),
    /// Another copy of Tars has these notes open.
    Elsewhere,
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

fn start(first: First, session: Rc<Session>, cx: &mut App) {
    tars_ui::init(cx);
    #[cfg(windows)]
    tars_ui::set_html_reader(cx, web_content);
    let window = match first {
        First::Notes(library) => session.show(*library, cx),
        First::Ask(why) => session.ask(why, cx),
        First::Move { from, to, lock } => session.move_notes(from, to, lock, cx),
        First::Error(error) => session.show_error(&error, cx),
    };
    session.watch(window, cx);
    cx.activate(true);
}
