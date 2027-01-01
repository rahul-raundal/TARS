//! One run of the app: which notes are open, and how they came to be.

use std::{
    cell::{Cell, RefCell},
    fs::{self, File},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

use anyhow::{Context as _, Result};
use gpui::{App, AppContext as _, SharedString, Task};
use tars_store::{CopyProgress, Store};
use tars_ui::{FolderChoice, Library, NotesFolder, OpenWindow, WhyAsk};

use crate::{
    First, OpenNotes, Opened,
    place::{self, Home, Place},
};

pub(crate) struct Session {
    home: Arc<Home>,
    pub(crate) notes: RefCell<Option<OpenNotes>>,
    pub(crate) failed: Cell<bool>,
    /// Start again after this run has ended.
    pub(crate) restart: Cell<bool>,
}

impl Session {
    pub(crate) const fn new(home: Arc<Home>) -> Self {
        Self {
            home,
            notes: RefCell::new(None),
            failed: Cell::new(false),
            restart: Cell::new(false),
        }
    }

    /// Opens the notes if it is clear where they are. `None` if another copy of
    /// Tars has them, which is shown instead.
    pub(crate) fn first(&self) -> Result<Option<First>> {
        let (folder, first) = match self.home.find()? {
            Place::Unknown => return Ok(Some(First::Ask(WhyAsk::FirstStart))),
            Place::Missing(folder) => return Ok(Some(First::Ask(WhyAsk::Missing(folder)))),
            Place::Notes(folder) => match self.open(&folder)? {
                Opened::Here(library) => (folder, Some(First::Notes(library))),
                Opened::Elsewhere => (folder, None),
            },
            Place::Move { from, to } => {
                let lock = place::lock(&from)?;
                let folder = from.clone();
                (folder, lock.map(|lock| First::Move { from, to, lock }))
            }
        };
        if first.is_none() {
            show_running(&folder)?;
        }
        Ok(first)
    }

    /// Opens the notes in `folder`, which makes them if there are none.
    fn open(&self, folder: &Path) -> Result<Opened> {
        fs::create_dir_all(folder).context("the notes folder could not be created")?;
        let Some(lock) = place::lock(folder)? else {
            return Ok(Opened::Elsewhere);
        };
        let store = Store::open(folder.to_owned())?;
        let library = Library::load(store.clone())?;
        self.home.opened(folder)?;
        *self.notes.borrow_mut() = Some(OpenNotes { store, _lock: lock });
        Ok(Opened::Here(Box::new(library)))
    }

    fn open_here(&self, folder: &Path) -> Result<Library> {
        match self.open(folder)? {
            Opened::Here(library) => Ok(*library),
            Opened::Elsewhere => anyhow::bail!("Tars is already open."),
        }
    }

    /// Opens the window with the notes, and starts what runs beside it.
    pub(crate) fn show(self: &Rc<Self>, library: Library, cx: &mut App) -> OpenWindow {
        #[cfg(windows)]
        if let Some(notes) = &*self.notes.borrow() {
            crate::desktop::start(notes.store.folder(), cx);
        }
        if !self.home.is_fixed() {
            tars_ui::set_notes_folder(cx, self.clone());
            let home = self.home.clone();
            cx.background_spawn(async move {
                if let Err(error) = home.remove_old_notes() {
                    tracing::warn!("the old notes could not be removed yet: {error:#}");
                }
            })
            .detach();
        }
        tars_ui::open_main_window(library, cx)
    }

    pub(crate) fn show_error(&self, error: &anyhow::Error, cx: &mut App) -> OpenWindow {
        tracing::error!("could not open the notes: {error:#}");
        self.failed.set(true);
        tars_ui::open_startup_error(format!("{error:#}"), cx)
    }

    /// Asks which folder to use.
    pub(crate) fn ask(self: &Rc<Self>, why: WhyAsk, cx: &mut App) -> OpenWindow {
        let suggested = match &why {
            WhyAsk::FirstStart => Some(self.home.folder()),
            WhyAsk::Missing(_) => None,
        };
        let session = self.clone();
        let open = move |folder: PathBuf, cx: &mut App| {
            let window = match session.open_here(&folder) {
                Ok(library) => session.show(library, cx),
                Err(error) => {
                    tracing::error!("could not open the chosen folder: {error:#}");
                    let why = format!("Tars can't use this folder: {error:#}");
                    return Task::ready(Err(SharedString::from(why)));
                }
            };
            cx.spawn(async move |_| match window.await {
                Ok(_) => Ok(()),
                Err(error) => {
                    tracing::error!("could not open a window: {error:#}");
                    Err("The window could not be opened.".into())
                }
            })
        };
        tars_ui::open_folder_window(why, suggested, self.clone(), Rc::new(open), cx)
    }

    /// Moves the notes, and then opens them. They stay where they are if that
    /// doesn't work.
    pub(crate) fn move_notes(
        self: &Rc<Self>,
        from: PathBuf,
        to: PathBuf,
        lock: File,
        cx: &mut App,
    ) -> OpenWindow {
        let percent = Arc::new(AtomicU8::new(0));
        let window = tars_ui::open_moving_window(&to, percent.clone(), cx);
        let home = self.home.clone();
        let copied = cx.background_spawn({
            let (from, to) = (from.clone(), to.clone());
            async move {
                tars_store::copy_notes(&from, &to, |progress| {
                    percent.store(percent_of(progress), Ordering::Relaxed);
                })?;
                // From here on the copy counts.
                home.moved(&from, &to)
            }
        });
        let session = self.clone();
        cx.spawn(async move |cx| {
            let progress = window.await?;
            let copied = copied.await;
            // Opening the notes takes the lock again.
            drop(lock);
            let window = cx.update(|cx| session.show_moved(&from, &to, copied, cx));
            let window = window.await?;
            // Closed last, as Tars ends without a window. The user may have
            // closed it already.
            progress
                .update(cx, |_, window, _| window.remove_window())
                .ok();
            Ok(window)
        })
    }

    fn show_moved(
        self: &Rc<Self>,
        from: &Path,
        to: &Path,
        copied: Result<()>,
        cx: &mut App,
    ) -> OpenWindow {
        let failed = match copied {
            Ok(()) => {
                tracing::info!("the notes were moved");
                None
            }
            Err(error) => {
                tracing::error!("the notes could not be moved: {error:#}");
                if let Err(error) = self.home.cancel_move() {
                    return self.show_error(&error, cx);
                }
                Some(SharedString::from(format!("{error:#}.")))
            }
        };
        let folder = if failed.is_some() { from } else { to };
        let window = match self.open_here(folder) {
            Ok(library) => self.show(library, cx),
            Err(error) => return self.show_error(&error, cx),
        };
        cx.spawn(async move |cx| {
            let window = window.await?;
            if let Some(why) = failed {
                cx.update(|cx| tars_ui::tell_move_failed(window, why, cx));
            }
            Ok(window)
        })
    }

    /// Ends the app if its first window can't be opened.
    pub(crate) fn watch(self: &Rc<Self>, window: OpenWindow, cx: &App) {
        let session = self.clone();
        cx.spawn(async move |cx| match window.await {
            Ok(_) => tracing::info!("window opened"),
            // Without a window nothing would ever close the app, so quit here.
            Err(error) => {
                tracing::error!("could not open a window: {error:#}");
                session.failed.set(true);
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    }
}

impl NotesFolder for Session {
    fn check(&self, chosen: &Path) -> Result<FolderChoice, SharedString> {
        Ok(self.home.check(chosen)?)
    }

    fn check_move(&self, chosen: &Path) -> Result<PathBuf, SharedString> {
        let notes = self.notes.borrow();
        let notes = notes.as_ref().ok_or("No notes are open.")?;
        Ok(self.home.check_move(notes.store.folder(), chosen)?)
    }

    fn move_at_restart(&self, folder: &Path) -> Result<(), SharedString> {
        self.home.plan_move(folder).map_err(|error| {
            tracing::error!("could not plan to move the notes: {error:#}");
            SharedString::from(format!("The notes can't be moved: {error:#}."))
        })?;
        self.restart.set(true);
        Ok(())
    }
}

/// Shows the copy of Tars that has these notes open.
fn show_running(folder: &Path) -> Result<()> {
    #[cfg(windows)]
    if tars_system::show_running(&crate::desktop::name_of(folder)) {
        tracing::info!("showed the copy that is already open");
        return Ok(());
    }
    anyhow::bail!("Tars is already open in {}.", folder.display())
}

fn percent_of(progress: CopyProgress) -> u8 {
    let percent = progress.done.saturating_mul(100) / progress.total.max(1);
    u8::try_from(percent).unwrap_or(100).min(100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_percentage_is_never_over_100() {
        let percent = |done, total| percent_of(CopyProgress { done, total });
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(9, 3), 100);
    }
}
