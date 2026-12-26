use gpui::{
    Anchor, Context, Entity, EventEmitter, Subscription, Window, anchored, deferred, div, point,
    prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use tars_editor::{Editor, LinkRequest};

use crate::actions::{self, CancelLink};

pub(crate) enum LinkPromptEvent {
    Closed,
}

/// A small box under the selected text that asks where it should link to.
pub(crate) struct LinkPrompt {
    request: LinkRequest,
    editor: Entity<Editor>,
    address: Entity<InputState>,
    refused: bool,
    _subscription: Subscription,
}

impl EventEmitter<LinkPromptEvent> for LinkPrompt {}

impl LinkPrompt {
    pub(crate) fn new(
        request: LinkRequest,
        editor: Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Web or email address")
                .default_value(request.current.as_deref().unwrap_or_default().to_owned())
        });
        address.update(cx, |address, cx| {
            let end = address.value().len();
            address.focus(window, cx);
            address.set_selections(vec![(0..end, false)], cx);
        });
        let subscription =
            cx.subscribe_in(&address, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.apply(window, cx),
                InputEvent::Change => {
                    this.refused = false;
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => {}
            });
        Self {
            request,
            editor,
            address,
            refused: false,
            _subscription: subscription,
        }
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let address = self.address.read(cx).value();
        // Clearing the address is the natural way to remove a link.
        let link = (!address.trim().is_empty()).then_some(address.as_str());
        self.set(link, window, cx);
    }

    fn set(&mut self, link: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let accepted = self.editor.update(cx, |editor, cx| {
            editor.set_link(&self.request.range, link, window, cx)
        });
        if accepted {
            cx.emit(LinkPromptEvent::Closed);
        } else {
            self.refused = true;
            cx.notify();
        }
    }
}

impl Render for LinkPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let content = v_flex()
            .key_context(actions::LINK_PROMPT)
            .on_action(cx.listener(|_, _: &CancelLink, _, cx| cx.emit(LinkPromptEvent::Closed)))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(LinkPromptEvent::Closed)))
            .occlude()
            .w(rems(24.))
            .p_2()
            .gap_1()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_lg()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.address).small()),
                    )
                    .child(
                        Button::new("set-link")
                            .small()
                            .primary()
                            .label("Link")
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    )
                    .when(self.request.current.is_some(), |row| {
                        row.child(
                            Button::new("remove-link")
                                .small()
                                .ghost()
                                .label("Remove")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.set(None, window, cx)),
                                ),
                        )
                    }),
            )
            .when(self.refused, |column| {
                column.child(
                    div()
                        .px_1()
                        .text_sm()
                        .text_color(theme.danger)
                        .child("Enter a web or email address, such as example.com"),
                )
            });
        // Drawn last, so the note can't cover it.
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .position(self.request.bounds.bottom_left() + point(px(0.), px(4.)))
                .snap_to_window_with_margin(px(8.))
                .child(content),
        )
    }
}
