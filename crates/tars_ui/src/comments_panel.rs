//! The comments beside a page.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, FocusHandle, SharedString, Subscription, Task,
    Window, div, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{DropdownMenu as _, PopupMenuItem},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{About, Comment, CommentId, Comments, PageId, Thread, now, toggle_reaction};
use tars_editor::{BlockComments, CommentMarks, search_emojis};

use crate::{
    actions::{self, CloseComments},
    dates,
    library::{Library, LibraryEvent},
};

/// Emojis in the box that adds a reaction: in a row, and in all.
const IN_A_ROW: usize = 8;
const MOST_EMOJIS: usize = 40;
/// Offered before anything is typed.
const USUAL: [&str; 16] = [
    "👍", "❤️", "🎉", "😂", "😮", "😢", "🙏", "👀", "✅", "❌", "❓", "❗", "🔥", "💡", "⭐", "🚀",
];

pub(crate) enum CommentsEvent {
    /// Other text or blocks have comments now.
    MarksChanged,
    /// The text of a comment must no longer be marked.
    Removed(CommentId),
    /// Show what a comment is about.
    GoTo(CommentId, About),
    Close,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Shown {
    #[default]
    Open,
    Resolved,
}

/// What is being written.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Writing {
    New(Thread),
    Reply(CommentId),
    Edit {
        thread: CommentId,
        comment: CommentId,
    },
}

/// What gets a reaction: a comment, or what the thread is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reacting {
    thread: CommentId,
    comment: Option<CommentId>,
}

