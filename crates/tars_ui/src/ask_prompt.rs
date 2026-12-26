use gpui::{
    Anchor, Context, Entity, EventEmitter, SharedString, Subscription, Window, anchored, deferred,
    div, img, point, prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    v_flex,
};
use tars_editor::{Ask, DrawnPicture, Editor, Question, equation_preview};

use crate::actions::{self, CancelAsk};

pub(crate) struct AskClosed;

enum Field {
    Line(Entity<InputState>),
    /// An equation can have several lines.
    Lines(Entity<TextareaState>),
}

/// A small box that asks for what a block needs, such as an address or an
/// equation.
pub(crate) struct AskPrompt {
    question: Question,
    editor: Entity<Editor>,
    field: Field,
    refused: Option<&'static str>,
    _subscription: Subscription,
}

impl EventEmitter<AskClosed> for AskPrompt {}

const fn is_equation(ask: &Ask) -> bool {
    matches!(ask, Ask::Equation(_) | Ask::InlineEquation(_))
}

const fn placeholder(ask: &Ask) -> &'static str {
    match ask {
        Ask::Equation(_) | Ask::InlineEquation(_) => "E = mc^2",
        Ask::WebAddress(_) => "Web address",
        Ask::FileAddress(_) => "Web address of the file",
        Ask::Alt(_) => "What the picture shows",
        Ask::PictureLink(_) => "Web address the picture opens",
    }
}

impl AskPrompt {
    pub(crate) fn new(
        question: Question,
        editor: Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let current = question.current.clone();
        let hint = placeholder(&question.ask);
        let (field, subscription) = if is_equation(&question.ask) {
            let text = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, 8)
                    .submit_on_enter(true)
                    .placeholder(hint)
                    .default_value(current)
            });
            text.update(cx, |text, cx| text.focus(window, cx));
            let subscription = cx.subscribe_in(&text, window, Self::field_event);
            (Field::Lines(text), subscription)
        } else {
            let text = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(current)
            });
            text.update(cx, |text, cx| {
                let all = 0..text.value().len();
                text.focus(window, cx);
                text.set_selections(vec![(all, false)], cx);
            });
            let subscription = cx.subscribe_in(&text, window, Self::field_event);
            (Field::Line(text), subscription)
        };
        Self {
            question,
            editor,
            field,
            refused: None,
            _subscription: subscription,
        }
    }

    fn field_event<T>(
        &mut self,
        _: &Entity<T>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { shift: true, .. } if is_equation(&self.question.ask) => {}
            InputEvent::PressEnter { .. } => self.apply(window, cx),
            InputEvent::Change => {
                self.refused = None;
                cx.notify();
            }
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    fn text(&self, cx: &Context<Self>) -> SharedString {
        match &self.field {
            Field::Line(text) => text.read(cx).value(),
            Field::Lines(text) => text.read(cx).value(),
        }
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = self.text(cx);
        let result = self.editor.update(cx, |editor, cx| {
            editor.answer(&self.question.ask, &answer, window, cx)
        });
        match result {
            Ok(()) => cx.emit(AskClosed),
            Err(reason) => {
                self.refused = Some(reason);
                cx.notify();
            }
        }
    }

    /// The equation as it will look, or what is wrong with it.
    fn preview(&self, window: &Window, cx: &Context<Self>) -> Option<DrawnPicture> {
        let source = self.text(cx);
        if !is_equation(&self.question.ask) || source.trim().is_empty() {
            return None;
        }
        let theme = cx.theme();
        let size = window.rem_size() * 1.1;
        Some(equation_preview(
            source.trim(),
            size,
            theme.popover_foreground,
            window,
        ))
    }
}

impl Render for AskPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let preview = self.preview(window, cx);
        let theme = cx.theme();
        let field = match &self.field {
            Field::Line(text) => Input::new(text).small().into_any_element(),
            Field::Lines(text) => Textarea::new(text).small().into_any_element(),
        };
        let content = v_flex()
            .key_context(actions::ASK_PROMPT)
            .on_action(cx.listener(|_, _: &CancelAsk, _, cx| cx.emit(AskClosed)))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(AskClosed)))
            .occlude()
            .w(rems(26.))
            .p_2()
            .gap_2()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_lg()
            .child(
                h_flex()
                    .items_end()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(field))
                    .child(
                        Button::new("answer")
                            .small()
                            .primary()
                            .label("Done")
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    ),
            )
            .children(preview.map(|preview| {
                match preview {
                    Ok((image, size)) => div()
                        .id("equation-preview")
                        .max_h(rems(12.))
                        .overflow_scroll()
                        .p_2()
                        .child(img(image).w(size.width).h(size.height))
                        .into_any_element(),
                    Err(reason) => div()
                        .px_1()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(reason)
                        .into_any_element(),
                }
            }))
            .when_some(self.refused, |column, reason| {
                column.child(
                    div()
                        .px_1()
                        .text_sm()
                        .text_color(theme.danger)
                        .child(reason),
                )
            });
        // Drawn last, so the note can't cover it.
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .position(self.question.bounds.bottom_left() + point(px(0.), px(4.)))
                .snap_to_window_with_margin(px(8.))
                .child(content),
        )
    }
}
