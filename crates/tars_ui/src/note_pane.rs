use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    mem,
    rc::Rc,
    time::Duration,
};

use gpui::{
    Anchor, ClipboardItem, Context, DismissEvent, Entity, EventEmitter, Focusable as _, Pixels,
    Point, Rems, SharedString, Subscription, Task, Window, anchored, canvas, deferred, div,
    prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenu, PopupMenuItem},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{
    Block, BlockId, Document, PageId, PageLink, PageLook, Tag, count_text, find_missing_page,
    preview, relabel, replace_tag,
};
use tars_editor::{Editor, EditorEvent, LinkRequest};

use crate::{
    dates,
    find_bar::{FindBar, FindClosed},
    library::{Library, LibraryEvent},
    link_prompt::{LinkPrompt, LinkPromptEvent},
    page_host::LibraryHost,
    page_options::page_menu,
    settings::NoteDate,
    theme,
};

/// The longest that typed text waits before it is saved.
const SAVE_DELAY: Duration = Duration::from_millis(400);
/// Space that the title's own box adds around its text, in rems.
const TITLE_PADDING: f32 = 0.65;
/// Rem size that note text sizes are relative to.
const REM: f32 = 16.;

/// Where the cursor goes once a note is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusOnOpen {
    Title,
    Text,
    Unchanged,
    /// Selects a block and scrolls to it.
    Block(BlockId),
}

pub(crate) enum NotePaneEvent {
    /// The user followed a link to a page.
    OpenPage(PageLink),
    /// The user clicked a tag.
    OpenTag(Tag),
}

enum OpenNote {
    None,
    Loading {
        page: PageId,
        _load: Task<()>,
    },
    /// Its text is in the editor.
    Ready {
        page: PageId,
    },
    Failed {
        page: PageId,
    },
}

enum SaveState {
    Saved,
    /// Edited, and saved when the timer ends.
    Waiting {
        _timer: Task<()>,
    },
    /// The last save failed. The next edit tries again.
    Failed,
}

/// The open note.
pub(crate) struct NotePane {
    library: Entity<Library>,
    note: OpenNote,
    /// The open page, for the editor's questions about other pages.
    host_page: Rc<Cell<Option<PageId>>>,
    /// The pages that live in blocks of the open one.
    sub_pages: BTreeSet<PageId>,
    save_state: SaveState,
    title: Entity<InputState>,
    editor: Entity<Editor>,
    /// Notes edited earlier, kept so undo still works after coming back.
    edited_before: HashMap<PageId, Document>,
    link_prompt: Option<(Entity<LinkPrompt>, Subscription)>,
    find: Option<(Entity<FindBar>, Subscription)>,
    page_menu: Option<(Entity<PopupMenu>, Subscription)>,
    /// Where the page menu opens: the bottom right of its button.
    page_menu_place: Point<Pixels>,
    _subscriptions: [Subscription; 9],
}

impl EventEmitter<NotePaneEvent> for NotePane {}

