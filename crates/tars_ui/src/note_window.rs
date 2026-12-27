use gpui::{
    App, Bounds, Context, Entity, FocusHandle, MouseButton, NavigationDirection, Subscription,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use gpui_base::Root;
use gpui_component::{
    ActiveTheme as _, TitleBar, WindowExt as _, notification::Notification, v_flex,
};
use tars_core::{PageId, PageLink};

use crate::{
    actions::{
        self, CloseTab, CopyPageLink, FindInPage, GoBack, GoForward, GoUp, OpenPageOptions,
        OpenSettings,
    },
    history::History,
    library::{Library, LibraryEvent},
    note_pane::{FocusOnOpen, NotePane, NotePaneEvent},
    settings_view, theme,
};

/// A window with one note and nothing else.
struct NoteWindow {
    library: Entity<Library>,
    note: Entity<NotePane>,
    history: History,
    focus: FocusHandle,
    _subscriptions: [Subscription; 4],
}

impl NoteWindow {
    fn new(
        library: Entity<Library>,
        page: PageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let note = cx.new(|cx| NotePane::new(library.clone(), window, cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let subscriptions = [
            cx.observe_in(&library, window, |this, _, window, cx| {
                this.update_title(window, cx);
            }),
            cx.subscribe_in(&note, window, |this, _, event, window, cx| match event {
                NotePaneEvent::OpenPage(link) => this.open(*link, window, cx),
                // There are no tabs here either.
                NotePaneEvent::OpenPageInTab(link) => open(this.library.clone(), link.page, cx),
                // There is no list of notes here.
                NotePaneEvent::OpenTag(_) => {}
                // A window of its own has no list for the new note.
                NotePaneEvent::UseTemplate(_) => {}
            }),
            show_problems(&library, window, cx),
            cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx)),
        ];
        save_when_closed(&note, window, cx);
        let mut this = Self {
            library,
            note,
            history: History::default(),
            focus,
            _subscriptions: subscriptions,
        };
        this.open(PageLink::page(page), window, cx);
        this
    }

    fn update_title(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.note.read(cx).page();
        let title = page.and_then(|page| self.library.read(cx).title(page));
        if let Some(title) = title {
            window.set_window_title(&title);
        }
        cx.notify();
    }

    fn open(&mut self, link: PageLink, window: &mut Window, cx: &mut Context<Self>) {
        let Some(note) = self.library.read(cx).note(link.page) else {
            return;
        };
        let focus = focus_for(link, note.title.is_empty());
        self.history.visit(link.page);
        self.note.update(cx, |note, cx| {
            note.open(Some(link.page), focus, window, cx);
        });
        self.update_title(window, cx);
    }

    fn go(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let page = self
            .history
            .go(forward, |page| library.note(page).is_some());
        if let Some(page) = page {
            self.open(PageLink::page(page), window, cx);
        }
    }

    fn go_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.note.read(cx).page();
        let parent = page.and_then(|page| self.library.read(cx).note(page)?.parent);
        if let Some(parent) = parent {
            self.open(PageLink::page(parent), window, cx);
        }
    }
}

impl Render for NoteWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let covered = window.has_active_dialog(cx);
        self.note
            .update(cx, |note, cx| note.set_covered(covered, cx));
        let page = self.note.read(cx).page();
        let title = page.and_then(|page| self.library.read(cx).title(page));
        watch_use(v_flex(), &self.library)
            .size_full()
            .key_context(actions::MAIN_WINDOW)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &OpenPageOptions, window, cx| {
                this.note
                    .update(cx, |note, cx| note.open_page_options(window, cx));
            }))
            .on_action(cx.listener(|this, _: &FindInPage, window, cx| {
                this.note
                    .update(cx, |note, cx| note.find_in_page(window, cx));
            }))
            .on_action(cx.listener(|this, _: &CopyPageLink, _, cx| {
                this.note.update(cx, |note, cx| note.copy_link(cx));
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.note.update(cx, |note, cx| note.save(cx));
                window.remove_window();
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                settings_view::open(&this.library, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go(false, window, cx)))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| this.go(true, window, cx)))
            .on_action(cx.listener(|this, _: &GoUp, window, cx| this.go_up(window, cx)))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.go(false, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, window, cx| this.go(true, window, cx)),
            )
            .relative()
            .text_color(cx.theme().foreground)
            .child(theme::window_surface(cx))
            .child(
                theme::title_bar(cx).child(
                    div()
                        .flex_1()
                        .px_2()
                        .truncate()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .children(title.map(gpui::SharedString::from)),
                ),
            )
            .child(
                theme::around_panes(div().flex_1().min_h_0(), cx)
                    .child(theme::pane(self.note.clone(), cx)),
            )
    }
}

