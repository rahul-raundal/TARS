//! A field for a value of a property that is not in a row, such as an answer
//! in a form.

use gpui::{
    Context, Entity, EventEmitter, MouseButton, Role, SharedString, Subscription, Window, anchored,
    deferred, div, prelude::*, px, rems,
};
use gpui_component::{ActiveTheme as _, h_flex};
use tars_core::{PageId, PropertyId};
use tars_data::{PageLink, Property, PropertyType, Value};

use crate::{
    access::pressable,
    database::{CellEditor, CellEvent, Lines, checkbox, render_value},
    library::Library,
};

pub(crate) struct ValueChanged(pub Option<Value>);

pub(crate) struct ValueBox {
    library: Entity<Library>,
    database: PageId,
    property: PropertyId,
    value: Option<Value>,
    editor: Option<(Entity<CellEditor>, Subscription)>,
}

impl EventEmitter<ValueChanged> for ValueBox {}

impl ValueBox {
    pub(crate) const fn new(
        library: Entity<Library>,
        database: PageId,
        property: PropertyId,
        value: Option<Value>,
    ) -> Self {
        Self {
            library,
            database,
            property,
            value,
            editor: None,
        }
    }

    fn property(&self, cx: &Context<Self>) -> Option<Property> {
        let schema = self.library.read(cx).schema(self.database)?;
        schema.property(self.property).cloned()
    }

    fn set(&mut self, value: Option<Value>, cx: &mut Context<Self>) {
        self.value.clone_from(&value);
        cx.emit(ValueChanged(value));
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if let Some((editor, _)) = &self.editor {
            editor.clone().update(cx, |editor, cx| editor.save(cx));
        }
        self.editor = None;
        cx.notify();
    }

    fn click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(property) = self.property(cx) else {
            return;
        };
        if property.kind.kind() == PropertyType::Checkbox {
            let value = self.value.is_none().then_some(Value::Checked);
            return self.set(value, cx);
        }
        let library = self.library.clone();
        let value = self.value.clone();
        let editor = CellEditor::hold(library, self.database, &property, value, window, cx);
        self.editor = editor.map(|editor| {
            let changes = cx.subscribe(&editor, |this, _, event, cx| match event {
                CellEvent::Changed(value) => this.set(value.clone(), cx),
                CellEvent::Closed(_) => {
                    this.editor = None;
                    cx.notify();
                }
                CellEvent::Open(_) => {}
            });
            (editor, changes)
        });
        cx.notify();
    }
}

impl Render for ValueBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(property) = self.property(cx) else {
            return div().into_any_element();
        };
        // What a relation leads to is known by its titles.
        let library = self.library.read(cx);
        let value = match &self.value {
            Some(Value::Pages(pages)) => {
                let links = pages.iter().map(|page| PageLink {
                    page: *page,
                    title: library.title(*page).unwrap_or_default(),
                });
                Some(Value::Links(links.collect()))
            }
            Some(value) => Some(value.clone()),
            None => None,
        };
        let shown = if property.kind.kind() == PropertyType::Checkbox {
            Some(checkbox(value.is_some(), cx).into_any_element())
        } else {
            let library = self.library.clone();
            render_value(
                self.database,
                &property,
                value.as_ref(),
                Lines::Wrap,
                &library,
                window,
                cx,
            )
        };
        let theme = cx.theme();
        let (muted, border, radius) = (theme.muted_foreground, theme.input, theme.radius);
        let is_empty = shown.is_none();
        let editor = self.editor.as_ref().map(|(editor, _)| {
            deferred(
                anchored().snap_to_window_with_margin(px(8.)).child(
                    div()
                        .occlude()
                        .child(editor.clone())
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close(cx))),
                ),
            )
            .with_priority(crate::database::POPUP)
        });
        h_flex()
            .id(SharedString::from(format!("value-{}", property.id)))
            .map(|field| pressable(field, Role::Button, property.name.to_string(), cx))
            .debug_selector(|| format!("value-{}", property.name))
            .relative()
            .w_full()
            .min_h(rems(1.9))
            .px_2()
            .py_1()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .text_sm()
            .cursor_pointer()
            .children(shown)
            .when(is_empty, |field| {
                field.child(div().text_color(muted).child("Empty"))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| this.click(window, cx)))
            .children(editor.map(|editor| div().absolute().top_0().left_0().child(editor)))
            .into_any_element()
    }
}