pub(crate) struct CommentsPanel {
    library: Entity<Library>,
    page: Option<PageId>,
    comments: Comments,
    shown: Shown,
    writing: Option<Writing>,
    text: Entity<TextareaState>,
    reacting: Option<Reacting>,
    emoji: Entity<InputState>,
    /// The thread that the user clicked in the page.
    highlighted: Option<CommentId>,
    load: Option<Task<()>>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<CommentsEvent> for CommentsPanel {}

impl CommentsPanel {
    pub(crate) fn new(
        library: Entity<Library>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Add a comment")
                .auto_grow(1, 8)
                .submit_on_enter(true)
        });
        let emoji = cx.new(|cx| InputState::new(window, cx).placeholder("Search emoji"));
        let subscriptions = [
            cx.subscribe_in(&text, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { shift: false, .. } => this.finish_writing(window, cx),
                InputEvent::PressEnter { .. }
                | InputEvent::Change
                | InputEvent::Focus
                | InputEvent::Blur => {}
            }),
            cx.subscribe(&emoji, |this, _, event, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    if let Some(first) = this.found_emojis(cx).first() {
                        this.react(first, cx);
                    }
                }
                InputEvent::Focus | InputEvent::Blur => {}
            }),
            cx.subscribe(&library, |this, _, event, cx| {
                if let LibraryEvent::CommentsChanged { page, by } = event
                    && Some(*page) == this.page
                    && *by != cx.entity_id()
                {
                    this.load(cx);
                }
            }),
        ];
        Self {
            library,
            page: None,
            comments: Comments::default(),
            shown: Shown::Open,
            writing: None,
            text,
            reacting: None,
            emoji,
            highlighted: None,
            load: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Shows the comments of another page.
    pub(crate) fn open(&mut self, page: Option<PageId>, cx: &mut Context<Self>) {
        self.page = page;
        self.comments = Comments::default();
        self.shown = Shown::Open;
        self.writing = None;
        self.reacting = None;
        self.highlighted = None;
        self.load = None;
        if page.is_some() {
            self.load(cx);
        }
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.page else {
            return;
        };
        let comments = self.library.read(cx).comments(page);
        self.load = Some(cx.spawn(async move |this, cx| {
            let comments = comments.await;
            // An error here only means the panel is gone.
            this.update(cx, |this, cx| match comments {
                Ok(comments) => {
                    this.comments = comments;
                    cx.emit(CommentsEvent::MarksChanged);
                    cx.notify();
                }
                Err(error) => tracing::error!(
                    error = &error as &dyn std::error::Error,
                    "could not read comments"
                ),
            })
            .ok();
        }));
    }

    pub(crate) fn open_count(&self) -> usize {
        let threads = self.comments.threads.iter();
        threads
            .filter(|thread| thread.is_open() && !thread.comments.is_empty())
            .count()
    }

    /// What the page must mark.
    pub(crate) fn marks(&self) -> CommentMarks {
        let mut marks = CommentMarks::default();
        for thread in self.comments.threads.iter().filter(|one| one.is_open()) {
            match &thread.about {
                About::Page => {}
                About::Text { .. } => _ = marks.text.insert(thread.id),
                About::Block(block) => {
                    let comments = BlockComments {
                        thread: thread.id,
                        count: thread.comments.len(),
                        reactions: thread.reactions.clone(),
                    };
                    marks.blocks.insert(*block, comments);
                }
            }
        }
        if let Some(Writing::New(thread)) = &self.writing
            && matches!(thread.about, About::Text { .. })
        {
            marks.text.insert(thread.id);
        }
        marks
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.comments.remove_empty();
        if let Some(page) = self.page {
            let (comments, by) = (self.comments.clone(), cx.entity_id());
            self.library.update(cx, |library, cx| {
                library.save_comments(page, comments, by, cx);
            });
        }
        cx.emit(CommentsEvent::MarksChanged);
        cx.notify();
    }

    /// The open thread about the same block, if there is one.
    fn thread_about(&self, about: &About) -> Option<CommentId> {
        let threads = self.comments.threads.iter();
        threads
            .filter(|thread| thread.is_open() && matches!(about, About::Block(_)))
            .find(|thread| thread.about == *about)
            .map(|thread| thread.id)
    }

    /// Starts a comment on something in the page, or reacts to it.
    pub(crate) fn comment(
        &mut self,
        id: CommentId,
        about: About,
        reaction: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shown = Shown::Open;
        let known = self.thread_about(&about);
        let thread = Thread {
            id,
            ..Thread::new(about)
        };
        match (reaction, known) {
            (Some(emoji), known) => {
                let id = known.unwrap_or(id);
                if known.is_none() {
                    self.comments.threads.push(thread);
                }
                if let Some(thread) = self.comments.thread_mut(id) {
                    toggle_reaction(&mut thread.reactions, emoji);
                }
                self.highlighted = Some(id);
                self.changed(cx);
            }
            (None, Some(known)) => self.write(Writing::Reply(known), "", window, cx),
            (None, None) => self.write(Writing::New(thread), "", window, cx),
        }
    }

    /// Shows a thread that was clicked in the page.
    pub(crate) fn show_thread(&mut self, id: CommentId, cx: &mut Context<Self>) {
        self.shown = Shown::Open;
        self.highlighted = Some(id);
        cx.notify();
    }

    fn write(&mut self, writing: Writing, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_writing(cx);
        self.reacting = None;
        self.highlighted = match &writing {
            Writing::New(thread) => Some(thread.id),
            Writing::Reply(thread) | Writing::Edit { thread, .. } => Some(*thread),
        };
        self.writing = Some(writing);
        self.text.update(cx, |input, cx| {
            input.set_value(text.to_owned(), window, cx);
            input.focus(window, cx);
        });
        cx.emit(CommentsEvent::MarksChanged);
        cx.notify();
    }

    /// Gives up what is being written.
    fn stop_writing(&mut self, cx: &mut Context<Self>) {
        if let Some(Writing::New(thread)) = self.writing.take()
            && matches!(thread.about, About::Text { .. })
        {
            cx.emit(CommentsEvent::Removed(thread.id));
        }
        cx.notify();
    }

    fn finish_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value();
        let text = text.trim();
        if text.is_empty() {
            return self.stop_writing(cx);
        }
        match self.writing.take() {
            None => return,
            Some(Writing::New(mut thread)) => {
                thread.comments.push(Comment::new(text));
                self.comments.threads.push(thread);
            }
            Some(Writing::Reply(thread)) => {
                if let Some(thread) = self.comments.thread_mut(thread) {
                    thread.comments.push(Comment::new(text));
                }
            }
            Some(Writing::Edit { thread, comment }) => {
                let thread = self.comments.thread_mut(thread);
                let found = thread.and_then(|thread| {
                    let mut comments = thread.comments.iter_mut();
                    comments.find(|one| one.id == comment)
                });
                if let Some(comment) = found.filter(|comment| *comment.text != *text) {
                    comment.text = text.into();
                    comment.edited_at = Some(now());
                }
            }
        }
        self.focus.focus(window, cx);
        self.changed(cx);
    }

    fn resolve(&mut self, id: CommentId, cx: &mut Context<Self>) {
        if let Some(thread) = self.comments.thread_mut(id) {
            thread.resolved_at = thread.is_open().then(now);
            self.changed(cx);
        }
    }

    fn delete(&mut self, thread: CommentId, comment: CommentId, cx: &mut Context<Self>) {
        self.comments.delete(thread, comment);
        if self.comments.thread(thread).is_none() {
            cx.emit(CommentsEvent::Removed(thread));
        }
        self.changed(cx);
    }

    // Reactions

    fn found_emojis(&self, cx: &Context<Self>) -> Vec<&'static str> {
        let typed = self.emoji.read(cx).value();
        if typed.trim().is_empty() {
            return USUAL.to_vec();
        }
        let mut found = search_emojis(&typed);
        found.truncate(MOST_EMOJIS);
        found
    }

    fn react(&mut self, emoji: &str, cx: &mut Context<Self>) {
        if let Some(to) = self.reacting.take() {
            self.toggle(to, emoji, cx);
        }
    }

    fn toggle(&mut self, to: Reacting, emoji: &str, cx: &mut Context<Self>) {
        let Some(thread) = self.comments.thread_mut(to.thread) else {
            return;
        };
        match to.comment {
            None => toggle_reaction(&mut thread.reactions, emoji),
            Some(id) => {
                let comment = thread.comments.iter_mut().find(|one| one.id == id);
                if let Some(comment) = comment {
                    toggle_reaction(&mut comment.reactions, emoji);
                }
            }
        }
        if thread.comments.is_empty() && thread.reactions.is_empty() {
            cx.emit(CommentsEvent::Removed(to.thread));
        }
        self.changed(cx);
    }

    fn start_reacting(&mut self, to: Reacting, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_writing(cx);
        self.reacting = (self.reacting != Some(to)).then_some(to);
        self.emoji.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    fn reactions(&self, to: Reacting, reactions: &[Arc<str>], cx: &Context<Self>) -> Option<Div> {
        let is_picking = self.reacting == Some(to);
        if reactions.is_empty() && !is_picking {
            return None;
        }
        let theme = cx.theme();
        let hover = theme.accent;
        let chips = reactions.iter().enumerate().map(|(index, emoji)| {
            let emoji = emoji.clone();
            div()
                .id(SharedString::from(format!("reaction-{}-{index}", key(to))))
                .px_1p5()
                .rounded_full()
                .border_1()
                .border_color(theme.border)
                .text_xs()
                .cursor_pointer()
                .hover(move |chip| chip.bg(hover))
                .child(SharedString::from(emoji.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle(to, &emoji, cx)))
        });
        let picker = is_picking.then(|| {
            let emojis = self.found_emojis(cx);
            let rows = emojis.chunks(IN_A_ROW).enumerate().map(|(row, emojis)| {
                h_flex().children(emojis.iter().enumerate().map(|(column, emoji)| {
                    let emoji = *emoji;
                    h_flex()
                        .id(("pick-reaction", row * IN_A_ROW + column))
                        .size(rems(1.75))
                        .justify_center()
                        .rounded(theme.radius)
                        .cursor_pointer()
                        .hover(move |cell| cell.bg(hover))
                        .child(emoji)
                        .on_click(cx.listener(move |this, _, _, cx| this.react(emoji, cx)))
                }))
            });
            v_flex()
                .w_full()
                .gap_1()
                .child(Input::new(&self.emoji).small())
                .children(rows)
        });
        Some(
            h_flex()
                .flex_wrap()
                .gap_1()
                .children(chips)
                .children(picker),
        )
    }

    // Drawing

    fn writer(&self, cx: &Context<Self>) -> Div {
        v_flex()
            .gap_1()
            .child(Textarea::new(&self.text).small().aria_label("Comment"))
            .child(
                h_flex()
                    .justify_end()
                    .gap_1()
                    .child(
                        Button::new("cancel-comment")
                            .ghost()
                            .xsmall()
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| this.stop_writing(cx))),
                    )
                    .child(
                        Button::new("send-comment")
                            .primary()
                            .xsmall()
                            .label("Save")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.finish_writing(window, cx)),
                            ),
                    ),
            )
    }

    /// What a thread is about. A click goes there.
    fn about(&self, thread: &Thread, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let text: SharedString = match &thread.about {
            About::Page => "This page".into(),
            About::Block(_) => "A block".into(),
            About::Text { quote } => quote.to_string().into(),
        };
        let is_text = matches!(thread.about, About::Text { .. });
        let (id, about) = (thread.id, thread.about.clone());
        div()
            .id(SharedString::from(format!("about-{id}")))
            .min_w_0()
            .flex_1()
            .truncate()
            .text_xs()
            .text_color(theme.muted_foreground)
            .when(is_text, |line| {
                line.pl_2().border_l_2().border_color(theme.warning)
            })
            .when(thread.about != About::Page, |line| {
                line.cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(CommentsEvent::GoTo(id, about.clone()));
                    }))
            })
            .child(text)
            .into_any_element()
    }

    fn comment_row(&self, thread: &Thread, comment: &Comment, cx: &Context<Self>) -> AnyElement {
        let (thread, id) = (thread.id, comment.id);
        let writing = Writing::Edit {
            thread,
            comment: id,
        };
        if self.writing.as_ref() == Some(&writing) {
            return self.writer(cx).into_any_element();
        }
        let theme = cx.theme();
        let edited = if comment.edited_at.is_some() {
            " (edited)"
        } else {
            ""
        };
        let date = format!("{}{edited}", dates::long(comment.created_at));
        let this = cx.weak_entity();
        let text = comment.text.clone();
        let to = Reacting {
            thread,
            comment: Some(id),
        };
        v_flex()
            .gap_0p5()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(date),
                    )
                    .child(
                        Button::new(SharedString::from(format!("react-{id}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::FaceSlightlySmiling)
                            .tooltip("Add a reaction")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_reacting(to, window, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("comment-menu-{id}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Ellipsis)
                            .tooltip("More")
                            .dropdown_menu(move |menu, _, _| {
                                let (edit, delete) = (this.clone(), this.clone());
                                let (writing, text) = (writing.clone(), text.clone());
                                menu.item(PopupMenuItem::new("Edit").on_click(
                                    move |_, window, cx| {
                                        // An error here only means the panel is gone.
                                        edit.update(cx, |this, cx| {
                                            this.write(writing.clone(), &text, window, cx);
                                        })
                                        .ok();
                                    },
                                ))
                                .item(
                                    PopupMenuItem::new("Delete").on_click(move |_, _, cx| {
                                        delete
                                            .update(cx, |this, cx| this.delete(thread, id, cx))
                                            .ok();
                                    }),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .child(SharedString::from(comment.text.to_string())),
            )
            .children(self.reactions(to, &comment.reactions, cx))
            .into_any_element()
    }

    fn thread(&self, thread: &Thread, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let id = thread.id;
        let is_open = thread.is_open();
        let to = Reacting {
            thread: id,
            comment: None,
        };
        let (label, icon) = if is_open {
            ("Resolve", IconName::Check)
        } else {
            ("Reopen", IconName::Undo2)
        };
        let border = if self.highlighted == Some(id) {
            theme.primary
        } else {
            theme.border
        };
        let comments: Vec<_> = thread
            .comments
            .iter()
            .map(|comment| self.comment_row(thread, comment, cx))
            .collect();
        let is_replying = self.writing == Some(Writing::Reply(id));
        v_flex()
            .p_2()
            .gap_2()
            .rounded(theme.radius)
            .border_1()
            .border_color(border)
            .child(
                h_flex().gap_1().child(self.about(thread, cx)).child(
                    Button::new(SharedString::from(format!("resolve-{id}")))
                        .ghost()
                        .xsmall()
                        .icon(icon)
                        .label(label)
                        .on_click(cx.listener(move |this, _, _, cx| this.resolve(id, cx))),
                ),
            )
            .children(self.reactions(to, &thread.reactions, cx))
            .children(comments)
            .when(is_open && is_replying, |card| card.child(self.writer(cx)))
            .when(is_open && !is_replying, |card| {
                card.child(
                    div()
                        .id(SharedString::from(format!("reply-{id}")))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .hover(|line| line.underline())
                        .child("Reply…")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.write(Writing::Reply(id), "", window, cx);
                        })),
                )
            })
            .into_any_element()
    }

    fn filter(&self, shown: Shown, label: &'static str, cx: &Context<Self>) -> Button {
        Button::new(label)
            .ghost()
            .xsmall()
            .label(label)
            .when(self.shown == shown, |button| button.bg(cx.theme().accent))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.shown = shown;
                cx.notify();
            }))
    }
}

