//! What Tars does outside of its windows: the tray, notifications, a key for
//! quick notes, and the spell checker. The app crate knows how Windows does
//! these. Without it, as in tests, Tars works without them.

use std::{ops::Range, rc::Rc};

use futures_channel::oneshot;
use gpui::{App, Entity, Global, QuitMode, SharedString};
use gpui_base::Root;
use tars_core::PageId;

use crate::{
    library::{Library, LibraryEvent, start_clock},
    main_window::{MainWindow, open_another_window},
    note_window,
    settings::Settings,
};

/// The folder for quick notes.
const QUICK_NOTES: &str = "Quick Notes";

pub struct Notice {
    pub title: SharedString,
    pub text: SharedString,
    /// Opens when the user clicks the notification.
    pub page: Option<PageId>,
}

/// What the user chose for things outside of the windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopOptions {
    pub has_tray: bool,
    /// Such as `win-shift-n`.
    pub quick_note_keys: Option<String>,
}

pub trait Desktop {
    fn notify(&self, notice: Notice);
    fn set_options(&self, options: &DesktopOptions);
    /// Finds the words that are not in a dictionary.
    fn check_spelling(&self, text: String) -> oneshot::Receiver<Vec<Range<usize>>>;
    fn spelling_suggestions(&self, word: String) -> oneshot::Receiver<Vec<String>>;
    fn learn_word(&self, word: String, for_good: bool);
}

/// What the user did outside of the windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopEvent {
    Open,
    QuickNote,
    Quit,
    /// A notification about this page was clicked.
    OpenPage(PageId),
    /// Another app has the keys for a quick note.
    KeysTaken,
}

struct Outside(Rc<dyn Desktop>);

impl Global for Outside {}

/// The notes, for as long as the app runs, even without a window.
struct Notes(Entity<Library>);

impl Global for Notes {}

/// Call before opening the first window.
pub fn set_desktop(cx: &mut App, desktop: Rc<dyn Desktop>) {
    cx.set_global(Outside(desktop));
}

pub(crate) fn desktop(cx: &App) -> Option<Rc<dyn Desktop>> {
    cx.try_global::<Outside>().map(|outside| outside.0.clone())
}

/// Keeps the notes when the last window closes, and starts what happens by
/// time.
pub(crate) fn keep(library: &Entity<Library>, cx: &mut App) {
    cx.set_global(Notes(library.clone()));
    start_clock(library, cx);
    if desktop(cx).is_none() {
        return;
    }
    let mut applied = None;
    apply(library.read(cx).settings().clone(), &mut applied, cx);
    cx.observe(library, move |library, cx| {
        apply(library.read(cx).settings().clone(), &mut applied, cx);
    })
    .detach();
    let weak = library.downgrade();
    cx.on_window_closed(move |cx, _| {
        let Some(library) = weak.upgrade().filter(|_| cx.windows().is_empty()) else {
            return;
        };
        let told = library.update(cx, |library, cx| {
            library.lock_all(cx);
            let told = library.settings().told_about_tray || !library.settings().stay_in_tray;
            library.update_settings(cx, |settings| {
                settings.told_about_tray |= settings.stay_in_tray
            });
            told
        });
        if !told {
            let notice = Notice {
                title: "Tars is still here".into(),
                text: "It stays beside the clock, for reminders and quick notes. Quit it from \
                       its menu there, or change this in the settings."
                    .into(),
                page: None,
            };
            notify(&library, notice, cx);
        }
    })
    .detach();
}

fn apply(settings: Settings, applied: &mut Option<DesktopOptions>, cx: &mut App) {
    let options = DesktopOptions {
        has_tray: settings.stay_in_tray,
        quick_note_keys: settings.quick_note_keys,
    };
    if applied.as_ref() == Some(&options) {
        return;
    }
    cx.set_quit_mode(if options.has_tray {
        QuitMode::Explicit
    } else {
        QuitMode::LastWindowClosed
    });
    if let Some(desktop) = desktop(cx) {
        desktop.set_options(&options);
    }
    *applied = Some(options);
}

/// Shows a notification of Windows, or one in the window without it.
pub(crate) fn notify(library: &Entity<Library>, notice: Notice, cx: &mut App) {
    match desktop(cx) {
        Some(desktop) => desktop.notify(notice),
        None => {
            let text = format!("{}: {}", notice.title, notice.text);
            library.update(cx, |_, cx| cx.emit(LibraryEvent::Notice(text.into())));
        }
    }
}

/// Answers what the user did outside of the windows.
pub fn handle_desktop_event(event: DesktopEvent, cx: &mut App) {
    let Some(library) = cx.try_global::<Notes>().map(|notes| notes.0.clone()) else {
        // There are no notes, only a window that says why.
        return cx.activate(true);
    };
    match event {
        DesktopEvent::Open => show_main_window(library, cx),
        DesktopEvent::QuickNote => quick_note(&library, cx),
        DesktopEvent::OpenPage(page) => {
            // The page may be gone by now.
            if library.read(cx).note(page).is_some() {
                note_window::show(&library, page, cx);
            } else {
                show_main_window(library, cx);
            }
        }
        DesktopEvent::KeysTaken => library.update(cx, |_, cx| {
            let text = "Another app already uses the keys for quick notes. You can choose others \
                        in the settings.";
            cx.emit(LibraryEvent::Notice(text.into()));
        }),
        DesktopEvent::Quit => cx.quit(),
    }
}

fn show_main_window(library: Entity<Library>, cx: &mut App) {
    let is_main = |root: &Root| root.view().clone().downcast::<MainWindow>().is_ok();
    let windows = cx.windows().into_iter();
    let mut windows = windows.filter_map(|window| window.downcast::<Root>());
    let main = windows.find(|window| {
        window
            .read_with(cx, |root, _| is_main(root))
            .unwrap_or(false)
    });
    match main {
        Some(main) => {
            // It can't be closed, as it was just found.
            main.update(cx, |_, window, _| window.activate_window())
                .ok();
        }
        None => open_another_window(library, cx),
    }
    cx.activate(true);
}

/// Opens the last quick note, or a new one.
pub(crate) fn quick_note(library: &Entity<Library>, cx: &mut App) {
    let page = library.update(cx, |library, cx| {
        let settings = library.settings();
        let last = settings
            .last_quick_note
            .filter(|_| !settings.quick_note_is_new);
        let last = last.filter(|page| library.note(*page).is_some_and(|note| note.is_listed()));
        if let Some(last) = last {
            return last;
        }
        let page = library.create_in_folder(QUICK_NOTES, cx);
        library.update_settings(cx, |settings| settings.last_quick_note = Some(page));
        page
    });
    note_window::show(library, page, cx);
    cx.activate(true);
}