impl NotePane {
    pub(crate) fn new(
        library: Entity<Library>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Title"));
        let style = theme::editor(text_size(&library, cx), PageLook::default(), cx);
        let editor = cx.new(|cx| Editor::new(style, "Start writing", window, cx));
        let host_page = Rc::new(Cell::new(None));
        let host = Rc::new(LibraryHost {
            library: library.clone(),
            page: host_page.clone(),
        });
        editor.update(cx, |editor, _| editor.set_host(host));
        let editor_focus = editor.focus_handle(cx);
        let title_focus = title.focus_handle(cx);
        let subscriptions = [
            cx.observe_in(&library, window, |this, _, window, cx| {
                this.update_title(window, cx);
                this.update_editor(cx);
                cx.notify();
            }),
            cx.subscribe_in(&library, window, Self::library_event),
            // Other windows and the sidebar work with what is saved.
            cx.on_blur(&editor_focus, window, |this, _, cx| this.save(cx)),
            cx.on_blur(&title_focus, window, |this, _, cx| this.save(cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    // "Tomorrow" may be today by now.
                    this.update_editor(cx);
                } else {
                    this.save(cx);
                }
            }),
            cx.observe_global::<Theme>(|this, cx| this.update_editor(cx)),
            cx.subscribe_in(&title, window, |this, _, event, window, cx| match event {
                InputEvent::Change => this.edited(cx),
                InputEvent::PressEnter { .. } => {
                    this.editor
                        .update(cx, |editor, cx| editor.focus_start(window, cx));
                }
                InputEvent::Focus | InputEvent::Blur => {}
            }),
            cx.subscribe_in(&editor, window, |this, _, event, window, cx| match event {
                EditorEvent::Edited => this.edited(cx),
                EditorEvent::Folded => this.save_soon(cx),
                EditorEvent::EditLink(request) => this.ask_for_link(request.clone(), window, cx),
                EditorEvent::OpenPage(link) => cx.emit(NotePaneEvent::OpenPage(*link)),
                EditorEvent::OpenTag(tag) => cx.emit(NotePaneEvent::OpenTag(tag.clone())),
                EditorEvent::LeftTop => {
                    this.title.update(cx, |title, cx| title.focus(window, cx));
                }
            }),
            cx.on_app_quit(|this, cx| {
                this.save(cx);
                async {}
            }),
        ];
        Self {
            library,
            note: OpenNote::None,
            host_page,
            sub_pages: BTreeSet::new(),
            save_state: SaveState::Saved,
            title,
            editor,
            edited_before: HashMap::new(),
            link_prompt: None,
            find: None,
            page_menu: None,
            page_menu_place: Point::default(),
            _subscriptions: subscriptions,
        }
    }

    #[cfg(test)]
    pub(crate) fn text(&self, cx: &gpui::App) -> String {
        tars_core::plain_text(self.editor.read(cx).blocks())
    }

    #[cfg(test)]
    pub(crate) const fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    pub(crate) fn page(&self) -> Option<PageId> {
        match &self.note {
            OpenNote::None => None,
            OpenNote::Loading { page, .. }
            | OpenNote::Ready { page, .. }
            | OpenNote::Failed { page } => Some(*page),
        }
    }

    /// Saves the open note, then opens another.
    pub(crate) fn open(
        &mut self,
        page: Option<PageId>,
        focus: FocusOnOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page() == page {
            self.focus_on(focus, window, cx);
            return;
        }
        self.save(cx);
        self.save_state = SaveState::Saved;
        self.close(cx);
        cx.notify();
        let Some(page) = page else {
            self.note = OpenNote::None;
            return;
        };

        let content = self.library.read(cx).load_content(page);
        // Opening another note replaces this task, which cancels it.
        let load = cx.spawn_in(window, async move |this, cx| {
            let content = content.await;
            // An error here only means the window is closing.
            this.update_in(cx, |this, window, cx| match content {
                Ok(blocks) => this.show(page, blocks, focus, window, cx),
                Err(error) => {
                    tracing::error!(
                        error = &error as &dyn std::error::Error,
                        "could not open a note"
                    );
                    this.note = OpenNote::Failed { page };
                    cx.notify();
                }
            })
            .ok();
        });
        self.note = OpenNote::Loading { page, _load: load };
    }

    /// Empties the editor, keeping the note's undo history for later.
    fn close(&mut self, cx: &mut Context<Self>) {
        self.link_prompt = None;
        self.page_menu = None;
        let blank = Document::new(Vec::new());
        let old = self.editor.update(cx, |editor, cx| editor.open(blank, cx));
        if let OpenNote::Ready { page } = self.note
            && old.has_history()
        {
            self.edited_before.insert(page, old);
        }
        self.host_page.set(None);
        self.sub_pages.clear();
        // Notes that were deleted for good can't come back.
        let library = self.library.read(cx);
        self.edited_before
            .retain(|page, _| library.note(*page).is_some());
    }

    /// Passes on settings, the theme, and whether the note can be edited.
    fn update_editor(&self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let look = self
            .page()
            .and_then(|page| library.note(page))
            .map(|note| note.look)
            .unwrap_or_default();
        let sort_checked = library.settings().sort_checked;
        let style = theme::editor(text_size(&self.library, cx), look, cx);
        let read_only = self.page().is_some_and(|page| self.is_read_only(page, cx));
        self.editor.update(cx, |editor, cx| {
            editor.set_style(style, cx);
            editor.set_read_only(read_only, cx);
            editor.set_sort_checked(sort_checked);
            editor.relabel(cx);
        });
    }

    fn is_deleted(&self, page: PageId, cx: &Context<Self>) -> bool {
        let note = self.library.read(cx).note(page);
        note.is_some_and(|note| note.deleted_at.is_some())
    }

    fn is_locked(&self, page: PageId, cx: &Context<Self>) -> bool {
        let note = self.library.read(cx).note(page);
        note.is_some_and(|note| note.locked)
    }

    fn is_read_only(&self, page: PageId, cx: &Context<Self>) -> bool {
        self.is_deleted(page, cx) || self.is_locked(page, cx)
    }

    /// The title may have been changed in another window.
    fn update_title(&self, window: &mut Window, cx: &mut Context<Self>) {
        let OpenNote::Ready { page } = self.note else {
            return;
        };
        let title = self.library.read(cx).note(page).map(|note| &note.title);
        if let Some(title) = title.filter(|title| *self.title.read(cx).value() != **title) {
            let title = title.clone();
            self.title
                .update(cx, |input, cx| input.set_value(title, window, cx));
        }
    }

    fn library_event(
        &mut self,
        _: &Entity<Library>,
        event: &LibraryEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let OpenNote::Ready { page: open } = self.note else {
            return;
        };
        match event {
            LibraryEvent::SaveFailed => {}
            LibraryEvent::ContentChanged { page, by } => {
                if *page == open && *by != Some(cx.entity_id()) {
                    self.reload(open, window, cx);
                }
            }
            LibraryEvent::TagReplaced { from, to } => {
                self.change_everywhere(cx, |blocks, _| replace_tag(blocks, from, to.as_ref()));
            }
            LibraryEvent::MissingPageMade { title, page } => {
                let library = self.library.clone();
                self.change_everywhere(cx, |blocks, cx| {
                    let is_gone = |page| library.read(cx).note(page).is_none();
                    find_missing_page(blocks, title, *page, is_gone)
                });
            }
        }
    }

    /// Makes a change here that the database is making to every note.
    fn change_everywhere(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut [Block], &Context<Self>) -> bool,
    ) {
        let mut blocks = self.editor.read(cx).blocks().to_vec();
        if change(&mut blocks, cx) {
            self.replace_content(blocks, cx);
            // What was typed since the last save is not in the database yet.
            if !matches!(self.save_state, SaveState::Saved) {
                self.save(cx);
            }
        }
    }

    /// Shows content that was changed somewhere else.
    fn reload(&self, page: PageId, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.library.read(cx).load_content(page);
        cx.spawn_in(window, async move |this, cx| {
            let content = content.await;
            // An error here only means the window is closing.
            this.update(cx, |this, cx| {
                let is_open = matches!(this.note, OpenNote::Ready { page: open } if open == page);
                match content {
                    // What the user is typing here wins.
                    Ok(_) if !is_open || !matches!(this.save_state, SaveState::Saved) => {}
                    Ok(blocks) => this.replace_content(blocks, cx),
                    Err(error) => tracing::error!(
                        error = &error as &dyn std::error::Error,
                        "could not read a note again"
                    ),
                }
            })
            .ok();
        })
        .detach();
    }

    fn replace_content(&mut self, mut blocks: Vec<Block>, cx: &mut Context<Self>) {
        self.relabel(&mut blocks, cx);
        if self.editor.read(cx).blocks() != blocks {
            let document = Document::new(blocks);
            self.editor
                .update(cx, |editor, cx| editor.open(document, cx));
            self.sub_pages = self.sub_pages_now(cx);
            self.update_editor(cx);
            cx.notify();
        }
    }

    fn relabel(&self, blocks: &mut [Block], cx: &Context<Self>) {
        let library = self.library.read(cx);
        relabel(blocks, dates::today(), |page| library.title(page));
    }

    fn sub_pages_now(&self, cx: &Context<Self>) -> BTreeSet<PageId> {
        let blocks = self.editor.read(cx).blocks();
        blocks.iter().filter_map(Block::sub_page).collect()
    }

    fn focus_on(&self, focus: FocusOnOpen, window: &mut Window, cx: &mut Context<Self>) {
        match focus {
            FocusOnOpen::Unchanged => {}
            FocusOnOpen::Title => self.title.update(cx, |title, cx| title.focus(window, cx)),
            FocusOnOpen::Text => self
                .editor
                .update(cx, |editor, cx| editor.focus(window, cx)),
            FocusOnOpen::Block(block) => self.editor.update(cx, |editor, cx| {
                editor.focus(window, cx);
                editor.go_to_block(block, cx);
            }),
        }
    }

    fn show(
        &mut self,
        page: PageId,
        mut blocks: Vec<Block>,
        focus: FocusOnOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.read(cx);
        let new_style = library.settings().new_note_style;
        let title = library
            .note(page)
            .map(|note| note.title.clone())
            .unwrap_or_default();
        let is_new = title.is_empty();
        self.title
            .update(cx, |input, cx| input.set_value(title, window, cx));
        // Titles may have changed since either of them was last open.
        self.relabel(&mut blocks, cx);
        let library = self.library.clone();
        let library = library.read(cx);
        let document = self
            .edited_before
            .remove(&page)
            .map(|mut document| {
                document.relabel(dates::today(), |page| library.title(page));
                document
            })
            // The history only fits the exact text it was made from.
            .filter(|document| document.blocks() == blocks)
            .unwrap_or_else(|| {
                let document = Document::new(blocks);
                if is_new && document.is_blank() {
                    // Not saved until the user writes something.
                    Document::new(vec![Block::text_block(new_style.kind(), "")])
                } else {
                    document
                }
            });
        self.editor
            .update(cx, |editor, cx| editor.open(document, cx));
        self.note = OpenNote::Ready { page };
        self.host_page.set(Some(page));
        self.update_editor(cx);
        self.sub_pages = self.sub_pages_now(cx);
        self.focus_on(focus, window, cx);
        if let Some((find, _)) = &self.find {
            find.update(cx, |find, cx| find.find(cx));
        }
        self.library
            .update(cx, |library, cx| library.opened(page, cx));
        cx.notify();
    }

    fn edited(&mut self, cx: &mut Context<Self>) {
        let OpenNote::Ready { page } = self.note else {
            return;
        };
        let title = self.title.read(cx).value().to_string();
        let preview = preview(self.editor.read(cx).blocks());
        let now = self.sub_pages_now(cx);
        let before = mem::replace(&mut self.sub_pages, now.clone());
        self.library.update(cx, |library, cx| {
            library.note_edited(page, title, preview, cx);
            // A page goes away with its block, and comes back with it on undo.
            for gone in before.difference(&now) {
                let lived_here = library
                    .note(*gone)
                    .is_some_and(|note| note.parent == Some(page));
                if lived_here {
                    library.trash_note(*gone, cx);
                }
            }
            for added in now.difference(&before) {
                library.adopt_page(*added, page, cx);
            }
        });
        self.save_soon(cx);
    }

    fn save_soon(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.note, OpenNote::Ready { .. }) {
            return;
        }
        // The timer is not restarted, so long typing is still saved regularly.
        if !matches!(self.save_state, SaveState::Waiting { .. }) {
            let timer = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SAVE_DELAY).await;
                // An error here only means the window is closing.
                this.update(cx, |this, cx| this.save(cx)).ok();
            });
            self.save_state = SaveState::Waiting { _timer: timer };
        }
    }

    /// Queues the open note for saving if it has changed.
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        if matches!(self.save_state, SaveState::Saved) {
            return;
        }
        let OpenNote::Ready { page } = self.note else {
            return;
        };
        let blocks = self.editor.read(cx).blocks().to_vec();
        let by = cx.entity_id();
        let saved = self
            .library
            .update(cx, |library, cx| library.save_content(page, blocks, by, cx));
        self.save_state = SaveState::Saved;
        let Some(saved) = saved else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Err(error) = saved.await {
                tracing::error!(
                    error = &error as &dyn std::error::Error,
                    "could not save a note"
                );
                // An error here only means the window is closing.
                this.update(cx, |this, cx| {
                    if this.page() == Some(page) && matches!(this.save_state, SaveState::Saved) {
                        this.save_state = SaveState::Failed;
                    }
                    this.library.update(cx, |_, cx| {
                        cx.emit(LibraryEvent::SaveFailed);
                    });
                })
                .ok();
            }
        })
        .detach();
    }

    fn ask_for_link(&mut self, request: LinkRequest, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.new(|cx| LinkPrompt::new(request, self.editor.clone(), window, cx));
        let subscription = cx.subscribe_in(&prompt, window, |this, _, event, window, cx| {
            let LinkPromptEvent::Closed = event;
            this.link_prompt = None;
            this.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
            cx.notify();
        });
        self.link_prompt = Some((prompt, subscription));
        cx.notify();
    }

    pub(crate) fn find_in_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((find, _)) = &self.find {
            return find.update(cx, |find, cx| find.focus(window, cx));
        }
        let find = cx.new(|cx| FindBar::new(self.editor.clone(), window, cx));
        let subscription = cx.subscribe_in(&find, window, |this, _, FindClosed, window, cx| {
            this.find = None;
            this.editor.update(cx, |editor, cx| {
                editor.find("", cx);
                editor.focus(window, cx);
            });
            cx.notify();
        });
        self.find = Some((find, subscription));
        cx.notify();
    }

    pub(crate) fn copy_link(&self, cx: &mut Context<Self>) {
        if let Some(page) = self.page() {
            copy_page_link(page, cx);
        }
    }

    pub(crate) fn open_page_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let OpenNote::Ready { page } = self.note else {
            return;
        };
        let size = count_text(self.editor.read(cx).blocks());
        let library = self.library.clone();
        let menu = PopupMenu::build(window, cx, |menu, _, cx| {
            page_menu(menu, &library, page, size, cx)
        });
        let before = window.focused(cx);
        window.focus(&menu.focus_handle(cx), cx);
        let subscription = cx.subscribe_in(
            &menu,
            window,
            move |this, _, _: &DismissEvent, window, cx| {
                this.page_menu = None;
                if let Some(before) = &before {
                    window.focus(before, cx);
                }
                cx.notify();
            },
        );
        self.page_menu = Some((menu, subscription));
        cx.notify();
    }

    fn page_options_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = cx.entity();
        div()
            .absolute()
            .right_2()
            .top_2()
            .child(
                canvas(
                    move |bounds, _, cx| {
                        pane.update(cx, |pane, _| pane.page_menu_place = bounds.bottom_right());
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                Button::new("page-options")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Ellipsis))
                    .tooltip("Page Options (Ctrl+Shift+O)")
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_page_options(window, cx)),
                    ),
            )
    }

    fn date_line(&self, page: PageId, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library.read(cx);
        let shown = library.settings().note_date;
        let text = library.note(page).map(|note| match shown {
            NoteDate::Edited => dates::long(note.edited_at),
            NoteDate::Created => format!("Created: {}", dates::long(note.created_at)),
        });
        div().flex_none().child(
            div()
                .id("note-date")
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .cursor_pointer()
                .children(text)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.library.update(cx, |library, cx| {
                        library.update_settings(cx, |settings| {
                            settings.note_date = settings.note_date.other();
                        });
                    });
                })),
        )
    }

    /// The pages around this one, and whether it is locked.
    fn top_line(&self, page: PageId, cx: &mut Context<Self>) -> impl IntoElement {
        let around: Vec<(PageId, SharedString)> = self
            .library
            .read(cx)
            .ancestors(page)
            .into_iter()
            .map(|note| (note.id, note.display_title().to_owned().into()))
            .collect();
        let muted = cx.theme().muted_foreground;
        let locked = self.is_locked(page, cx).then(|| {
            Button::new("locked")
                .ghost()
                .xsmall()
                .icon(Icon::new(IconName::Lock))
                .label("Locked")
                .tooltip("Click to unlock")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.library
                        .update(cx, |library, cx| library.toggle_lock(page, cx));
                }))
        });
        let crumbs = around.into_iter().flat_map(|(id, title)| {
            let crumb = div()
                .id(SharedString::from(format!("crumb-{id}")))
                .max_w(rems(10.))
                .truncate()
                .cursor_pointer()
                .hover(|crumb| crumb.underline())
                .child(title)
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(NotePaneEvent::OpenPage(PageLink::page(id)));
                }));
            [
                crumb.into_any_element(),
                div().child("/").into_any_element(),
            ]
        });
        let crumbs: Vec<_> = crumbs.collect();
        h_flex()
            .px_3()
            .gap_2()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap_1()
                    .text_xs()
                    .text_color(muted)
                    .children(crumbs)
                    .children(locked),
            )
            .child(self.date_line(page, cx))
            // As wide as the other side, so the date stays in the middle.
            .child(div().flex_1())
    }

    /// How many pages link here, with a menu to open them.
    fn backlinks(&self, page: PageId, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let pages: Vec<(PageId, SharedString)> = self
            .library
            .read(cx)
            .backlinks(page)
            .into_iter()
            .map(|note| (note.id, note.display_title().to_owned().into()))
            .collect();
        let label = match pages.len() {
            0 => return None,
            1 => "1 backlink".into(),
            count => format!("{count} backlinks"),
        };
        let pane = cx.weak_entity();
        let button = Button::new("backlinks")
            .ghost()
            .xsmall()
            .icon(Icon::new(IconName::CornerDownLeft))
            .label(label)
            .dropdown_menu(move |menu, _, _| {
                pages.iter().fold(menu, |menu, (page, title)| {
                    let (pane, page) = (pane.clone(), *page);
                    menu.item(PopupMenuItem::new(title.clone()).on_click(move |_, _, cx| {
                        let link = PageLink::page(page);
                        pane.update(cx, |_, cx| cx.emit(NotePaneEvent::OpenPage(link)))
                            // An error here only means the window is closing.
                            .ok();
                    }))
                })
            });
        Some(button)
    }

    fn deleted_banner(&self, page: PageId, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .mx_6()
            .px_3()
            .py_1()
            .gap_2()
            .text_sm()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted)
            .child(
                div()
                    .flex_1()
                    .child("This note is in Recently Deleted. Restore it to edit it."),
            )
            .child(
                Button::new("restore")
                    .small()
                    .ghost()
                    .icon(Icon::new(IconName::Undo2))
                    .label("Restore")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.library
                            .update(cx, |library, cx| library.restore_note(page, cx));
                    })),
            )
    }

    fn message(text: &'static str, cx: &Context<Self>) -> gpui::Div {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(text)
    }
}

