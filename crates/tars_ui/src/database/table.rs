//! Rows as lines and properties as columns.

use std::{rc::Rc, sync::Arc};

use gpui::{
    AnyElement, ClickEvent, Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent,
    SharedString, Stateful, Window, div, list, prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{PageId, PropertyId};
use tars_data::{
    Column, DEFAULT_WIDTH, GroupKey, Property, PropertyKind, PropertyType, Row, Schema,
    TITLE_WIDTH, Value, View,
};

use super::{
    DatabaseView, DraggedRow, INLINE_ITEMS, Item, Place, Resizing,
    cell::{Lines, render_value, tag, type_icon},
};
use crate::{
    dates,
    drag::DragLabel,
    icons::{page_icon, symbol},
    library::databases::clock,
    theme,
};

/// Beside the rows, for their handle. In rems.
pub(super) const GUTTER: f32 = 1.5;
const ROW_HEIGHT: f32 = 2.1;
const NARROWEST: f32 = 48.;
const WIDEST: f32 = 1200.;
/// How tall a long table inside a page is.
const INLINE_HEIGHT: f32 = 34.;
const ROW: &str = "table-row";
const HEADER: &str = "table-header";

/// A column being dragged to another place.
#[derive(Clone, Copy)]
struct DraggedColumn {
    database: PageId,
    property: PropertyId,
}

struct TableColumn {
    column: Column,
    property: Property,
    /// In rems.
    width: f32,
}

/// What every line of a table needs to know.
struct TableShape {
    columns: Vec<TableColumn>,
    /// How many columns stay in place.
    frozen: usize,
    keys: Vec<Option<GroupKey>>,
    can_edit: bool,
    can_move: bool,
}

impl TableShape {
    fn width(&self) -> f32 {
        GUTTER + self.columns.iter().map(|column| column.width).sum::<f32>()
    }
}

impl DatabaseView {
    fn table_shape(&self, schema: &Schema, view: &View, cx: &Context<Self>) -> TableShape {
        let columns: Vec<_> = schema
            .visible_columns(view)
            .into_iter()
            .map(|(column, property)| {
                let usual = if property.is_title() {
                    TITLE_WIDTH
                } else {
                    DEFAULT_WIDTH
                };
                let width = match &self.resizing {
                    Some(resizing) if resizing.property == property.id => resizing.width,
                    Some(_) | None => column.width.unwrap_or(usual),
                };
                TableColumn {
                    column,
                    property: property.clone(),
                    width: f32::from(width) / 16.,
                }
            })
            .collect();
        let frozen = view
            .freeze
            .and_then(|last| columns.iter().position(|one| one.property.id == last))
            .map_or(0, |last| last + 1);
        let can_edit = self.access(cx).rows;
        TableShape {
            columns,
            frozen,
            keys: self
                .shown
                .groups
                .iter()
                .map(|group| group.key.clone())
                .collect(),
            can_edit,
            can_move: can_edit,
        }
    }

    pub(super) fn table(
        &mut self,
        schema: &Arc<Schema>,
        view: &View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shape = Rc::new(self.table_shape(schema, view, cx));
        let margin = self.margin();
        // The handles are in the margin.
        let side = (margin - GUTTER).max(0.);
        let header = self.header(&shape, cx);
        let totals = self
            .shown
            .groups
            .iter()
            .all(|group| group.key.is_none())
            .then(|| self.totals(&shape, &self.shown.totals.clone(), true, cx));
        let is_long = self.items.len() > INLINE_ITEMS;
        // The last column has a button beside it.
        let width = shape.width() + 2.5;
        let rows = if self.place == Place::Inline && !is_long {
            let items = self.items.clone();
            v_flex()
                .children(
                    items
                        .into_iter()
                        .map(|item| self.table_item(item, &shape, window, cx)),
                )
                .into_any_element()
        } else {
            let shape = shape.clone();
            let scroll = self.list.clone();
            let rows = list(
                self.list.clone(),
                cx.processor(move |this, index: usize, window, cx| {
                    let item = this.items.get(index).copied();
                    item.map_or_else(
                        || div().into_any_element(),
                        |item| this.table_item(item, &shape, window, cx),
                    )
                }),
            )
            .size_full();
            let area = div().relative().child(rows).vertical_scrollbar(&scroll);
            if self.place == Place::Inline {
                area.h(rems(INLINE_HEIGHT))
                    // The page around it would scroll as well.
                    .on_scroll(|event, window, cx| {
                        let delta = event.delta.pixel_delta(window.line_height());
                        if delta.y != px(0.) {
                            cx.stop_propagation();
                        }
                    })
                    .into_any_element()
            } else {
                area.flex_1().min_h_0().into_any_element()
            }
        };
        let is_page = self.place == Place::Page;
        div()
            .id("table")
            .debug_selector(|| "table".into())
            .when(is_page, |area| area.flex_1().min_h_0())
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.sideways)
            .child(
                v_flex()
                    .min_w_full()
                    .w(rems(width + side))
                    .when(is_page, |area| area.h_full())
                    .pl(rems(side))
                    .child(header)
                    .child(rows)
                    .children(totals),
            )
            .into_any_element()
    }

    /// Scrolls sideways until the column of the selected cell can be seen.
    pub(super) fn show_selected_column(&self, window: &Window, cx: &Context<Self>) {
        let Some((_, selected)) = self.selected else {
            return;
        };
        let Some(schema) = self.schema(cx) else {
            return;
        };
        let Some(view) = schema.view(self.view) else {
            return;
        };
        if view.layout != tars_data::Layout::Table || matches!(self.place, Place::Row(_)) {
            return;
        }
        let shape = self.table_shape(&schema, view, cx);
        let place = |one: &TableColumn| one.property.id == selected;
        let Some(index) = shape.columns.iter().position(place) else {
            return;
        };
        if index < shape.frozen {
            return;
        }
        let width = |columns: &[TableColumn]| columns.iter().map(|one| one.width).sum::<f32>();
        let rem = window.rem_size();
        let side = (self.margin() - GUTTER).max(0.);
        let start = rem * (side + GUTTER + width(&shape.columns[..index]));
        let end = start + rem * shape.columns[index].width;
        let covered = if shape.frozen > 0 {
            rem * (side + GUTTER + width(&shape.columns[..shape.frozen]))
        } else {
            px(0.)
        };
        let room = self.sideways.bounds().size.width;
        let mut offset = self.sideways.offset();
        // The left edge matters more if both don't fit.
        offset.x = offset.x.min(room - end).max(covered - start).min(px(0.));
        if index == 0 {
            offset.x = px(0.);
        }
        self.sideways.set_offset(offset);
    }

    /// Puts cells in a line. The first ones stay when the table scrolls.
    fn line(
        &self,
        shape: &TableShape,
        gutter: AnyElement,
        mut cells: Vec<AnyElement>,
        cx: &Context<Self>,
    ) -> Div {
        let rest = cells.split_off(shape.frozen.min(cells.len()));
        let scrolled = -self.sideways.offset().x;
        let is_frozen = shape.frozen > 0;
        let border = cx.theme().border;
        // The frozen part is painted last, so it covers the rest.
        div()
            .flex()
            .flex_row_reverse()
            // The left, although the order is reversed.
            .justify_start()
            .items_stretch()
            .child(h_flex().items_stretch().children(rest))
            .child(
                h_flex()
                    .relative()
                    .flex_none()
                    .items_stretch()
                    .when(is_frozen, |part| {
                        part.left(scrolled)
                            .bg(cx.theme().background)
                            .when(scrolled > px(0.), |part| {
                                part.border_r_1().border_color(border)
                            })
                    })
                    .child(gutter)
                    .children(cells),
            )
    }

    fn gutter() -> Div {
        div().flex_none().w(rems(GUTTER))
    }

    // Header

    fn header(&self, shape: &TableShape, cx: &mut Context<Self>) -> AnyElement {
        let access = self.access(cx);
        let border = cx.theme().border;
        let cells: Vec<_> = shape
            .columns
            .iter()
            .map(|column| self.header_cell(column, cx))
            .collect();
        let add = access.properties.then(|| {
            Button::new("add-property")
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .tooltip("Add a property")
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    this.new_property_menu(None, event.position(), window, cx);
                }))
        });
        let line = self.line(shape, Self::gutter().into_any_element(), cells, cx);
        h_flex()
            .flex_none()
            .child(line.border_b_1().border_t_1().border_color(border))
            .child(div().pl_1().children(add))
            .into_any_element()
    }

    fn header_cell(&self, column: &TableColumn, cx: &mut Context<Self>) -> AnyElement {
        let access = self.access(cx);
        let theme = cx.theme();
        let (muted, hover, border) = (theme.muted_foreground, theme.accent, theme.border);
        let blue = theme::link(cx);
        let id = column.property.id;
        let name = SharedString::from(column.property.name.clone());
        let label = name.clone();
        let width = (column.width * 16.) as u16;
        let database = self.page;
        let is_resizing = matches!(&self.resizing, Some(one) if one.property == id);
        let handle = div()
            .id("resize")
            .absolute()
            .right_0()
            .top_0()
            .h_full()
            .w(rems(0.35))
            .cursor_col_resize()
            .hover(move |handle| handle.bg(blue.opacity(0.6)))
            .when(is_resizing, |handle| handle.bg(blue))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    // It is not a drag of the whole column.
                    cx.stop_propagation();
                    this.resizing = Some(Resizing {
                        property: id,
                        from: event.position.x,
                        start: width,
                        width,
                    });
                    cx.notify();
                }),
            );
        h_flex()
            .id(SharedString::from(format!("column-{id}")))
            .debug_selector(|| format!("column-{name}"))
            .group(HEADER)
            .relative()
            .flex_none()
            .w(rems(column.width))
            .h(rems(ROW_HEIGHT))
            .px_2()
            .gap_1p5()
            .border_r_1()
            .border_color(border)
            .text_color(muted)
            .cursor_pointer()
            .hover(move |cell| cell.bg(hover))
            .child(symbol(type_icon(column.property.kind.kind()), 0.85, muted))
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
            .when(access.views, |cell| {
                cell.on_drag(
                    DraggedColumn {
                        database,
                        property: id,
                    },
                    move |_, _, _, cx| DragLabel::new(label.clone(), cx),
                )
                .drag_over::<DraggedColumn>(|style, _, _, cx| style.bg(cx.theme().drop_target))
                .on_drop(cx.listener(move |this, dragged: &DraggedColumn, _, cx| {
                    if dragged.database == this.page {
                        let view = this.view;
                        this.change_schema(cx, |schema| {
                            schema.move_column(view, dragged.property, id);
                        });
                    }
                }))
                .child(handle)
            })
            .into_any_element()
    }

    pub(super) fn resize_column(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !event.dragging() {
            return self.finish_resizing(cx);
        }
        if let Some(resizing) = &mut self.resizing {
            let zoom = window.rem_size() / px(16.);
            let moved = (event.position.x - resizing.from) / px(1.) / zoom;
            let width = (f32::from(resizing.start) + moved).clamp(NARROWEST, WIDEST);
            resizing.width = width as u16;
            cx.notify();
        }
    }

    pub(super) fn finish_resizing(&mut self, cx: &mut Context<Self>) {
        let Some(done) = self.resizing.take() else {
            return;
        };
        if done.width != done.start {
            let view = self.view;
            self.change_schema(cx, |schema| {
                schema.change_column(view, done.property, |column| {
                    column.width = Some(done.width);
                });
            });
        }
        cx.notify();
    }

    // Rows

    fn table_item(
        &mut self,
        item: Item,
        shape: &Rc<TableShape>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match item {
            Item::Heading(group) => div()
                .pl(rems(GUTTER))
                .child(self.heading(group, cx))
                .into_any_element(),
            Item::Row { group, row } => self.table_row(row, group, shape, window, cx),
            Item::New(group) => self.new_line(group, GUTTER, cx),
            Item::Totals(group) => {
                let totals = self.shown.groups.get(group).map(|group| &group.totals);
                let totals = totals.cloned().unwrap_or_default();
                self.totals(shape, &totals, false, cx)
            }
            Item::Cards { .. } => div().into_any_element(),
        }
    }

    fn table_row(
        &self,
        row: PageId,
        group: usize,
        shape: &TableShape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(values) = self.library.read(cx).row(row) else {
            return div().into_any_element();
        };
        let border = cx.theme().border;
        let cells: Vec<_> = shape
            .columns
            .iter()
            .map(|column| self.table_cell(&values, column, shape.can_edit, window, cx))
            .collect();
        let gutter = self.row_handle(&values, group, shape, cx);
        let key = shape.keys.get(group).cloned().flatten();
        self.line(shape, gutter, cells, cx)
            .id(SharedString::from(format!("row-{group}-{row}")))
            .group(ROW)
            .border_b_1()
            .border_color(border)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.row_menu(row, event.position, window, cx);
                }),
            )
            .when(shape.can_move, |line| {
                line.drag_over::<DraggedRow>(|style, _, _, cx| style.bg(cx.theme().drop_target))
                    .on_drop(cx.listener(move |this, dragged: &DraggedRow, window, cx| {
                        this.drop_row(dragged, Some(row), key.as_ref(), window, cx);
                    }))
            })
            .into_any_element()
    }

    /// The dots beside a row: a menu, and the place to drag it by.
    fn row_handle(
        &self,
        values: &Row,
        group: usize,
        shape: &TableShape,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = values.page;
        if !shape.can_edit {
            return Self::gutter().into_any_element();
        }
        let theme = cx.theme();
        let (muted, hover) = (theme.muted_foreground, theme.accent);
        let label = self.row_label(values);
        let dragged = DraggedRow {
            database: self.page,
            row,
            group: shape.keys.get(group).cloned().flatten(),
        };
        Self::gutter()
            .flex()
            .items_start()
            .justify_center()
            .pt(rems(0.45))
            .child(
                div()
                    .id("handle")
                    .debug_selector(|| format!("handle-{label}"))
                    .invisible()
                    .group_hover(ROW, |handle| handle.visible())
                    .rounded(px(3.))
                    .py_0p5()
                    .cursor_grab()
                    .hover(move |handle| handle.bg(hover))
                    .child(symbol("grip-vertical", 0.85, muted))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.row_menu(row, event.position(), window, cx);
                    }))
                    .on_drag(dragged, move |_, _, _, cx| {
                        DragLabel::new(label.clone(), cx)
                    }),
            )
            .into_any_element()
    }

    pub(super) fn row_label(&self, row: &Row) -> SharedString {
        if row.title.trim().is_empty() {
            "Untitled".into()
        } else {
            row.title.clone().into()
        }
    }

    fn table_cell(
        &self,
        row: &Row,
        column: &TableColumn,
        can_edit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lines = if column.column.wrap {
            Lines::Wrap
        } else {
            Lines::One
        };
        let border = cx.theme().border;
        self.cell(row, &column.property, lines, can_edit, window, cx)
            .flex_none()
            .w(rems(column.width))
            .min_h(rems(ROW_HEIGHT))
            .px_2()
            .py(rems(0.4))
            .border_r_1()
            .border_color(border)
            .into_any_element()
    }

    /// The value of a property, which can be selected and edited.
    pub(super) fn cell(
        &self,
        row: &Row,
        property: &Property,
        lines: Lines,
        can_edit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let page = row.page;
        let id = property.id;
        let kind = property.kind.kind();
        let value = row.cell(property, &clock().zone);
        let is_selected = self.selected == Some((page, id));
        let blue = theme::link(cx);
        let theme = cx.theme();
        let (muted, hover, radius) = (theme.muted_foreground, theme.accent, theme.radius);
        let background = theme.background;
        let library = self.library.clone();
        let shown = render_value(
            page,
            property,
            value.as_deref(),
            lines,
            &library,
            window,
            cx,
        );
        let content = if property.is_title() && !matches!(self.place, Place::Row(_)) {
            let note = self.library.read(cx).note(page);
            let icon = note
                .and_then(|note| note.icon.clone())
                .map(|icon| page_icon(Some(&icon), 0.95, muted, self.library.read(cx), cx));
            h_flex()
                .min_w_0()
                .items_start()
                .gap_1p5()
                .font_weight(gpui::FontWeight::MEDIUM)
                .children(icon)
                .children(shown)
                .into_any_element()
        } else {
            div().min_w_0().children(shown).into_any_element()
        };
        let title = row.title.clone();
        let button = |id: &'static str, icon: &'static str, label: &'static str| {
            h_flex()
                .id(id)
                .debug_selector(move || format!("{id}-{title}"))
                .absolute()
                .right_1()
                .top(rems(0.3))
                .gap_1()
                .px_1()
                .py_0p5()
                .invisible()
                .group_hover("cell", |button| button.visible())
                .rounded(radius)
                .border_1()
                .border_color(cx.theme().border)
                .bg(background)
                .text_xs()
                .text_color(muted)
                .cursor_pointer()
                .hover(move |button| button.bg(hover))
                .child(symbol(icon, 0.8, muted))
                .when(!label.is_empty(), |button| button.child(label))
        };
        let extra = match (kind, value.as_deref()) {
            (PropertyType::Title, _) if !matches!(self.place, Place::Row(_)) => {
                let how = self.open_in(cx);
                Some(
                    button("open-row", "panel-right", "OPEN").on_click(cx.listener(
                        move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_popup(window, cx);
                            this.open_row(page, how, window, cx);
                        },
                    )),
                )
            }
            (_, Some(Value::Text(text))) => address(property, text).map(|address| {
                button("open-link", "arrow-up-right", "").on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.open_url(&address);
                })
            }),
            _ => None,
        };
        div()
            .id(SharedString::from(format!("cell-{page}-{id}")))
            .debug_selector(|| format!("cell-{}-{}", row.title, property.name))
            .group("cell")
            .relative()
            .overflow_hidden()
            .when(can_edit && !kind.is_automatic(), |cell| {
                cell.cursor_pointer()
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.click_cell(page, id, window, cx);
            }))
            .child(content)
            .children(extra)
            .when(is_selected, |cell| {
                cell.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .border_2()
                        .rounded(px(2.))
                        .border_color(blue.opacity(0.7)),
                )
            })
            .children(
                self.editor_in(page, id)
                    .map(|editor| div().absolute().top_0().left_0().child(editor)),
            )
    }

    // Headings and the lines under the rows

    pub(super) fn heading(&self, group: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some((key, label)) = self.group_label(group, cx) else {
            return div().into_any_element();
        };
        let access = self.access(cx);
        let schema = self.schema(cx);
        let is_closed = schema
            .as_ref()
            .and_then(|schema| schema.view(self.view)?.grouping.as_ref())
            .is_some_and(|grouping| grouping.closed.contains(&key));
        let total = self.shown.groups[group].total.clone();
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent;
        let toggled = key.clone();
        let menu = key.clone();
        let dropped = key.clone();
        h_flex()
            .id(("heading", group))
            .debug_selector(|| format!("heading-{group}"))
            .group("heading")
            .gap_1p5()
            .pt_3()
            .pb_1()
            .child(
                div()
                    .id("toggle")
                    .rounded(px(3.))
                    .cursor_pointer()
                    .hover(move |button| button.bg(hover))
                    .child(symbol(
                        if is_closed {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        },
                        1.,
                        muted,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let key = toggled.clone();
                        this.change_view(cx, move |view| {
                            if let Some(grouping) = &mut view.grouping {
                                grouping.toggle_closed(&key);
                            }
                        });
                    })),
            )
            .child(label)
            .child(div().text_color(muted).child(SharedString::from(total)))
            .child(
                h_flex()
                    .invisible()
                    .group_hover("heading", |buttons| buttons.visible())
                    .when(access.views, |row| {
                        row.child(
                            Button::new("group-menu")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Ellipsis)
                                .on_click(cx.listener(
                                    move |this, event: &ClickEvent, window, cx| {
                                        this.group_menu(&menu, event.position(), window, cx);
                                    },
                                )),
                        )
                    })
                    .when(access.rows, |row| {
                        row.child(
                            Button::new("add-to-group")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Plus)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let key = key.clone();
                                    this.add_and_edit(Some(&key), None, window, cx);
                                })),
                        )
                    }),
            )
            .drag_over::<DraggedRow>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(move |this, dragged: &DraggedRow, window, cx| {
                this.drop_row(dragged, None, Some(&dropped), window, cx);
            }))
            .into_any_element()
    }

    /// The key of a group and how it is written.
    pub(super) fn group_label(
        &self,
        group: usize,
        cx: &Context<Self>,
    ) -> Option<(GroupKey, AnyElement)> {
        let key = self.shown.groups.get(group)?.key.clone()?;
        let label = self.key_label(&key, cx)?;
        Some((key, label))
    }

    pub(super) fn key_label(&self, key: &GroupKey, cx: &Context<Self>) -> Option<AnyElement> {
        let schema = self.schema(cx)?;
        let grouping = schema.view(self.view)?.grouping.as_ref()?;
        let property = schema.property(grouping.property)?;
        let text = grouping.label(key, property, dates::today());
        Some(match grouping.color(key, property) {
            Some(color) => tag(text, color, cx).into_any_element(),
            None => div()
                .min_w_0()
                .truncate()
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(SharedString::from(text))
                .into_any_element(),
        })
    }

    pub(super) fn new_line(&self, group: usize, inset: f32, cx: &mut Context<Self>) -> AnyElement {
        if !self.access(cx).rows {
            return div().h(rems(0.5)).into_any_element();
        }
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent;
        let key = self
            .shown
            .groups
            .get(group)
            .and_then(|group| group.key.clone());
        div()
            .pl(rems(inset))
            .child(
                h_flex()
                    .id(("new", group))
                    .debug_selector(|| format!("new-{group}"))
                    .h(rems(ROW_HEIGHT))
                    .px_2()
                    .gap_1p5()
                    .rounded(cx.theme().radius)
                    .text_color(muted)
                    .cursor_pointer()
                    .hover(move |line| line.bg(hover))
                    .child(symbol("plus", 0.85, muted))
                    .child("New")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let key = key.clone();
                        this.add_and_edit(key.as_ref(), None, window, cx);
                    })),
            )
            .into_any_element()
    }

    /// What each column adds up to. The line at the end can be changed.
    fn totals(
        &self,
        shape: &TableShape,
        totals: &[(PropertyId, String)],
        can_change: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let can_change = can_change && self.access(cx).views;
        if !can_change && totals.is_empty() {
            return div().into_any_element();
        }
        let schema = self.schema(cx);
        let chosen = schema
            .as_ref()
            .and_then(|schema| Some(schema.view(self.view)?.totals.clone()))
            .unwrap_or_default();
        let theme = cx.theme();
        let (muted, hover, border) = (theme.muted_foreground, theme.accent, theme.border);
        let cells: Vec<_> = shape
            .columns
            .iter()
            .map(|column| {
                let id = column.property.id;
                let total = totals.iter().find(|(property, _)| *property == id);
                let text = total.zip(chosen.get(&id));
                h_flex()
                    .id(SharedString::from(format!("total-{id}")))
                    .debug_selector(|| format!("total-{}", column.property.name))
                    .group("total")
                    .flex_none()
                    .w(rems(column.width))
                    .h(rems(ROW_HEIGHT))
                    .px_2()
                    .gap_1()
                    .justify_end()
                    .overflow_hidden()
                    .map(|cell| match text {
                        Some(((_, value), total)) => cell
                            .child(div().text_xs().text_color(muted).child(total.short_label()))
                            .child(SharedString::from(value.clone())),
                        None => cell.when(can_change, |cell| {
                            cell.text_color(muted).child(
                                div()
                                    .invisible()
                                    .group_hover("total", |text| text.visible())
                                    .child("Calculate"),
                            )
                        }),
                    })
                    .when(can_change, |cell| {
                        cell.cursor_pointer()
                            .hover(move |cell| cell.bg(hover))
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                this.total_menu(id, event.position(), window, cx);
                            }))
                    })
                    .into_any_element()
            })
            .collect();
        let count = can_change && totals.is_empty();
        self.line(shape, Self::gutter().into_any_element(), cells, cx)
            .flex_none()
            .debug_selector(|| "totals".into())
            .when(!count, |line| line.border_t_1().border_color(border))
            .into_any_element()
    }
}

/// What opens when an address in a cell is followed.
pub(super) fn address(property: &Property, text: &str) -> Option<String> {
    let text = text.trim();
    let address = match property.kind {
        PropertyKind::Url => tars_core::normalize_link(text)?,
        PropertyKind::Email => {
            tars_core::normalize_link(text).filter(|link| link.starts_with("mailto:"))?
        }
        PropertyKind::Phone => {
            let digits: String = text
                .chars()
                .filter(|char| char.is_ascii_digit() || *char == '+')
                .collect();
            // Only digits are left, so this can't start anything but a call.
            return (!digits.is_empty()).then(|| format!("tel:{digits}"));
        }
        PropertyKind::Title
        | PropertyKind::Text
        | PropertyKind::Number(_)
        | PropertyKind::Select(_)
        | PropertyKind::MultiSelect(_)
        | PropertyKind::Status(_)
        | PropertyKind::Date(_)
        | PropertyKind::Checkbox
        | PropertyKind::Files
        | PropertyKind::CreatedTime(_)
        | PropertyKind::EditedTime(_)
        | PropertyKind::UniqueId { .. } => return None,
    };
    tars_core::is_safe_link(&address).then_some(address)
}
