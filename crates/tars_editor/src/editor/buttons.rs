//! Button blocks. The owner of the editor does what they are for, as most of it
//! is about other pages.

use std::sync::Arc;

use gpui::{
    AnyElement, ClickEvent, Context, MouseButton, Role, SharedString, Window, div, prelude::*, px,
};
use tars_core::{Block, BlockId, BlockKind};
use tars_data::{Button, InsertPlace};

use super::{Editor, EditorEvent};

impl Editor {
    /// The steps of a button block, as they are stored.
    pub fn button(&self, id: BlockId) -> Option<Arc<str>> {
        match &self.document.blocks()[self.document.index_of(id)?].kind {
            BlockKind::Button(steps) => Some(steps.clone()),
            _ => None,
        }
    }

    pub fn set_button(
        &mut self,
        id: BlockId,
        steps: Arc<str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(window, cx, |document, selection| {
            document.change_kind(document.index_of(id)?, selection, |kind| {
                if let BlockKind::Button(old) = kind {
                    old.clone_from(&steps);
                }
            })
        });
    }

    /// Adds what a button is for to the page. Returns whether it could.
    pub fn insert_for_button(
        &mut self,
        id: BlockId,
        place: InsertPlace,
        blocks: Vec<Block>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut is_added = false;
        self.edit(window, cx, |document, selection| {
            let button = document.index_of(id)?;
            let last = document.blocks().len().checked_sub(1)?;
            let (block, above) = match place {
                InsertPlace::Above => (button, true),
                InsertPlace::Below => (button, false),
                InsertPlace::Top => (0, true),
                InsertPlace::Bottom => (last, false),
            };
            let is_edge = matches!(place, InsertPlace::Top | InsertPlace::Bottom);
            let edit = document.insert_near(block, above, is_edge, blocks, selection)?;
            is_added = true;
            Some(edit)
        });
        is_added
    }

    pub(super) fn render_button(
        &self,
        row: usize,
        steps: &Arc<str>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        let button = Button::from_json(steps);
        let label: SharedString = match &button {
            Ok(button) if button.label.trim().is_empty() => "Button".into(),
            Ok(button) => button.label.clone().into(),
            Err(_) => "This button can't be read".into(),
        };
        let can_press = button.is_ok_and(|button| !button.steps.is_empty());
        let (press, change) = (steps.clone(), steps.clone());
        div()
            .group("button-block")
            .flex()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .id(("button-block", row))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .debug_selector(move || format!("button-block-{row}"))
                    .max_w_full()
                    .px(self.em() * 0.75)
                    .py(self.em() * 0.25)
                    .rounded(px(6.))
                    .border_1()
                    .border_color(self.style.border)
                    .truncate()
                    .cursor_pointer()
                    .when(!can_press, |button| button.text_color(self.style.muted))
                    .hover(|button| button.bg(self.style.hover))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let steps = press.clone();
                        // A new button has nothing to do yet.
                        if can_press {
                            cx.emit(EditorEvent::PressButton { block: id, steps });
                        } else if this.can_edit() {
                            cx.emit(EditorEvent::EditButton { block: id, steps });
                        }
                    }))
                    .child(label),
            )
            .when(self.can_edit(), |line| {
                line.child(
                    self.icon_button(
                        ("button-settings", row),
                        "icons/settings-2.svg",
                        "Change what the button does",
                        false,
                    )
                    .debug_selector(move || format!("button-settings-{row}"))
                    .invisible()
                    .group_hover("button-block", |button| button.visible())
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        let steps = change.clone();
                        cx.emit(EditorEvent::EditButton { block: id, steps });
                    })),
                )
            })
            .into_any_element()
    }
}
