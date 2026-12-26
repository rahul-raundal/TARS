use gpui::{Context, Entity, EventEmitter, Subscription, Window, div, prelude::*, rems};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;
use tars_editor::Editor;

use crate::actions::{self, CloseFind};

pub(crate) struct FindClosed;

/// The box that finds text on the open page.
pub(crate) struct FindBar {
    editor: Entity<Editor>,
    text: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<FindClosed> for FindBar {}

impl FindBar {
    pub(crate) fn new(editor: Entity<Editor>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| InputState::new(window, cx).placeholder("Find in page"));
        text.update(cx, |text, cx| text.focus(window, cx));
        let subscriptions = [
            cx.subscribe(&text, |this, _, event, cx| match event {
                InputEvent::Change => this.find(cx),
                InputEvent::PressEnter { shift, .. } => this.step(!shift, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            }),
            // The count follows edits.
            cx.observe(&editor, |_, _, cx| cx.notify()),
        ];
        Self {
            editor,
            text,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |text, cx| {
            let all = 0..text.value().len();
            text.focus(window, cx);
            text.set_selections(vec![(all, false)], cx);
        });
    }

    /// Looks for the text again, such as on another page.
    pub(crate) fn find(&self, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value();
        self.editor
            .update(cx, |editor, cx| editor.find(text.as_str(), cx));
        cx.notify();
    }

    fn step(&self, forward: bool, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.find_next(forward, cx));
        cx.notify();
    }
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (at, count) = self.editor.read(cx).found();
        let has_text = !self.text.read(cx).value().is_empty();
        let theme = cx.theme();
        let step = |id, icon, tooltip, forward| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(Icon::new(icon))
                .tooltip(tooltip)
                .on_click(cx.listener(move |this, _, _, cx| this.step(forward, cx)))
        };
        h_flex()
            .key_context(actions::FIND_BAR)
            .on_action(cx.listener(|_, _: &CloseFind, _, cx| cx.emit(FindClosed)))
            .occlude()
            .w(rems(22.))
            .p_1()
            .gap_1()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_lg()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.text).small().appearance(false)),
            )
            .when(has_text, |bar| {
                let label = if count == 0 {
                    "No results".into()
                } else {
                    format!("{at} of {count}")
                };
                bar.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(label),
                )
            })
            .child(step(
                "find-previous",
                IconName::ChevronUp,
                "Previous (Shift+Enter)",
                false,
            ))
            .child(step(
                "find-next",
                IconName::ChevronDown,
                "Next (Enter)",
                true,
            ))
            .child(
                Button::new("find-close")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(IconName::X))
                    .tooltip("Close (Esc)")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FindClosed))),
            )
    }
}
