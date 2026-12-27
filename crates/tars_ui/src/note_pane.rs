use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    mem,
    rc::Rc,
    time::Duration,
};

use gpui::{
    Anchor, AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, DismissEvent, Entity,
    EventEmitter, Focusable as _, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Rems,
    Role, SharedString, Subscription, Task, WeakEntity, Window, anchored, canvas, deferred, div,
    point, prelude::*, px, relative, rems,
};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, Theme, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenu, PopupMenuItem},
    notification::Notification,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{
    Block, BlockId, Cover, CoverPicture, Document, PageIcon, PageId, PageLink, PageLook,
    StoredFile, SyncId, Tag, count_text, find_missing_page, preview, relabel, replace_tag,
};
use tars_data::OpenIn;
use tars_editor::{DateRequest, Editor, EditorEvent, LinkRequest, Question};
use tars_store::{Copies, StoreError};

use crate::{
    access::pressable,
    actions::{self, ClosePeek, NextRow, PreviousRow},
    ask_prompt::{AskClosed, AskPrompt},
    button_form::{ButtonKind, ButtonPlace, open_button_form},
    button_run::{self, Pressed},
    comments_panel::{CommentsEvent, CommentsPanel},
    database::{DatabaseView, OpenRow, Opener, Place, popup_box},
    date_box::{DateBox, DateBoxEvent},
    dates, desktop,
    draw_window::{self, DrawingPlace},
    find_bar::{FindBar, FindClosed},
    icons::page_icon,
    library::{Library, LibraryEvent},
    link_prompt::{LinkPrompt, LinkPromptEvent},
    locks::{PasswordForm, locked_note},
    outline::Outline,
    page_head::{PagePicker, PickerClosed, PickerKind, render_cover},
    page_host::{Databases, LibraryHost},
    page_options::page_menu,
    picture_view::{PictureClosed, PictureView},
    settings::NoteDate,
    shortcuts, theme,
    versions_view::{VersionsEvent, VersionsView},
};

/// The longest that typed text waits before it is saved.
const SAVE_DELAY: Duration = Duration::from_millis(400);
/// Space that the title's own box adds around its text, in rems.
const TITLE_PADDING: f32 = 0.65;
const COVER_HEIGHT: Rems = Rems(9.);
/// The areas that show more buttons while the mouse is over them.
const HEAD: &str = "page-head";
const COVER: &str = "page-cover";
/// The key context of an open menu.
const MENU: &str = "PopupMenu";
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
    /// The user held Ctrl, as in a browser.
    OpenPageInTab(PageLink),
    /// The user clicked a tag.
    OpenTag(Tag),
    /// The user wants a new note like this one.
    UseTemplate(PageId),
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
    /// It needs a password first.
    Locked {
        page: PageId,
        form: Entity<PasswordForm>,
    },
    Failed {
        page: PageId,
    },
}

/// The box that changes a date in the text.
struct OpenDate {
    view: Entity<DateBox>,
    /// Where the date is.
    bounds: Bounds<Pixels>,
    _subscription: Subscription,
}