impl Render for NotePane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match &self.note {
            OpenNote::None => return Self::message("No note selected", cx),
            // Loading takes a moment at most, so a label would only flicker.
            OpenNote::Loading { .. } => return v_flex().size_full(),
            OpenNote::Failed { .. } => return Self::message("This note could not be opened", cx),
            OpenNote::Ready { page } => *page,
        };
        let deleted = self.is_deleted(page, cx);
        let read_only = self.is_read_only(page, cx);
        let text_size = text_size(&self.library, cx);
        let look = self
            .library
            .read(cx)
            .note(page)
            .map(|note| note.look)
            .unwrap_or_default();
        let style = theme::editor(text_size, look, cx);
        let editor = self.editor.read(cx);
        let readable = editor.document().is_editable();
        let scroll = editor.list_state().clone();

        v_flex()
            .size_full()
            .relative()
            .pt_3()
            .gap_2()
            .child(self.top_line(page, cx))
            .when(deleted, |pane| pane.child(self.deleted_banner(page, cx)))
            .when(!readable, |pane| {
                pane.child(
                    div()
                        .mx_6()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Parts of this note need a newer version of Tars. You can't edit it here."),
                )
            })
            .child(
                div()
                    .w_full()
                    .mx_auto()
                    // In line with the text under it.
                    .px(Rems(style.margin.0 - TITLE_PADDING))
                    .when_some(style.column_width(), |title, width| title.max_w(width))
                    .when_some(style.font, |title, font| title.font_family(font))
                    .child(
                    Input::new(&self.title)
                        .appearance(false)
                        .readonly(read_only)
                        .h(rems(text_size * 2.6))
                        .text_size(rems(text_size * 1.7))
                        // The default is too short for text this large.
                        .line_height(gpui::relative(1.35))
                        .font_weight(gpui::FontWeight::BOLD),
                )
                    .children(
                        self.backlinks(page, cx)
                            .map(|button| h_flex().px(Rems(0.25)).child(button)),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .pb_2()
                    .child(self.editor.clone())
                    .vertical_scrollbar(&scroll),
            )
            .child(self.page_options_button(cx))
            .children(
                self.find
                    .as_ref()
                    .map(|(find, _)| div().absolute().right_4().top_10().child(find.clone())),
            )
            .children(self.link_prompt.as_ref().map(|(prompt, _)| prompt.clone()))
            .children(self.page_menu.as_ref().map(|(menu, _)| {
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .position(self.page_menu_place)
                        .snap_to_window_with_margin(px(8.))
                        .child(menu.clone()),
                )
            }))
    }
}

/// Copies a link that only works in Tars.
pub(crate) fn copy_page_link(page: PageId, cx: &gpui::App) {
    cx.write_to_clipboard(ClipboardItem::new_string(PageLink::page(page).to_string()));
}

/// Size of note text in rems, from the settings.
fn text_size(library: &Entity<Library>, cx: &gpui::App) -> f32 {
    f32::from(library.read(cx).settings().text_size) / REM
}