/// Names what gets a reaction, for the ID of its elements.
fn key(to: Reacting) -> String {
    to.comment.unwrap_or(to.thread).to_string()
}

impl Render for CommentsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.shown == Shown::Open;
        let threads: Vec<_> = self
            .comments
            .threads
            .iter()
            .filter(|thread| thread.is_open() == is_open)
            .map(|thread| self.thread(thread, cx))
            .collect();
        let new = match &self.writing {
            Some(Writing::New(thread)) => Some(
                v_flex()
                    .p_2()
                    .gap_2()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(cx.theme().primary)
                    .child(self.about(thread, cx))
                    .child(self.writer(cx)),
            ),
            Some(Writing::Reply(_) | Writing::Edit { .. }) | None => None,
        };
        let has_new = new.is_some();
        let empty = match self.shown {
            Shown::Open => "No open comments",
            Shown::Resolved => "No resolved comments",
        };
        let is_empty = threads.is_empty() && !has_new;
        let theme = cx.theme();
        v_flex()
            .debug_selector(|| "comments".into())
            .key_context(actions::COMMENTS)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseComments, _, cx| {
                if this.writing.is_some() || this.reacting.take().is_some() {
                    this.stop_writing(cx);
                } else {
                    cx.emit(CommentsEvent::Close);
                }
                cx.notify();
            }))
            .size_full()
            .bg(theme.background)
            .border_l_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Comments"),
                    )
                    .child(self.filter(Shown::Open, "Open", cx))
                    .child(self.filter(Shown::Resolved, "Resolved", cx))
                    .child(
                        Button::new("close-comments")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(IconName::X))
                            .tooltip("Close (Esc)")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(CommentsEvent::Close))),
                    ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    v_flex()
                        .size_full()
                        .px_3()
                        .pb_3()
                        .gap_2()
                        .children(new)
                        .children(threads)
                        .when(is_empty, |list| {
                            list.child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child(empty),
                            )
                        })
                        .when(is_open && !has_new, |list| {
                            list.child(
                                h_flex().child(
                                    Button::new("comment-on-page")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Plus)
                                        .label("Comment on this page")
                                        .debug_selector(|| "comment-on-page".into())
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            let thread = Thread::new(About::Page);
                                            this.write(Writing::New(thread), "", window, cx);
                                        })),
                                ),
                            )
                        })
                        .overflow_y_scrollbar(),
                ),
            )
    }
}
