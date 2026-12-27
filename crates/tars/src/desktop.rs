//! Lets `tars_ui` use the tray, notifications and spell checker of Windows.

use std::{ops::Range, path::Path, rc::Rc};

use futures_channel::oneshot;
use gpui::App;
use tars_core::PageId;
use tars_system::{SpellChecker, Tray, TrayEvent};
use tars_ui::{Desktop, DesktopEvent, DesktopOptions, Notice};

struct Windows {
    tray: Tray,
    spelling: SpellChecker,
}

/// Tells copies of Tars apart by their notes.
pub(crate) fn name_of(folder: &Path) -> String {
    folder.to_string_lossy().to_lowercase()
}

/// Starts what runs outside of the windows. Tars also works without it.
pub(crate) fn start(folder: &Path, cx: &mut App) {
    let (send, events) = async_channel::unbounded();
    let tray = Tray::start(&name_of(folder), move |event| {
        // The other end is only gone when the app closes.
        send.try_send(event).ok();
    });
    let tray = match tray {
        Ok(tray) => tray,
        Err(error) => return tracing::error!("there is no icon in the tray: {error}"),
    };
    let spelling = match SpellChecker::start() {
        Ok(spelling) => spelling,
        Err(error) => return tracing::error!("spelling can't be checked: {error}"),
    };
    tars_ui::set_desktop(cx, Rc::new(Windows { tray, spelling }));
    cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            let event = match event {
                TrayEvent::Open => DesktopEvent::Open,
                TrayEvent::QuickNote => DesktopEvent::QuickNote,
                TrayEvent::Quit => DesktopEvent::Quit,
                TrayEvent::KeysTaken => DesktopEvent::KeysTaken,
                TrayEvent::Clicked(name) => match name.parse::<PageId>() {
                    Ok(page) => DesktopEvent::OpenPage(page),
                    Err(_) => DesktopEvent::Open,
                },
            };
            cx.update(|cx| tars_ui::handle_desktop_event(event, cx));
        }
    })
    .detach();
}

impl Desktop for Windows {
    fn notify(&self, notice: Notice) {
        let name = notice.page.map(String::from).unwrap_or_default();
        self.tray
            .notify(name, notice.title.to_string(), notice.text.to_string());
    }

    fn set_options(&self, options: &DesktopOptions) {
        self.tray.show_icon(options.has_tray);
        let keys = options.quick_note_keys.as_deref();
        let keys = keys.and_then(|keys| match keys.parse() {
            Ok(keys) => Some(keys),
            Err(error) => {
                tracing::warn!("the keys for quick notes do nothing: {error}");
                None
            }
        });
        self.tray.set_keys(keys);
    }

    fn check_spelling(&self, text: String) -> oneshot::Receiver<Vec<Range<usize>>> {
        let (send, answer) = oneshot::channel();
        // Nobody waits for the answer if the text has changed meanwhile.
        self.spelling
            .check(text, move |wrong| drop(send.send(wrong)));
        answer
    }

    fn spelling_suggestions(&self, word: String) -> oneshot::Receiver<Vec<String>> {
        let (send, answer) = oneshot::channel();
        self.spelling
            .suggest(word, move |words| drop(send.send(words)));
        answer
    }

    fn learn_word(&self, word: String, for_good: bool) {
        self.spelling.learn(word, for_good);
    }
}
