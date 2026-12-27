//! What a page said before, to look at, copy from or bring back.

use gpui::{
    AnyElement, Context, Entity, EventEmitter, FocusHandle, Rems, Role, SharedString, Task, Window,
    div, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{Block, Document, PageId, relabel};
use tars_editor::{Editor, EditorStyle, PageHost};
use tars_store::PageVersion;

use crate::{
    access::pressable,
    actions::{self, CloseVersions},
    dates,
    library::Library,
    theme::{self, Headed as _},
};

pub(crate) enum VersionsEvent {
    Closed,
    /// Put this title and content in place of what the page says now.
    Restore(String, Vec<Block>),
}

enum List {
    Loading,
    Ready(Vec<PageVersion>),
    Failed,
}

pub(crate) struct VersionsView {
    library: Entity<Library>,
    page: PageId,
    list: List,
    shown: Option<PageVersion>,
    /// The blocks as they were stored.
    blocks: Vec<Block>,
    editor: Entity<Editor>,
    /// Of the text, for the title above it.
    margin: Rems,
    width: Option<Rems>,
    /// Replacing this cancels the version that is loading.
    load: Option<Task<()>>,
    focus: FocusHandle,
}

impl EventEmitter<VersionsEvent> for VersionsView {}

impl VersionsView {
    pub(crate) fn new(
        library: Entity<Library>,
        page: PageId,
        style: EditorStyle,
        host: std::rc::Rc<dyn PageHost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (margin, width) = (style.margin, style.column_width());
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(style, "This version is empty", window, cx);
            editor.set_host(host);
            editor.set_read_only(true, cx);
            editor
        });
        let versions = library.read(cx).versions(page);
        cx.spawn_in(window, async move |this, cx| {
            let versions = versions.await;
            // An error here only means the view was closed.
            this.update(cx, |this, cx| {
                match versions {
                    Ok(versions) => {
                        let first = versions.first().cloned();
                        this.list = List::Ready(versions);
                        if let Some(first) = first {
                            this.show(first, cx);
                        }
                    }
                    Err(error) => {
                        tracing::error!(
                            error = &error as &dyn std::error::Error,
                            "could not list old versions"
                        );
                        this.list = List::Failed;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            library,
            page,
            list: List::Loading,
            shown: None,
            blocks: Vec::new(),
            editor,
            margin,
            width,
            load: None,
            focus,
        }
    }

    fn show(&mut self, version: PageVersion, cx: &mut Context<Self>) {
        let blocks = self.library.read(cx).version_blocks(self.page, version.id);
        self.shown = Some(version);
        self.load = Some(cx.spawn(async move |this, cx| {
            let blocks = blocks.await;
            // An error here only means the view was closed.
            this.update(cx, |this, cx| {
                match blocks {
                    Ok(blocks) => {
                        this.blocks = blocks.clone();
                        let mut blocks = blocks;
                        let library = this.library.read(cx);
                        relabel(&mut blocks, dates::today(), |page| library.title(page));
                        this.editor.update(cx, |editor, cx| {
                            editor.open(Document::new(blocks), cx);
                        });
                    }
                    Err(error) => {
                        tracing::error!(
                            error = &error as &dyn std::error::Error,
                            "could not read an old version"
                        );
                        this.list = List::Failed;
                    }
                }
                this.load = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn restore(&self, cx: &mut Context<Self>) {
        if let Some(version) = self.shown.as_ref().filter(|_| self.load.is_none()) {
            let title = version.title.clone();
            cx.emit(VersionsEvent::Restore(title, self.blocks.clone()));
        }
    }

    fn versions(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let message = |text: &'static str| {
            div()
                .px_3()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(text)
                .into_any_element()
        };
        let versions = match &self.list {
            List::Loading => return div().into_any_element(),
            List::Failed => return message("The old versions can't be read."),
            List::Ready(versions) if versions.is_empty() => {
                return message(
                    "No old versions yet. Tars keeps one every 10 minutes while you write, and 2 \
                     minutes after you stop.",
                );
            }
            List::Ready(versions) => versions,
        };
        let shown = self.shown.as_ref().map(|version| version.id);
        let hover = theme.list_hover;
        let rows = versions.iter().map(|version| {
            let is_shown = shown == Some(version.id);
            let clicked = version.clone();
            div()
                .id(SharedString::from(format!("version-{}", version.id)))
                .map(|row| pressable(row, Role::Button, dates::long(version.edited_at), cx))
                .aria_selected(is_shown)
                .mx_2()
                .px_2()
                .py_1()
                .text_sm()
                .rounded(theme.radius)
                .cursor_pointer()
                .map(|row| {
                    if is_shown {
                        row.bg(theme::selected_note(cx))
                    } else {
                        row.hover(move |row| row.bg(hover))
                    }
                })
                .child(dates::long(version.edited_at))
                .on_click(cx.listener(move |this, _, _, cx| this.show(clicked.clone(), cx)))
        });
        v_flex()
            .size_full()
            .children(rows)
            .overflow_y_scrollbar()
            .into_any_element()
    }
}

impl Render for VersionsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scroll = self.editor.read(cx).list_state().clone();
        let title = self.shown.as_ref().map(|version| {
            let title = version.title.trim();
            let title = if title.is_empty() { "New Note" } else { title };
            SharedString::from(title.to_owned())
        });
        let can_restore = self.shown.is_some() && self.load.is_none();
        let theme = cx.theme();
        h_flex()
            .debug_selector(|| "versions".into())
            .key_context(actions::VERSIONS)
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &CloseVersions, _, cx| cx.emit(VersionsEvent::Closed)))
            .absolute()
            .inset_0()
            .occlude()
            .items_stretch()
            .child(theme::sheet(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .pt_4()
                    .gap_2()
                    .children(title.map(|title| {
                        div()
                            .w_full()
                            .mx_auto()
                            // In line with the text under it.
                            .px(self.margin)
                            .when_some(self.width, |title, width| title.max_w(width))
                            .truncate()
                            .text_2xl()
                            .in_heading_font(cx)
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(title)
                    }))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(self.editor.clone())
                            .vertical_scrollbar(&scroll),
                    ),
            )
            .child(
                v_flex()
                    .w(rems(16.))
                    .flex_none()
                    .border_l_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .p_3()
                            .child(
                                div()
                                    .flex_1()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Version History"),
                            )
                            .child(
                                Button::new("close-versions")
                                    .ghost()
                                    .xsmall()
                                    .icon(Icon::new(IconName::X))
                                    .tooltip("Close (Esc)")
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(VersionsEvent::Closed)),
                                    ),
                            ),
                    )
                    .child(div().flex_1().min_h_0().child(self.versions(cx)))
                    .child(
                        v_flex()
                            .p_3()
                            .gap_2()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("To bring back only a part, select it and copy it."),
                            )
                            .child(
                                Button::new("restore-version")
                                    .primary()
                                    .small()
                                    .label("Restore This Version")
                                    .disabled(!can_restore)
                                    .debug_selector(|| "restore-version".into())
                                    .on_click(cx.listener(|this, _, _, cx| this.restore(cx))),
                            ),
                    ),
            )
    }
}