/// The cover's picture while the user drags it to show another part.
struct CoverMove {
    /// In thousandths from the top.
    position: u16,
    /// Where the mouse went down, and the position then.
    drag: Option<(Pixels, u16)>,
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

/// A row that is open over the database it is in.
struct Peek {
    pane: Entity<NotePane>,
    how: OpenIn,
    /// Knows the rows before and after it.
    from: WeakEntity<DatabaseView>,
    _events: Subscription,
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
    date_box: Option<OpenDate>,
    ask_prompt: Option<(Entity<AskPrompt>, Subscription)>,
    picker: Option<(Entity<PagePicker>, Subscription)>,
    /// Where the pickers open: the bottom left of the icon and the title.
    picker_place: Point<Pixels>,
    picture: Option<(Entity<PictureView>, Subscription)>,
    cover_move: Option<CoverMove>,
    outline: Entity<Outline>,
    /// Whether the window shows something else over the note, or instead of it.
    is_covered: bool,
    find: Option<(Entity<FindBar>, Subscription)>,
    comments: Entity<CommentsPanel>,
    shows_comments: bool,
    versions: Option<(Entity<VersionsView>, Subscription)>,
    page_menu: Option<(Entity<PopupMenu>, Subscription)>,
    /// Where the page menu opens: the bottom right of its button.
    page_menu_place: Point<Pixels>,
    /// The rows, if the open page is a database.
    database: Option<Entity<DatabaseView>>,
    /// The properties, if the open page is a row of a database.
    properties: Option<Entity<DatabaseView>>,
    /// The databases between the blocks.
    inline_databases: Databases,
    opener: Opener,
    peek: Option<Peek>,
    /// Whether this pane is itself a peek over another page.
    is_peek: bool,
    _subscriptions: [Subscription; 11],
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
        let pane = cx.weak_entity();
        let opener: Opener = Rc::new(move |row, window, cx| {
            // An error here only means the window is closing.
            pane.update(cx, |pane, cx| pane.open_row(row, window, cx))
                .ok();
        });
        let inline_databases = Databases::default();
        let comments = cx.new(|cx| CommentsPanel::new(library.clone(), window, cx));
        let host = Rc::new(LibraryHost {
            library: library.clone(),
            page: host_page.clone(),
            files: library.read(cx).files(),
            databases: inline_databases.clone(),
            opener: opener.clone(),
        });
        editor.update(cx, |editor, _| editor.set_host(host));
        let editor_focus = editor.focus_handle(cx);
        let title_focus = title.focus_handle(cx);
        let subscriptions = [
            cx.observe_in(&library, window, |this, _, window, cx| {
                this.update_title(window, cx);
                this.update_databases(window, cx);
                this.update_editor(cx);
                cx.notify();
            }),
            cx.subscribe_in(&library, window, Self::library_event),
            // Other windows and the sidebar work with what is saved.
            cx.on_blur(&editor_focus, window, |this, _, cx| {
                this.save_text(cx);
                // A menu may have opened over a web page.
                cx.notify();
            }),
            cx.on_focus(&editor_focus, window, |_, _, cx| cx.notify()),
            cx.on_blur(&title_focus, window, |this, _, cx| this.save_text(cx)),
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
                InputEvent::PressEnter { .. } => match &this.database {
                    Some(database) => database.focus_handle(cx).focus(window, cx),
                    None => this
                        .editor
                        .update(cx, |editor, cx| editor.focus_start(window, cx)),
                },
                InputEvent::Focus | InputEvent::Blur => {}
            }),
            cx.subscribe_in(&editor, window, |this, _, event, window, cx| match event {
                EditorEvent::Edited => this.edited(cx),
                EditorEvent::Folded => this.save_soon(cx),
                EditorEvent::EditLink(request) => this.ask_for_link(request.clone(), window, cx),
                EditorEvent::OpenPage(link) => cx.emit(NotePaneEvent::OpenPage(*link)),
                EditorEvent::OpenPageInTab(link) => cx.emit(NotePaneEvent::OpenPageInTab(*link)),
                EditorEvent::OpenTag(tag) => cx.emit(NotePaneEvent::OpenTag(tag.clone())),
                EditorEvent::LeftTop => {
                    this.title.update(cx, |title, cx| title.focus(window, cx));
                }
                EditorEvent::Ask(question) => this.ask(question.clone(), window, cx),
                EditorEvent::ShowPicture { file, alt } => {
                    let alt = alt.clone().map(SharedString::from);
                    let picture = cx.new(|cx| {
                        PictureView::new(this.library.clone(), file.clone(), alt, window, cx)
                    });
                    this.show_picture(picture, window, cx);
                }
                EditorEvent::Draw { block, file } => {
                    if let Some(page) = this.page() {
                        let place = DrawingPlace {
                            library: this.library.clone(),
                            pane: cx.weak_entity(),
                            window: window.window_handle(),
                            page,
                            block: *block,
                        };
                        draw_window::open(place, file.clone(), cx);
                    }
                }
                EditorEvent::EndSync {
                    block,
                    sync,
                    deletes,
                } => this.confirm_end_sync(*block, *sync, *deletes, window, cx),
                EditorEvent::PressButton { block, steps } => {
                    this.press_button(*block, steps, window, cx);
                }
                EditorEvent::EditButton { block, steps } => {
                    this.edit_button(*block, steps, window, cx);
                }
                EditorEvent::Comment {
                    id,
                    about,
                    reaction,
                } => {
                    this.shows_comments = true;
                    this.comments.update(cx, |comments, cx| {
                        comments.comment(*id, about.clone(), reaction.as_deref(), window, cx);
                    });
                    cx.notify();
                }
                EditorEvent::OpenComment(id) => {
                    this.shows_comments = true;
                    this.comments
                        .update(cx, |comments, cx| comments.show_thread(*id, cx));
                    cx.notify();
                }
                EditorEvent::EditDate(request) => this.edit_date(request, window, cx),
            }),
            cx.subscribe_in(&comments, window, Self::comments_event),
            cx.on_app_quit(|this, cx| {
                this.save(cx);
                async {}
            }),
        ];
        let outline = cx.new(|cx| Outline::new(editor.clone(), cx));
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
            date_box: None,
            ask_prompt: None,
            picker: None,
            picker_place: Point::default(),
            picture: None,
            cover_move: None,
            outline,
            is_covered: false,
            find: None,
            comments,
            shows_comments: false,
            versions: None,
            page_menu: None,
            page_menu_place: Point::default(),
            database: None,
            properties: None,
            inline_databases,
            opener,
            peek: None,
            is_peek: false,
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
            | OpenNote::Locked { page, .. }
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
                Err(StoreError::Locked) => this.show_locked(page, window, cx),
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
        self.date_box = None;
        self.ask_prompt = None;
        self.picker = None;
        self.picture = None;
        self.cover_move = None;
        self.page_menu = None;
        self.database = None;
        self.properties = None;
        self.peek = None;
        self.versions = None;
        self.comments
            .update(cx, |comments, cx| comments.open(None, cx));
        self.inline_databases.borrow_mut().clear();
        let blank = Document::new(Vec::new());
        let old = self.editor.update(cx, |editor, cx| editor.open(blank, cx));
        if let OpenNote::Ready { page } = self.note
            && old.has_history()
        {
            self.edited_before.insert(page, old);
        }
        self.host_page.set(None);
        self.sub_pages.clear();
        // Notes that were deleted for good can't come back, and those with a
        // password must not stay in memory.
        let library = self.library.read(cx);
        self.edited_before
            .retain(|page, _| library.note(*page).is_some_and(|note| !note.sealed));
    }

    fn show_locked(&mut self, page: PageId, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let form = cx.new(|cx| PasswordForm::enter(library, window, cx));
        self.note = OpenNote::Locked { page, form };
        cx.notify();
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
        let has_checker = desktop::desktop(cx).is_some();
        let checks_spelling = has_checker && library.settings().check_spelling;
        let style = theme::editor(text_size(&self.library, cx), look, cx);
        let read_only = self.page().is_some_and(|page| self.is_read_only(page, cx));
        self.editor.update(cx, |editor, cx| {
            editor.set_style(style, cx);
            editor.set_read_only(read_only, cx);
            editor.set_sort_checked(sort_checked);
            editor.set_spelling(checks_spelling, cx);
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
        if let (LibraryEvent::NotesUnlocked, OpenNote::Locked { page, .. }) = (event, &self.note) {
            let page = *page;
            self.note = OpenNote::None;
            return self.open(Some(page), FocusOnOpen::Text, window, cx);
        }
        let OpenNote::Ready { page: open } = self.note else {
            return;
        };
        match event {
            LibraryEvent::SaveFailed
            | LibraryEvent::Notice(_)
            | LibraryEvent::NotesUnlocked
            | LibraryEvent::CommentsChanged { .. } => {}
            LibraryEvent::SaveNow => self.save(cx),
            LibraryEvent::NotesLocked => {
                if self.library.read(cx).is_sealed(open) {
                    self.save(cx);
                    self.close(cx);
                    self.title
                        .update(cx, |title, cx| title.set_value("", window, cx));
                    self.show_locked(open, window, cx);
                }
            }
            LibraryEvent::SyncedChanged { changed, by } => {
                if *by != Some(cx.entity_id()) {
                    self.editor.update(cx, |editor, cx| {
                        for (sync, blocks) in changed {
                            editor.update_synced(*sync, blocks, cx);
                        }
                        editor.relabel(cx);
                    });
                    self.sub_pages = self.sub_pages_now(cx);
                }
            }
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

    /// Puts the keys into whatever this shows.
    pub(crate) fn focus_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let OpenNote::Locked { form, .. } = &self.note {
            form.update(cx, |form, cx| form.focus(window, cx));
        } else if let Some(database) = &self.database {
            database.focus_handle(cx).focus(window, cx);
        } else {
            self.focus_on(FocusOnOpen::Text, window, cx);
        }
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
        self.comments
            .update(cx, |comments, cx| comments.open(Some(page), cx));
        self.update_databases(window, cx);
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
                this.update(cx, |this, cx| this.save_text(cx)).ok();
            });
            self.save_state = SaveState::Waiting { _timer: timer };
        }
    }

    /// Queues everything for saving that has changed, also what is still being
    /// typed in the cells of databases.
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        self.save_databases(cx);
        self.save_text(cx);
    }

    /// Saves the title and the text only, so that the editor of a cell that was
    /// just opened stays open.
    fn save_text(&mut self, cx: &mut Context<Self>) {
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
        // Detached, so other pages still hear of it if this pane closes.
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

    // Databases

    /// Shows the open page as a database or a row, if it is one.
    fn update_databases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let OpenNote::Ready { page } = self.note else {
            return;
        };
        let library = self.library.read(cx);
        let is_database = library.is_database(page);
        let parent = library.database_of(page);
        if !is_database {
            self.database = None;
        } else if self.database.is_none() {
            self.database = Some(self.database_view(page, Place::Page, window, cx));
        }
        let now = self.properties.as_ref().map(|view| view.read(cx).page());
        if now != parent {
            self.properties =
                parent.map(|parent| self.database_view(parent, Place::Row(page), window, cx));
        }
    }

    fn database_view(
        &self,
        page: PageId,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<DatabaseView> {
        let (library, opener) = (self.library.clone(), self.opener.clone());
        cx.new(|cx| DatabaseView::new(library, page, place, opener, window, cx))
    }

    /// Saves the cells that are being typed in, and the row in the peek.
    fn save_databases(&self, cx: &mut Context<Self>) {
        let inline: Vec<_> = self.inline_databases.borrow().values().cloned().collect();
        let own = [&self.database, &self.properties].into_iter().flatten();
        for view in own.cloned().chain(inline) {
            view.update(cx, |view, cx| view.save(cx));
        }
        if let Some(peek) = &self.peek {
            peek.pane.update(cx, |pane, cx| pane.save(cx));
        }
    }

    fn open_row(&mut self, row: OpenRow, window: &mut Window, cx: &mut Context<Self>) {
        let OpenRow { row, how, from } = row;
        // There is no second peek over a peek.
        if how == OpenIn::Full || self.is_peek {
            cx.emit(NotePaneEvent::OpenPage(PageLink::page(row)));
            return;
        }
        let library = self.library.clone();
        let is_untitled = library
            .read(cx)
            .note(row)
            .is_some_and(|note| note.title.is_empty());
        let focus = if is_untitled {
            FocusOnOpen::Title
        } else {
            FocusOnOpen::Text
        };
        let pane = match &self.peek {
            Some(peek) => peek.pane.clone(),
            None => cx.new(|cx| {
                let mut pane = Self::new(library, window, cx);
                pane.is_peek = true;
                pane
            }),
        };
        let events = cx.subscribe(&pane, |_, _, event: &NotePaneEvent, cx| match event {
            NotePaneEvent::OpenPage(link) => cx.emit(NotePaneEvent::OpenPage(*link)),
            NotePaneEvent::OpenPageInTab(link) => cx.emit(NotePaneEvent::OpenPageInTab(*link)),
            NotePaneEvent::OpenTag(tag) => cx.emit(NotePaneEvent::OpenTag(tag.clone())),
            NotePaneEvent::UseTemplate(page) => cx.emit(NotePaneEvent::UseTemplate(*page)),
        });
        pane.update(cx, |pane, cx| pane.open(Some(row), focus, window, cx));
        self.peek = Some(Peek {
            pane,
            how,
            from,
            _events: events,
        });
        cx.notify();
    }

    fn close_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(peek) = self.peek.take() else {
            return;
        };
        peek.pane.update(cx, |pane, cx| pane.save(cx));
        if let Some(from) = peek.from.upgrade() {
            from.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// Shows the row before or after the one in the peek.
    fn peek_neighbour(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(peek) = &self.peek else {
            return;
        };
        let next = self.neighbour_of(peek, forward, cx);
        if let Some(next) = next {
            let pane = peek.pane.clone();
            pane.update(cx, |pane, cx| {
                pane.open(Some(next), FocusOnOpen::Text, window, cx);
            });
            cx.notify();
        }
    }

    fn neighbour_of(&self, peek: &Peek, forward: bool, cx: &Context<Self>) -> Option<PageId> {
        let row = peek.pane.read(cx).page()?;
        peek.from.upgrade()?.read(cx).neighbour(row, forward)
    }

    #[cfg(test)]
    pub(crate) fn peek(&self) -> Option<&Entity<Self>> {
        self.peek.as_ref().map(|peek| &peek.pane)
    }

    #[cfg(test)]
    pub(crate) const fn database(&self) -> Option<&Entity<DatabaseView>> {
        self.database.as_ref()
    }

    fn render_peek(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let peek = self.peek.as_ref()?;
        let button = |id: &'static str, icon: IconName, hint: &'static str| {
            Button::new(id)
                .debug_selector(move || id.into())
                .ghost()
                .xsmall()
                .icon(icon)
                .tooltip(hint)
        };
        let move_to = |id: &'static str, icon: IconName, hint: &'static str, forward: bool| {
            let has_row = self.neighbour_of(peek, forward, cx).is_some();
            button(id, icon, hint).disabled(!has_row)
        };
        let previous = move_to(
            "previous-row",
            IconName::ChevronUp,
            "Previous (Ctrl+Shift+K)",
            false,
        );
        let next = move_to(
            "next-row",
            IconName::ChevronDown,
            "Next (Ctrl+Shift+J)",
            true,
        );
        let bar = h_flex()
            .flex_none()
            .gap_0p5()
            .px_2()
            .pt_1p5()
            .child(
                button("close-peek", IconName::ChevronsRight, "Close (Esc)")
                    .on_click(cx.listener(|this, _, window, cx| this.close_peek(window, cx))),
            )
            .child(
                button("peek-full", IconName::Maximize2, "Open as a full page").on_click(
                    cx.listener(|this, _, _, cx| {
                        let row = this
                            .peek
                            .as_ref()
                            .and_then(|peek| peek.pane.read(cx).page());
                        if let Some(row) = row {
                            cx.emit(NotePaneEvent::OpenPage(PageLink::page(row)));
                        }
                    }),
                ),
            )
            .child(previous.on_click(
                cx.listener(|this, _, window, cx| this.peek_neighbour(false, window, cx)),
            ))
            .child(next.on_click(
                cx.listener(|this, _, window, cx| this.peek_neighbour(true, window, cx)),
            ));
        let theme = cx.theme();
        let content = v_flex()
            .debug_selector(|| "peek".into())
            .key_context(actions::PEEK)
            .on_action(cx.listener(|this, _: &ClosePeek, window, cx| this.close_peek(window, cx)))
            .on_action(cx.listener(|this, _: &NextRow, window, cx| {
                this.peek_neighbour(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousRow, window, cx| {
                this.peek_neighbour(false, window, cx);
            }))
            .occlude()
            .relative()
            .border_color(theme.border)
            .shadow_lg()
            .child(theme::sheet(cx))
            .child(bar)
            .child(div().flex_1().min_h_0().child(peek.pane.clone()));
        let layer = match peek.how {
            OpenIn::Side | OpenIn::Full => div()
                .absolute()
                .top_0()
                .right_0()
                .h_full()
                .w(relative(0.6))
                .min_w(rems(22.))
                .max_w_full()
                .child(content.size_full().border_l_1()),
            OpenIn::Center => div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .bg(gpui::black().opacity(0.35))
                .px(relative(0.08))
                .py_6()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_peek(window, cx)),
                )
                .child(
                    content
                        .size_full()
                        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                        .border_1()
                        .rounded(theme.radius_lg)
                        .overflow_hidden(),
                ),
        };
        Some(layer.into_any_element())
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

    fn ask(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.new(|cx| AskPrompt::new(question, self.editor.clone(), window, cx));
        let subscription = cx.subscribe_in(&prompt, window, |this, _, AskClosed, window, cx| {
            this.ask_prompt = None;
            this.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
            cx.notify();
        });
        self.ask_prompt = Some((prompt, subscription));
        cx.notify();
    }

    fn show_picture(
        &mut self,
        picture: Entity<PictureView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription =
            cx.subscribe_in(&picture, window, |this, _, PictureClosed, window, cx| {
                this.picture = None;
                this.editor
                    .update(cx, |editor, cx| editor.focus(window, cx));
                cx.notify();
            });
        self.picture = Some((picture, subscription));
        cx.notify();
    }

    /// Hides live web pages while the window shows something else.
    pub(crate) fn set_covered(&mut self, covered: bool, cx: &mut Context<Self>) {
        if self.is_covered != covered {
            self.is_covered = covered;
            self.cover_web_pages(false, cx);
        }
    }

    fn cover_web_pages(&self, has_menu: bool, cx: &mut Context<Self>) {
        let covered = has_menu
            || self.is_covered
            || self.link_prompt.is_some()
            || self.date_box.is_some()
            || self.ask_prompt.is_some()
            || self.picker.is_some()
            || self.picture.is_some()
            || self.page_menu.is_some()
            || self.peek.is_some()
            || self.versions.is_some()
            || self.find.is_some();
        self.editor
            .update(cx, |editor, cx| editor.cover_web_pages(covered, cx));
    }

    // Buttons

    fn press_button(
        &mut self,
        block: BlockId,
        steps: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(button) = tars_data::Button::from_json(steps) else {
            return;
        };
        if self.page().is_none_or(|page| self.is_deleted(page, cx)) {
            return;
        }
        // The steps may read or change this page.
        self.save(cx);
        let (editor, pane) = (self.editor.clone(), cx.weak_entity());
        let insert = Rc::new(move |place, blocks, window: &mut Window, cx: &mut App| {
            editor.update(cx, |editor, cx| {
                editor.insert_for_button(block, place, blocks, window, cx)
            })
        });
        let open = Rc::new(move |page, _: &mut Window, cx: &mut App| {
            // An error here only means the window is closing.
            pane.update(cx, |_, cx| {
                cx.emit(NotePaneEvent::OpenPage(PageLink::page(page)));
            })
            .ok();
        });
        let pressed = Pressed {
            library: self.library.clone(),
            row: self.page(),
            insert: Some(insert),
            open,
        };
        button_run::run(pressed, button.steps, window, cx);
    }

    /// Keeps what was drawn, if its note is still open here.
    pub(crate) fn set_drawing(
        &mut self,
        page: PageId,
        block: BlockId,
        file: Option<StoredFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_open = matches!(self.note, OpenNote::Ready { page: open } if open == page);
        if !is_open || self.is_read_only(page, cx) {
            return false;
        }
        let is_set = self
            .editor
            .update(cx, |editor, cx| editor.set_drawing(block, file, window, cx));
        if is_set {
            self.edited(cx);
            self.save(cx);
        }
        is_set
    }

    fn edit_button(
        &mut self,
        block: BlockId,
        steps: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(button) = tars_data::Button::from_json(steps) else {
            let text = "This button was made by a newer version of Tars.";
            return window.push_notification(Notification::warning(text), cx);
        };
        let library = self.library.read(cx);
        let place = ButtonPlace {
            database: self.page().and_then(|page| library.database_of(page)),
            kind: ButtonKind::Block,
        };
        let editor = self.editor.clone();
        let done = Rc::new(
            move |button: tars_data::Button, window: &mut Window, cx: &mut App| match button
                .to_json()
            {
                Ok(steps) => editor.update(cx, |editor, cx| {
                    editor.set_button(block, steps.into(), window, cx);
                }),
                Err(error) => tracing::error!("could not keep a button: {error}"),
            },
        );
        open_button_form(self.library.clone(), place, &button, done, window, cx);
    }

    /// Tells that this page is only there to be copied.
    fn template_banner(&self, page: PageId, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let library = self.library.read(cx);
        let database = library.database_of(page);
        let text = match database.and_then(|database| library.note(database)) {
            Some(database) => {
                let name = database.display_title();
                format!("This is a template for new pages in {name}.")
            }
            None => "This is a template. It is not among your notes.".into(),
        };
        h_flex()
            .mx_6()
            .px_3()
            .py_1()
            .gap_2()
            .text_sm()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted)
            .child(div().flex_1().child(text))
            .when(database.is_none(), |banner| {
                banner.child(
                    Button::new("use-template")
                        .small()
                        .ghost()
                        .icon(Icon::new(IconName::Plus))
                        .label("New note from this")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(NotePaneEvent::UseTemplate(page));
                        })),
                )
            })
    }

    // Synced blocks

    /// Explains what happens to the other places before the original goes.
    pub(crate) fn confirm_end_sync(
        &self,
        block: BlockId,
        sync: SyncId,
        deletes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.read(cx);
        let pages = library.synced_elsewhere(sync, self.page());
        let here = self
            .editor
            .read(cx)
            .document()
            .synced()
            .filter(|(_, other, _)| *other == sync)
            .count()
            .saturating_sub(1);
        let places = places_label(here, pages);
        let pane = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let button = |id: &'static str, label: &'static str, deletes_copies| {
                let pane = pane.clone();
                Button::new(id).label(label).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    // An error here only means the window is closing.
                    pane.update(cx, |pane, cx| {
                        pane.end_sync(block, sync, deletes, deletes_copies, window, cx);
                    })
                    .ok();
                })
            };
            let (title, text) = if deletes {
                (
                    "Delete the original synced block?",
                    format!(
                        "Its content also shows {places}. Keep it there as ordinary blocks that \
                         no longer change together, or delete it everywhere."
                    ),
                )
            } else {
                (
                    "Stop syncing everywhere?",
                    format!(
                        "Its content also shows {places}. Every place keeps it as ordinary \
                         blocks, which no longer change together."
                    ),
                )
            };
            let buttons = h_flex()
                .w_full()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("cancel-end-sync")
                        .label("Cancel")
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .when(deletes, |row| {
                    row.child(button("delete-copies", "Delete everywhere", true).danger())
                })
                .child(if deletes {
                    button("keep-copies", "Keep the copies", false).primary()
                } else {
                    button("unsync-all", "Stop syncing", false).primary()
                });
            dialog
                .title(title)
                .child(div().text_sm().child(text))
                .footer(buttons)
        });
    }

    pub(crate) fn end_sync(
        &mut self,
        block: BlockId,
        sync: SyncId,
        deletes_original: bool,
        deletes_copies: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The other pages take the content as it is now.
        self.save(cx);
        let copies = if deletes_copies {
            Copies::Delete
        } else {
            Copies::Keep
        };
        let page = self.page();
        self.library
            .update(cx, |library, cx| library.end_sync(sync, copies, page, cx));
        self.editor.update(cx, |editor, cx| {
            editor.end_sync(sync, block, deletes_original, deletes_copies, window, cx);
        });
        // At once, so that what is stored fits together.
        self.edited(cx);
        self.save(cx);
    }

    fn edit_date(&mut self, request: &DateRequest, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| DateBox::new(request, window, cx));
        let at = request.at;
        let subscription =
            cx.subscribe_in(
                &view,
                window,
                move |this, _, event, window, cx| match event {
                    DateBoxEvent::Changed(moment) => this.editor.update(cx, |editor, cx| {
                        editor.set_date(at, moment.date, moment.time, moment.remind, window, cx);
                    }),
                    DateBoxEvent::Closed => {
                        this.date_box = None;
                        this.focus_on(FocusOnOpen::Text, window, cx);
                        cx.notify();
                    }
                },
            );
        self.date_box = Some(OpenDate {
            view,
            bounds: request.bounds,
            _subscription: subscription,
        });
        cx.notify();
    }

    // Comments and old versions

    fn comments_event(
        &mut self,
        comments: &Entity<CommentsPanel>,
        event: &CommentsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            CommentsEvent::MarksChanged => {
                let marks = comments.read(cx).marks();
                self.editor
                    .update(cx, |editor, cx| editor.set_comments(marks, cx));
                cx.notify();
            }
            CommentsEvent::Removed(id) => self
                .editor
                .update(cx, |editor, cx| editor.remove_comment(*id, window, cx)),
            CommentsEvent::GoTo(id, about) => self.editor.update(cx, |editor, cx| {
                editor.go_to_comment(*id, about, window, cx);
            }),
            CommentsEvent::Close => self.toggle_comments(window, cx),
        }
    }

    pub(crate) fn toggle_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shows_comments = !self.shows_comments;
        if !self.shows_comments {
            self.focus_on(FocusOnOpen::Text, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn show_versions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let OpenNote::Ready { page } = self.note else {
            return;
        };
        self.save(cx);
        let library = self.library.clone();
        let look = library.read(cx).note(page).map(|note| note.look);
        let style = theme::editor(text_size(&library, cx), look.unwrap_or_default(), cx);
        let host = Rc::new(LibraryHost {
            library: library.clone(),
            page: Rc::new(Cell::new(Some(page))),
            files: library.read(cx).files(),
            databases: Databases::default(),
            opener: self.opener.clone(),
        });
        let view = cx.new(|cx| VersionsView::new(library, page, style, host, window, cx));
        let subscription = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
            this.versions = None;
            if let VersionsEvent::Restore(title, blocks) = event {
                this.restore(title, blocks.clone(), window, cx);
            }
            this.focus_on(FocusOnOpen::Text, window, cx);
            cx.notify();
        });
        self.versions = Some((view, subscription));
        cx.notify();
    }

    fn restore(
        &mut self,
        title: &str,
        blocks: Vec<Block>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let OpenNote::Ready { page } = self.note else {
            return;
        };
        self.save(cx);
        self.library
            .update(cx, |library, cx| library.keep_version(page, cx));
        self.editor
            .update(cx, |editor, cx| editor.restore(blocks, window, cx));
        self.title.update(cx, |input, cx| {
            input.set_value(title.to_owned(), window, cx);
        });
        self.edited(cx);
        self.save(cx);
    }

    // Icon and cover

    pub(crate) fn pick(&mut self, kind: PickerKind, window: &mut Window, cx: &mut Context<Self>) {
        let OpenNote::Ready { page } = self.note else {
            return;
        };
        let place = self.picker_place;
        let library = self.library.clone();
        let picker = cx.new(|cx| PagePicker::new(library, page, kind, place, window, cx));
        let subscription = cx.subscribe_in(&picker, window, |this, _, PickerClosed, window, cx| {
            this.picker = None;
            this.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
            cx.notify();
        });
        self.picker = Some((picker, subscription));
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) const fn is_picking(&self) -> bool {
        self.picker.is_some()
    }

    fn finish_cover_move(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(moved) = self.cover_move.take() else {
            return;
        };
        if keep && let OpenNote::Ready { page } = self.note {
            self.library.update(cx, |library, cx| {
                let cover = library.note(page).and_then(|note| note.cover.clone());
                if let Some(mut cover) = cover {
                    cover.position = moved.position;
                    library.set_cover(page, Some(cover), cx);
                }
            });
        }
        cx.notify();
    }

    fn cover(
        &self,
        cover: &Cover,
        read_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut shown = cover.clone();
        if let Some(moved) = &self.cover_move {
            shown.position = moved.position;
        }
        let library = self.library.clone();
        let picture = library.update(cx, |library, cx| render_cover(&shown, library, window, cx));
        let button = |id: &'static str, label: &'static str| {
            Button::new(id).xsmall().secondary().label(label)
        };
        let buttons = h_flex()
            .debug_selector(|| "cover-buttons".into())
            .absolute()
            .bottom_2()
            .right_4()
            .gap_1()
            .map(|row| {
                if self.cover_move.is_some() {
                    return row
                        .occlude()
                        .child(button("save-cover", "Save position").on_click(
                            cx.listener(|this, _, _, cx| this.finish_cover_move(true, cx)),
                        ))
                        .child(button("cancel-cover", "Cancel").on_click(
                            cx.listener(|this, _, _, cx| this.finish_cover_move(false, cx)),
                        ));
                }
                let position = cover.position;
                // Blocking the mouse here would end the hover that shows them.
                row.invisible()
                    .group_hover(COVER, |row| row.visible())
                    .child(button("change-cover", "Change cover").on_click(
                        cx.listener(|this, _, window, cx| this.pick(PickerKind::Cover, window, cx)),
                    ))
                    .when(matches!(cover.picture, CoverPicture::Image(_)), |row| {
                        row.child(button("move-cover", "Reposition").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.cover_move = Some(CoverMove {
                                    position,
                                    drag: None,
                                });
                                cx.notify();
                            },
                        )))
                    })
            });
        div()
            .id("cover")
            .debug_selector(|| "cover".into())
            .group(COVER)
            .relative()
            .flex_none()
            .w_full()
            .h(COVER_HEIGHT)
            .overflow_hidden()
            .child(picture)
            .when(self.cover_move.is_some(), |area| {
                area.cursor_row_resize()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, _| {
                            if let Some(moved) = &mut this.cover_move {
                                moved.drag = Some((event.position.y, moved.position));
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                        let Some(moved) = &mut this.cover_move else {
                            return;
                        };
                        match moved.drag {
                            Some((from, start)) if event.dragging() => {
                                let height = COVER_HEIGHT.to_pixels(window.rem_size());
                                moved.position =
                                    moved_cover(start, event.position.y - from, height);
                                cx.notify();
                            }
                            Some(_) => moved.drag = None,
                            None => {}
                        }
                    }))
            })
            .when(!read_only, |area| area.child(buttons))
    }

    /// The icon, and buttons to add what the page doesn't have yet.
    fn icon_row(
        &self,
        icon: Option<&PageIcon>,
        has_cover: bool,
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let pane = cx.entity();
        let measure = canvas(
            move |bounds, _, cx| {
                pane.update(cx, |pane, _| pane.picker_place = bounds.bottom_left());
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent;
        let picture = icon.map(|icon| {
            let library = self.library.read(cx);
            page_icon(Some(icon), 2.75, muted, library, cx)
        });
        let button = |id: &'static str, name, label: &'static str, kind| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(Icon::new(name))
                .label(label)
                .text_color(muted)
                .on_click(cx.listener(move |this, _, window, cx| this.pick(kind, window, cx)))
        };
        h_flex()
            .relative()
            .min_h(rems(1.5))
            .px(Rems(TITLE_PADDING))
            .gap_2()
            .items_end()
            .child(measure)
            .children(picture.map(|picture| {
                div()
                    .id("page-icon")
                    .map(|area| pressable(area, Role::Button, "Page icon", cx))
                    .p_1()
                    .rounded(cx.theme().radius)
                    .child(picture)
                    .when(!read_only, |area| {
                        area.cursor_pointer()
                            .hover(move |area| area.bg(hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pick(PickerKind::Icon, window, cx);
                            }))
                    })
            }))
            .when(!read_only, |row| {
                row.child(
                    h_flex()
                        .gap_1()
                        .invisible()
                        .group_hover(HEAD, |row| row.visible())
                        .when(icon.is_none(), |row| {
                            row.child(button(
                                "add-icon",
                                IconName::FaceSlightlySmiling,
                                "Add icon",
                                PickerKind::Icon,
                            ))
                        })
                        .when(!has_cover, |row| {
                            row.child(button(
                                "add-cover",
                                IconName::Image,
                                "Add cover",
                                PickerKind::Cover,
                            ))
                        }),
                )
            })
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
        let document = self.editor.read(cx);
        let size = count_text(document.blocks());
        let is_blank = document.document().is_blank();
        let library = self.library.clone();
        let pane = cx.weak_entity();
        let menu = PopupMenu::build(window, cx, |menu, window, cx| {
            // Otherwise it's half the window, which cuts it off.
            let menu = menu.max_h(window.viewport_size().height * 0.9);
            page_menu(menu, &library, &pane, page, size, is_blank, cx)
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
            .flex()
            // It can be over a cover of any colour.
            .rounded(cx.theme().radius)
            .bg(cx.theme().background.opacity(0.7))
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
            .child(self.comments_button(cx))
            .child(
                Button::new("page-options")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Ellipsis))
                    .tooltip(shortcuts::tip("Page options", "Ctrl+Shift+O", cx))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_page_options(window, cx)),
                    ),
            )
    }

    fn comments_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.comments.read(cx).open_count();
        Button::new("comments")
            .ghost()
            .small()
            .icon(Icon::new(IconName::MessageSquare))
            .when(count > 0, |button| button.label(count.to_string()))
            .tooltip("Show or hide comments")
            .debug_selector(|| "comments-button".into())
            .on_click(cx.listener(|this, _, window, cx| this.toggle_comments(window, cx)))
    }

    fn date_line(&self, page: PageId, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library.read(cx);
        let shown = library.settings().note_date;
        let text = library.note(page).map(|note| {
            let text = match shown {
                NoteDate::Edited => dates::long(note.edited_at),
                NoteDate::Created => format!("Created: {}", dates::long(note.created_at)),
            };
            theme::label(&text, cx)
        });
        div().flex_none().child(
            div()
                .id("note-date")
                .map(|line| pressable(line, Role::Button, text.clone().unwrap_or_default(), cx))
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
        let muted = cx.theme().muted_foreground;
        let library = self.library.read(cx);
        let around: Vec<(PageId, SharedString, Option<AnyElement>)> = library
            .ancestors(page)
            .into_iter()
            .map(|note| {
                let icon = note.icon.as_ref();
                let icon = icon.map(|icon| page_icon(Some(icon), 0.85, muted, library, cx));
                (note.id, note.display_title().to_owned().into(), icon)
            })
            .collect();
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
        let sealed = self.library.read(cx).is_sealed(page).then(|| {
            Button::new("lock-now")
                .ghost()
                .xsmall()
                .icon(Icon::new(IconName::LockOpen))
                .label("Lock now")
                .tooltip("Close every locked note")
                .debug_selector(|| "lock-now".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.library.update(cx, |library, cx| library.lock_all(cx));
                }))
        });
        let crumbs = around.into_iter().flat_map(|(id, title, icon)| {
            let crumb = h_flex()
                .id(SharedString::from(format!("crumb-{id}")))
                .map(|crumb| pressable(crumb, Role::Link, title.clone(), cx))
                .max_w(rems(10.))
                .gap_1()
                .cursor_pointer()
                .hover(|crumb| crumb.underline())
                .children(icon)
                .child(div().min_w_0().truncate().child(title))
                .on_click(cx.listener(move |_, click: &ClickEvent, _, cx| {
                    let link = PageLink::page(id);
                    cx.emit(if click.modifiers().secondary(cx) {
                        NotePaneEvent::OpenPageInTab(link)
                    } else {
                        NotePaneEvent::OpenPage(link)
                    });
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
                    .children(locked)
                    .children(sealed),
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

    fn archived_banner(
        &self,
        page: PageId,
        date: jiff::Timestamp,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .mx_6()
            .px_3()
            .py_1()
            .gap_2()
            .text_sm()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted)
            .child(div().flex_1().min_w_0().child(format!(
                "Archived on {}. It is hidden from lists and search, but links to it still work.",
                dates::day(date)
            )))
            .child(
                Button::new("unarchive")
                    .small()
                    .ghost()
                    .icon(Icon::new(IconName::Undo2))
                    .label("Take out of the archive")
                    .debug_selector(|| "unarchive".into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.library
                            .update(cx, |library, cx| library.unarchive(page, cx));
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The window can't be asked before it was drawn once.
        let has_menu = self.editor.read(cx).has_web_pages()
            && window
                .context_stack()
                .iter()
                .any(|context| context.contains(MENU));
        self.cover_web_pages(has_menu, cx);
        let page = match &self.note {
            OpenNote::None => return Self::message("No note selected", cx),
            // Loading takes a moment at most, so a label would only flicker.
            OpenNote::Loading { .. } => return v_flex().size_full(),
            OpenNote::Failed { .. } => return Self::message("This note could not be opened", cx),
            OpenNote::Locked { page, form } => {
                let title = self.library.read(cx).title(*page).unwrap_or_default();
                let title = SharedString::from(title.to_string());
                let content = locked_note(title, form.clone(), cx);
                return v_flex().size_full().child(content);
            }
            OpenNote::Ready { page } => *page,
        };
        let deleted = self.is_deleted(page, cx);
        let read_only = self.is_read_only(page, cx);
        let text_size = text_size(&self.library, cx);
        let library = self.library.read(cx);
        let shows_outline = library.settings().show_outline;
        let is_template = library.note(page).is_some_and(|note| note.is_template);
        let archived = library.note(page).and_then(|note| note.archived_at);
        let (look, icon, cover) = library
            .note(page)
            .map(|note| (note.look, note.icon.clone(), note.cover.clone()))
            .unwrap_or_default();
        let style = theme::editor(text_size, look, cx);
        let editor = self.editor.read(cx);
        let readable = editor.document().is_editable();
        let scroll = editor.list_state().clone();

        let has_cover = cover.is_some();
        let cover = cover.map(|cover| self.cover(&cover, read_only, window, cx));

        let content = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .when(!has_cover, |pane| pane.pt_3())
            .gap_2()
            .children(cover)
            .child(self.top_line(page, cx))
            .when(deleted, |pane| pane.child(self.deleted_banner(page, cx)))
            .when_some(archived.filter(|_| !deleted), |pane, date| {
                pane.child(self.archived_banner(page, date, cx))
            })
            .when(is_template && !deleted, |pane| {
                pane.child(self.template_banner(page, cx))
            })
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
                    .group(HEAD)
                    .w_full()
                    .mx_auto()
                    // In line with the text under it.
                    .px(Rems(style.margin.0 - TITLE_PADDING))
                    .when_some(
                        style.column_width().filter(|_| self.database.is_none()),
                        |title, width| title.max_w(width),
                    )
                    .when_some(style.font, |title, font| title.font_family(font))
                    .child(self.icon_row(icon.as_ref(), has_cover, read_only, cx))
                    .child(div().when_some(style.heading_font, |title, font| title.font_family(font)).child(
                    Input::new(&self.title)
                        .appearance(false)
                        .readonly(read_only)
                        .aria_label("Title")
                        .h(rems(text_size * 2.6))
                        .text_size(rems(text_size * 1.7))
                        // The default is too short for text this large.
                        .line_height(gpui::relative(1.35))
                        .font_weight(gpui::FontWeight::BOLD),
                ))
                    .children(
                        theme::title_line(
                            self.title.read(cx).value(),
                            window.rem_size() * (text_size * 1.7),
                            cx,
                        )
                        .map(|line| div().px(Rems(TITLE_PADDING)).child(line)),
                    )
                    .children(
                        self.backlinks(page, cx)
                            .map(|button| h_flex().px(Rems(0.25)).child(button)),
                    )
                    .children(self.properties.clone().map(|properties| {
                        div()
                            .id("properties")
                            // Room is left for the text of the page.
                            .max_h(window.viewport_size().height * 0.5)
                            .child(properties)
                            .overflow_y_scrollbar()
                    })),
            )
            .child(match &self.database {
                Some(database) => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(database.clone())
                    .into_any_element(),
                None => div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .pb_2()
                    .child(self.editor.clone())
                    .when(shows_outline, |area| area.child(self.outline.clone()))
                    .vertical_scrollbar(&scroll)
                    .into_any_element(),
            })
            .child(self.page_options_button(cx))
            .children(
                self.find
                    .as_ref()
                    .map(|(find, _)| div().absolute().right_4().top_10().child(find.clone())),
            )
            .children(self.link_prompt.as_ref().map(|(prompt, _)| prompt.clone()))
            .children(self.date_box.as_ref().map(|open| {
                let place = open.bounds.bottom_left() + point(px(0.), px(4.));
                let content = popup_box(cx).child(open.view.clone());
                deferred(
                    anchored()
                        .position(place)
                        .snap_to_window_with_margin(px(8.))
                        .child(content),
                )
                .with_priority(1)
            }))
            .children(self.ask_prompt.as_ref().map(|(prompt, _)| prompt.clone()))
            .children(self.picker.as_ref().map(|(picker, _)| picker.clone()))
            .children(self.picture.as_ref().map(|(picture, _)| picture.clone()))
            .children(self.page_menu.as_ref().map(|(menu, _)| {
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .position(self.page_menu_place)
                        .snap_to_window_with_margin(px(8.))
                        .child(menu.clone()),
                )
            }))
            .children(self.render_peek(cx));
        let comments = self.shows_comments.then(|| {
            div()
                .flex_none()
                .w(rems(18.))
                .h_full()
                .child(self.comments.clone())
        });
        div()
            .flex()
            .size_full()
            .relative()
            .child(content)
            .children(comments)
            .children(self.versions.as_ref().map(|(view, _)| view.clone()))
    }
}

/// Where a dragged cover is, from where it was and how far the mouse went.
/// Dragging down shows a higher part of the picture.
fn moved_cover(start: u16, by: Pixels, height: Pixels) -> u16 {
    let moved = f32::from(start) - by / height * 1000.;
    moved.clamp(0., 1000.) as u16
}

/// Where else some synced content is, such as "in 1 other place on this page
/// and on 2 other pages".
fn places_label(here: usize, pages: usize) -> String {
    let plural = |count: usize, one: &str, more: &str| {
        let noun = if count == 1 { one } else { more };
        format!("{count} other {noun}")
    };
    let here = (here > 0).then(|| format!("in {} on this page", plural(here, "place", "places")));
    let pages = (pages > 0).then(|| format!("on {}", plural(pages, "page", "pages")));
    match (here, pages) {
        (Some(here), Some(pages)) => format!("{here} and {pages}"),
        (Some(place), None) | (None, Some(place)) => place,
        (None, None) => "nowhere else".into(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_a_cover_down_shows_a_higher_part() {
        assert_eq!(moved_cover(500, px(36.), px(144.)), 250);
        assert_eq!(moved_cover(500, px(-36.), px(144.)), 750);
        assert_eq!(moved_cover(100, px(144.), px(144.)), 0);
        assert_eq!(moved_cover(900, px(-144.), px(144.)), 1000);
    }

    #[test]
    fn the_places_of_synced_blocks_are_counted_in_words() {
        assert_eq!(places_label(0, 1), "on 1 other page");
        assert_eq!(places_label(2, 0), "in 2 other places on this page");
        assert_eq!(
            places_label(1, 3),
            "in 1 other place on this page and on 3 other pages"
        );
    }
}
