use gpui::{Context, Entity, Role, SharedString, Subscription, Window, div, prelude::*, px, rems};
use gpui_component::{ActiveTheme as _, v_flex};
use tars_core::{BlockId, Level};
use tars_editor::{Editor, Heading};

use crate::access::pressable;

/// The most lines that fit without looking like a barcode.
const MOST_LINES: usize = 24;

/// The headings of the open note, at its right edge: a line for each, and the
/// words while the mouse is over them.
pub(crate) struct Outline {
    editor: Entity<Editor>,
    is_open: bool,
    _editor_changed: Subscription,
}

const fn indent(level: Level) -> f32 {
    match level {
        Level::One => 0.,
        Level::Two => 1.,
        Level::Three => 2.,
    }
}

impl Outline {
    pub(crate) fn new(editor: Entity<Editor>, cx: &mut Context<Self>) -> Self {
        let editor_changed = cx.observe(&editor, |_, _, cx| cx.notify());
        Self {
            editor,
            is_open: false,
            _editor_changed: editor_changed,
        }
    }

    fn lines(headings: &[Heading], current: Option<BlockId>, cx: &Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        v_flex()
            .items_end()
            .gap(rems(0.5))
            .py_2()
            .children(headings.iter().take(MOST_LINES).map(|heading| {
                let color = if current == Some(heading.id) {
                    theme.foreground
                } else {
                    theme.muted_foreground.opacity(0.45)
                };
                div()
                    .h(px(2.))
                    .rounded_full()
                    .w(rems(1.1 - 0.25 * indent(heading.level)))
                    .bg(color)
            }))
    }

    fn list(
        headings: Vec<Heading>,
        current: Option<BlockId>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let hover = theme.accent;
        let rows = headings.into_iter().map(|heading| {
            let id = heading.id;
            let is_current = current == Some(id);
            div()
                .id(SharedString::from(format!("outline-{id}")))
                .map(|row| pressable(row, Role::Link, heading.title.clone(), cx))
                .px_2()
                .py_1()
                .pl(rems(0.5 + 0.75 * indent(heading.level)))
                .rounded(theme.radius)
                .truncate()
                .cursor_pointer()
                .text_sm()
                .text_color(if is_current {
                    theme.foreground
                } else {
                    theme.muted_foreground
                })
                .hover(|row| row.bg(hover))
                .child(heading.title)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.editor
                        .update(cx, |editor, cx| editor.go_to_heading(id, window, cx));
                }))
        });
        v_flex()
            .id("outline-list")
            .debug_selector(|| "outline-list".into())
            .w(rems(15.))
            .max_h(rems(24.))
            .overflow_y_scroll()
            .p_1()
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_lg()
            .children(rows)
    }
}

impl Render for Outline {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = self.editor.read(cx);
        let headings = editor.headings();
        // One heading needs no overview.
        if headings.len() < 2 {
            return div();
        }
        let current = editor.heading_in_view();
        div().absolute().right_3().top(rems(2.5)).child(
            div()
                .id("outline")
                .debug_selector(|| "outline".into())
                // Not on the list, which would then hide the mouse from here.
                .occlude()
                .on_hover(cx.listener(|this, hovered, _, cx| {
                    this.is_open = *hovered;
                    cx.notify();
                }))
                .map(|area| {
                    if self.is_open {
                        area.child(Self::list(headings, current, cx))
                    } else {
                        area.child(Self::lines(&headings, current, cx))
                    }
                }),
        )
    }
}
