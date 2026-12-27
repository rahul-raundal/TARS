//! The tabs of a main window. Each has a note of its own, and remembers the
//! place in the sidebar.

use gpui::{
    AnyElement, Context, Entity, MouseButton, Role, SharedString, Subscription, Window, div,
    prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{PageId, PageLink};

use super::MainWindow;
use crate::{
    access::pressable,
    history::History,
    library::{Library, Source},
    note_pane::{FocusOnOpen, NotePane, NotePaneEvent},
    note_window::focus_for,
    shortcuts,
    sidebar::Place,
};

/// How many closed tabs can be opened again.
const MOST_CLOSED: usize = 20;

/// What the window shows in one tab. The window holds these while the tab is
/// open, so then they are out of date here.
#[derive(Clone)]
struct Shown {
    place: Place,
    history: History,
    covers_gallery: bool,
}

pub(super) struct Tab {
    pub(super) note: Entity<NotePane>,
    shown: Shown,
    _subscriptions: [Subscription; 2],
}

pub(super) struct ClosedTab {
    page: Option<PageId>,
    shown: Shown,
}

impl Tab {
    /// The first tab of a window, which shows all notes.
    pub(super) fn first(
        library: &Entity<Library>,
        window: &mut Window,
        cx: &mut Context<MainWindow>,
    ) -> Self {
        let shown = Shown {
            place: Place::Notes(Source::AllNotes),
            history: History::default(),
            covers_gallery: false,
        };
        Self::new(library, shown, window, cx)
    }

    fn new(
        library: &Entity<Library>,
        shown: Shown,
        window: &mut Window,
        cx: &mut Context<MainWindow>,
    ) -> Self {
        let note = cx.new(|cx| NotePane::new(library.clone(), window, cx));
        let subscriptions = [
            cx.subscribe_in(&note, window, |this, _, event, window, cx| match event {
                NotePaneEvent::OpenPage(link) => this.open_page(*link, window, cx),
                NotePaneEvent::OpenPageInTab(link) => this.add_tab(*link, window, cx),
                NotePaneEvent::OpenTag(tag) => this.open_tag(tag, cx),
                NotePaneEvent::UseTemplate(page) => this.use_template(*page, window, cx),
            }),
            cx.observe(&note, |this, note, cx| {
                if note == this.note {
                    let page = note.read(cx).page();
                    this.local_graph
                        .update(cx, |graph, cx| graph.follow(page, cx));
                }
                // The tab has the title of the note.
                cx.notify();
            }),
        ];
        Self {
            note,
            shown,
            _subscriptions: subscriptions,
        }
    }
}

impl MainWindow {
    /// Saves the notes of all tabs, such as before the window closes.
    pub(super) fn save_all(&self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            tab.note.update(cx, |note, cx| note.save(cx));
        }
    }

    fn shown(&self, cx: &Context<Self>) -> Shown {
        Shown {
            place: self.sidebar.read(cx).place().clone(),
            history: self.history.clone(),
            covers_gallery: self.note_covers_gallery,
        }
    }

    /// Remembers what the open tab shows, before another one opens.
    fn leave_tab(&mut self, cx: &mut Context<Self>) {
        let shown = self.shown(cx);
        if let Some(tab) = self.tabs.get_mut(self.tab) {
            tab.shown = shown;
        }
        self.note.update(cx, |note, cx| {
            note.save(cx);
            note.set_covered(true, cx);
        });
    }

    /// Shows a tab in the window.
    fn enter_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        self.tab = index;
        self.note = tab.note.clone();
        self.history = tab.shown.history.clone();
        self.note_covers_gallery = tab.shown.covers_gallery;
        self.attachments = None;
        let place = tab.shown.place.clone();
        if let Place::Notes(source) = &place {
            self.show(source, cx);
        }
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.show_place(place, cx));
        let page = self.note.read(cx).page();
        self.list.update(cx, |list, cx| list.select(page, cx));
        self.local_graph
            .update(cx, |graph, cx| graph.follow(page, cx));
        self.focus.focus(window, cx);
        self.note.update(cx, |note, cx| {
            note.open(page, FocusOnOpen::Text, window, cx);
        });
        cx.notify();
    }

    pub(super) fn open_tab_at(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index != self.tab && index < self.tabs.len() {
            self.leave_tab(cx);
            self.enter_tab(index, window, cx);
        }
    }

    /// Goes to the next tab or the one before, and round at the ends.
    pub(super) fn step_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs.len();
        let step = if forward { 1 } else { count - 1 };
        self.open_tab_at((self.tab + step) % count, window, cx);
    }

    fn insert_tab(
        &mut self,
        page: Option<PageId>,
        shown: Shown,
        focus: FocusOnOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.clone();
        let tab = Tab::new(&library, shown, window, cx);
        tab.note.update(cx, |note, cx| {
            note.set_covered(true, cx);
            note.open(page, focus, window, cx);
        });
        self.tabs.insert(self.tab + 1, tab);
        cx.notify();
    }

    /// Opens a page in a new tab behind this one, as browsers do.
    pub(super) fn add_tab(&mut self, link: PageLink, window: &mut Window, cx: &mut Context<Self>) {
        if !self.exists(link.page, cx) {
            return;
        }
        // What was just typed belongs in it too.
        self.note.update(cx, |note, cx| note.save(cx));
        let mut shown = self.shown(cx);
        if shown.place.source().is_none() {
            shown.place = Place::Notes(Source::AllNotes);
        }
        shown.covers_gallery = true;
        shown.history = History::default();
        shown.history.visit(link.page);
        // The cursor stays where the user is.
        let focus = match focus_for(link, false) {
            focus @ FocusOnOpen::Block(_) => focus,
            FocusOnOpen::Text | FocusOnOpen::Title | FocusOnOpen::Unchanged => {
                FocusOnOpen::Unchanged
            }
        };
        self.insert_tab(Some(link.page), shown, focus, window, cx);
    }

    /// Opens a tab like this one, and asks for the note to show there.
    pub(super) fn open_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_tab(cx);
        let page = self.note.read(cx).page();
        let shown = self.shown(cx);
        self.insert_tab(page, shown, FocusOnOpen::Unchanged, window, cx);
        self.enter_tab(self.tab + 1, window, cx);
        self.open_search(window, cx);
    }

    /// Closes a tab, or the window with the last one.
    pub(super) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs.len() == 1 {
            self.save_all(cx);
            window.remove_window();
            return;
        }
        let is_open = index == self.tab;
        if is_open {
            self.leave_tab(cx);
        }
        let tab = self.tabs.remove(index);
        tab.note.update(cx, |note, cx| note.save(cx));
        self.closed_tabs.push(ClosedTab {
            page: tab.note.read(cx).page(),
            shown: tab.shown.clone(),
        });
        if self.closed_tabs.len() > MOST_CLOSED {
            self.closed_tabs.remove(0);
        }
        if index < self.tab {
            self.tab -= 1;
        } else if is_open {
            self.enter_tab(index.min(self.tabs.len() - 1), window, cx);
        }
        cx.notify();
    }

    /// Opens the tab that was closed last, if its note is still there.
    pub(super) fn reopen_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(ClosedTab { page, mut shown }) = self.closed_tabs.pop() {
            if page.is_some_and(|page| !self.exists(page, cx)) {
                continue;
            }
            let folder_is_gone = match &shown.place {
                Place::Notes(Source::Folder(folder)) => {
                    self.library.read(cx).folder(*folder).is_none()
                }
                Place::Notes(_) | Place::Graph | Place::Calendar => false,
            };
            if folder_is_gone {
                shown.place = Place::Notes(Source::AllNotes);
            }
            self.leave_tab(cx);
            self.insert_tab(page, shown, FocusOnOpen::Unchanged, window, cx);
            self.enter_tab(self.tab + 1, window, cx);
            return;
        }
    }

    // Drawing

    fn tab_title(&self, index: usize, cx: &Context<Self>) -> SharedString {
        let tab = &self.tabs[index];
        let place = if index == self.tab {
            self.sidebar.read(cx).place()
        } else {
            &tab.shown.place
        };
        match place {
            Place::Graph => return "Graph".into(),
            Place::Calendar => return "Calendar".into(),
            Place::Notes(_) => {}
        }
        let page = tab.note.read(cx).page();
        let title = page.and_then(|page| self.library.read(cx).title(page));
        title.map_or_else(|| "No note".into(), SharedString::from)
    }

    /// The tabs, if there is more than one.
    pub(super) fn tab_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tabs.len() < 2 {
            return None;
        }
        let tabs = (0..self.tabs.len()).map(|index| {
            let is_open = index == self.tab;
            let theme = cx.theme();
            let hover = theme.accent.opacity(0.5);
            let close = Button::new(("close-tab", index))
                .ghost()
                .xsmall()
                .icon(Icon::new(IconName::Close))
                .tooltip(shortcuts::tip("Close the tab", "Ctrl+W", cx))
                .debug_selector(move || format!("close-tab-{index}"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_tab(index, window, cx);
                }));
            h_flex()
                .id(("tab", index))
                .map(|tab| pressable(tab, Role::Tab, self.tab_title(index, cx), cx))
                .aria_selected(is_open)
                .debug_selector(move || format!("tab-{index}"))
                .occlude()
                .flex_1()
                .min_w(rems(2.5))
                .max_w(rems(13.))
                .h(rems(1.7))
                .pl_2()
                .pr_1()
                .gap_1()
                .rounded(theme.radius)
                .text_sm()
                .cursor_pointer()
                .map(|tab| {
                    if is_open {
                        tab.bg(theme.accent).text_color(theme.accent_foreground)
                    } else {
                        tab.text_color(theme.muted_foreground)
                            .hover(|tab| tab.bg(hover))
                    }
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(self.tab_title(index, cx)),
                )
                .child(close)
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, window, cx| this.close_tab(index, window, cx)),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_tab_at(index, window, cx);
                }))
        });
        let bar = h_flex()
            .flex_1()
            .min_w_0()
            .px_2()
            .gap_1()
            .children(tabs.collect::<Vec<_>>());
        Some(bar.into_any_element())
    }
}
