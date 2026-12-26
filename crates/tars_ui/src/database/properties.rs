//! The properties of one row, above the text of its page.

use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, Context, MouseButton, MouseDownEvent, SharedString, Window, div,
    prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{PageId, PropertyId};
use tars_data::{OnPage, Property, PropertyKind, Schema};

use super::{DatabaseView, cell::Lines, cell::type_icon};
use crate::{drag::DragLabel, icons::symbol, library::databases::clock};

/// A property dragged to another place on the page.
#[derive(Clone, Copy)]
struct DraggedLine {
    database: PageId,
    property: PropertyId,
}

impl DatabaseView {
    /// The properties that the page of a row shows. The title is above them.
    pub(super) fn page_properties(
        &self,
        schema: &Arc<Schema>,
        row: PageId,
        cx: &App,
    ) -> Vec<Property> {
        let Some(values) = self.row(row, cx) else {
            return Vec::new();
        };
        let zone = clock().zone;
        schema
            .live()
            .filter(|property| !property.is_title())
            .filter(|property| {
                self.shows_hidden
                    || match property.on_page {
                        OnPage::Always => true,
                        OnPage::HideWhenEmpty => values.cell(property, &zone).is_some(),
                        OnPage::Never => false,
                    }
            })
            .cloned()
            .collect()
    }

    pub(super) fn row_properties(
        &self,
        row: PageId,
        schema: &Arc<Schema>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(values) = self.row(row, cx) else {
            return div().into_any_element();
        };
        let access = self.access(cx);
        let theme = cx.theme();
        let (muted, hover, radius) = (theme.muted_foreground, theme.accent, theme.radius);
        let shown = self.page_properties(schema, row, cx);
        let count = schema
            .live()
            .filter(|property| !property.is_title())
            .count();
        let hidden = count - shown.len();
        let database = self.page;
        let lines: Vec<_> = shown
            .iter()
            .map(|property| {
                let id = property.id;
                let name = SharedString::from(property.name.clone());
                let label = name.clone();
                let is_empty = values.cell(property, &clock().zone).is_none()
                    && !matches!(
                        property.kind,
                        PropertyKind::Checkbox | PropertyKind::Button(_)
                    );
                let value = self
                    .cell(
                        &values,
                        property,
                        Lines::Wrap,
                        None,
                        access.rows,
                        window,
                        cx,
                    )
                    .flex_1()
                    .min_w_0()
                    .min_h(rems(1.9))
                    .px_2()
                    .py(rems(0.3))
                    .rounded(radius)
                    .hover(move |value| value.bg(hover))
                    .when(is_empty, |value| {
                        value.child(div().text_color(muted.opacity(0.7)).child("Empty"))
                    });
                h_flex()
                    .items_start()
                    .gap_1()
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("name-{id}")))
                            .debug_selector(|| format!("name-{name}"))
                            .flex_none()
                            .w(rems(10.))
                            .h(rems(1.9))
                            .px_1p5()
                            .gap_1p5()
                            .rounded(radius)
                            .text_color(muted)
                            .cursor_pointer()
                            .hover(move |name| name.bg(hover))
                            .child(symbol(type_icon(property.kind.kind()), 0.85, muted))
                            .child(div().min_w_0().truncate().child(name))
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                this.property_menu(id, event.position(), window, cx);
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    this.property_menu(id, event.position, window, cx);
                                }),
                            )
                            .when(access.properties, |name| {
                                name.on_drag(
                                    DraggedLine {
                                        database,
                                        property: id,
                                    },
                                    move |_, _, _, cx| DragLabel::new(label.clone(), cx),
                                )
                                .drag_over::<DraggedLine>(|style, _, _, cx| {
                                    style.bg(cx.theme().drop_target)
                                })
                                .on_drop(cx.listener(
                                    move |this, dragged: &DraggedLine, _, cx| {
                                        if dragged.database == this.page {
                                            this.move_line(dragged.property, id, cx);
                                        }
                                    },
                                ))
                            }),
                    )
                    .child(value)
            })
            .collect();
        let toggle = |label: String, shows: bool| {
            Button::new("hidden-properties")
                .ghost()
                .xsmall()
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.shows_hidden = shows;
                    cx.notify();
                }))
        };
        let toggle = if self.shows_hidden {
            Some(toggle("Hide what is hidden".into(), false))
        } else {
            (hidden > 0).then(|| {
                let noun = if hidden == 1 {
                    "property"
                } else {
                    "properties"
                };
                toggle(format!("{hidden} hidden {noun}"), true)
            })
        };
        v_flex()
            .id("row-properties")
            .debug_selector(|| "row-properties".into())
            .w_full()
            .pt_2()
            .children(lines)
            .child(
                h_flex()
                    .gap_1()
                    .children(toggle)
                    .when(access.properties, |buttons| {
                        buttons.child(
                            Button::new("add-property")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Plus)
                                .label("Add a property")
                                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                    this.new_property_menu(None, event.position(), window, cx);
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    /// Changes the order of the properties on every page.
    fn move_line(&self, from: PropertyId, to: PropertyId, cx: &mut Context<Self>) {
        self.change_schema(cx, |schema| {
            let place = |id| schema.properties.iter().position(|one| one.id == id);
            if let (Some(from), Some(to)) = (place(from), place(to)) {
                let property = schema.properties.remove(from);
                schema.properties.insert(to, property);
            }
        });
    }
}