/// Where the cursor goes when a link is followed.
pub(crate) fn focus_for(link: PageLink, is_untitled: bool) -> FocusOnOpen {
    match link.block {
        Some(block) => FocusOnOpen::Block(block),
        None if is_untitled => FocusOnOpen::Title,
        None => FocusOnOpen::Text,
    }
}

/// Tells the user in this window when something with the notes went wrong.
pub(crate) fn show_problems<T: 'static>(
    library: &Entity<Library>,
    window: &Window,
    cx: &mut Context<T>,
) -> Subscription {
    cx.subscribe_in(library, window, |_, _, event, window, cx| {
        let notification = match event {
            LibraryEvent::SaveFailed => Notification::error(
                "Your last change could not be saved. Check that the disk isn't full.",
            )
            .id::<LibraryEvent>(),
            LibraryEvent::Notice(text) => {
                // Every window hears of it, but the user is in this one.
                if !window.is_window_active() {
                    return;
                }
                Notification::warning(text.clone()).id::<Library>()
            }
            LibraryEvent::ContentChanged { .. }
            | LibraryEvent::SaveNow
            | LibraryEvent::NotesLocked
            | LibraryEvent::NotesUnlocked
            | LibraryEvent::CommentsChanged { .. }
            | LibraryEvent::SyncedChanged { .. }
            | LibraryEvent::TagReplaced { .. }
            | LibraryEvent::MissingPageMade { .. } => return,
        };
        window.push_notification(notification, cx);
    })
}

/// Tells the library that somebody is there, so that notes stay unlocked.
pub(crate) fn watch_use(window: gpui::Div, library: &Entity<Library>) -> gpui::Div {
    let used = |library: &Entity<Library>| {
        let library = library.clone();
        move |cx: &mut App| library.update(cx, |library, cx| library.was_used(cx))
    };
    let (key, button, wheel) = (used(library), used(library), used(library));
    window
        .capture_key_down(move |_, _, cx| key(cx))
        .capture_any_mouse_down(move |_, _, cx| button(cx))
        .on_scroll(move |_, _, cx| wheel(cx))
}

/// Saves the open note when the user closes its window.
pub(crate) fn save_when_closed(note: &Entity<NotePane>, window: &mut Window, cx: &App) {
    let note = note.downgrade();
    window.on_window_should_close(cx, move |_, cx| {
        // An error here means the note is already closed, and so saved.
        note.update(cx, |note, cx| note.save(cx)).ok();
        true
    });
}

/// Brings the window of a note to the front, or opens one.
pub(crate) fn show(library: &Entity<Library>, page: PageId, cx: &mut App) {
    for window in cx.windows() {
        let Some(root) = window.downcast::<Root>() else {
            continue;
        };
        let has_page = root.update(cx, |root, window, cx| {
            let note = root.view().clone().downcast::<NoteWindow>();
            let is_it = note.is_ok_and(|view| view.read(cx).note.read(cx).page() == Some(page));
            if is_it {
                window.activate_window();
            }
            is_it
        });
        // An error here means the window was closed.
        if has_page.unwrap_or(false) {
            return;
        }
    }
    open(library.clone(), page, cx);
}

/// Opens a note in a window of its own.
pub(crate) fn open(library: Entity<Library>, page: PageId, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(720.), px(760.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(360.), px(320.))),
        titlebar: Some(TitlebarOptions {
            title: library.read(cx).title(page).map(Into::into),
            ..TitleBar::title_bar_options()
        }),
        ..TitleBar::window_options()
    };
    let window = cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| NoteWindow::new(library, page, window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |_| {
        if let Err(error) = window.await {
            tracing::error!("could not open a note window: {error:#}");
        }
    })
    .detach();
}
