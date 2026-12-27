//! Rows as lines and properties as columns.

use std::{rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    Role, SharedString, Stateful, Window, div, list, prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{Color, PageId, PropertyId};
use tars_data::{
    Column, DEFAULT_WIDTH, GroupKey, Grouping, Nesting, Property, PropertyKind, PropertyType, Row,
    Schema, TITLE_WIDTH, Value, View,
};

use super::{
    At, DatabaseView, DraggedRow, INLINE_ITEMS, Item, Place, Resizing,
    cell::{Lines, render_value, tag, tag_color, type_icon},
    panels::Which,
};
use crate::{
    access::pressable,
    dates,
    drag::DragLabel,
    icons::{page_icon, symbol},
    library::databases::{NewRow, clock},
    theme,
};

/// Beside the rows, for their handle. In rems.
pub(super) const GUTTER: f32 = 1.5;
const ROW_HEIGHT: f32 = 2.1;
const NARROWEST: f32 = 48.;
const WIDEST: f32 = 1200.;
/// How tall a long table inside a page is.
const INLINE_HEIGHT: f32 = 34.;
/// How far each level of sub-items is moved in, in rems.
const NEST_WIDTH: f32 = 1.4;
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
    /// Whether rows can have others under them.
    is_nested: bool,
    can_edit: bool,
    can_move: bool,
}

/// How a row is shown under others.
#[derive(Clone, Copy)]
pub(super) struct Nest {
    pub depth: u8,
    pub has_children: bool,
    pub is_open: bool,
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
            is_nested: self.is_nested(schema, view),
            can_edit,
            can_move: can_edit,
        }
    }

    /// Whether a view shows sub-items under their rows.
    pub(super) fn is_nested(&self, schema: &Schema, view: &View) -> bool {
        let is_searching = self
            .seen
            .as_ref()
            .is_some_and(|(_, _, search, _)| !search.is_empty());
        schema.sub_items().is_some() && view.nesting == Nesting::Nested && !is_searching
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
            .role(Role::Table)
            .aria_label("Rows")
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

    /// Puts cells in a line. The first ones stay when the table scrolls. `tint`
    /// is the background of the line, which has to cover that part again.
    fn line(
        &self,
        shape: &TableShape,
        gutter: AnyElement,
        mut cells: Vec<AnyElement>,
        tint: Option<Hsla>,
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
            .when_some(tint, |line, color| line.bg(color))
            .child(h_flex().items_stretch().children(rest))
            .child(
                h_flex()
                    .relative()
                    .flex_none()
                    .items_stretch()
                    .when(is_frozen, |part| {
                        part.left(scrolled)
                            .child(theme::cover(cx))
                            .children(tint.map(|color| div().absolute().inset_0().bg(color)))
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
        let line = self.line(shape, Self::gutter().into_any_element(), cells, None, cx);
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
            .map(|cell| pressable(cell, Role::ColumnHeader, name.clone(), cx))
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
            Item::Heading(at) => div()
                .pl(rems(GUTTER))
                .child(self.heading(at, cx))
                .into_any_element(),
            Item::Row { at, row, depth } => self.table_row(row, at, depth, shape, window, cx),
            Item::New(at) => self.new_line(at, GUTTER, cx),
            Item::NewChild { parent, depth } => self.new_child(parent, depth, GUTTER, cx),
            Item::Totals(at) => {
                let totals = self.group_at(at).map(|group| &group.totals);
                let totals = totals.cloned().unwrap_or_default();
                self.totals(shape, &totals, false, cx)
            }
            Item::Cards { .. } | Item::Lane(_) => div().into_any_element(),
        }
    }

    fn table_row(
        &self,
        row: PageId,
        at: At,
        depth: u8,
        shape: &TableShape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(values) = self.row(row, cx) else {
            return div().into_any_element();
        };
        let border = cx.theme().border;
        let nest = shape.is_nested.then(|| self.nest(row, depth));
        let colors = self.shown.colors.get(&row).cloned();
        let cells: Vec<_> = shape
            .columns
            .iter()
            .map(|column| {
                let nest = nest.filter(|_| column.property.is_title());
                let id = column.property.id;
                let color = colors
                    .as_ref()
                    .and_then(|colors| colors.cells.iter().find(|(one, _)| *one == id))
                    .map(|(_, color)| *color);
                self.table_cell(&values, column, nest, color, shape.can_edit, window, cx)
            })
            .collect();
        let gutter = self.row_handle(&values, at, shape, cx);
        let label = self.row_label(&values);
        let keys = self.keys_at(at);
        let background = colors
            .and_then(|colors| colors.row)
            .map(|color| row_color(color, cx));
        self.line(shape, gutter, cells, background, cx)
            .id(SharedString::from(format!("row-{}-{row}", at.name())))
            .role(Role::Row)
            .aria_label(label)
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
                        this.drop_row(dragged, Some(row), &keys, window, cx);
                    }))
            })
            .into_any_element()
    }

    pub(super) fn nest(&self, row: PageId, depth: u8) -> Nest {
        let children = self.shown.children.get(&row);
        Nest {
            depth,
            has_children: children.is_some_and(|children| !children.is_empty()),
            is_open: self.opened.contains(&row),
        }
    }

    /// The space in front of a title, with a button for the rows under it.
    pub(super) fn nest_toggle(
        &self,
        row: PageId,
        nest: Nest,
        group: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent;
        div()
            .flex_none()
            .pl(rems(f32::from(nest.depth) * NEST_WIDTH))
            .child(
                div()
                    .id("toggle-row")
                    .role(Role::DisclosureTriangle)
                    .aria_label("Rows inside")
                    .aria_expanded(nest.is_open)
                    .debug_selector(move || format!("toggle-row-{row}"))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .hover(move |button| button.bg(hover))
                    // A row without any can still get one.
                    .when(!nest.has_children && !nest.is_open, |button| {
                        button
                            .invisible()
                            .group_hover(group, |button| button.visible())
                    })
                    .child(symbol(
                        if nest.is_open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        1.,
                        muted,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_row(row, cx);
                    })),
            )
    }

    /// The dots beside a row: a menu, and the place to drag it by.
    fn row_handle(
        &self,
        values: &Row,
        at: At,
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
            groups: self.keys_at(at),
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

    #[expect(
        clippy::too_many_arguments,
        reason = "all of it says how one cell looks"
    )]
    fn table_cell(
        &self,
        row: &Row,
        column: &TableColumn,
        nest: Option<Nest>,
        color: Option<Color>,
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
        let color = color.map(|color| row_color(color, cx));
        self.cell(row, &column.property, lines, nest, can_edit, window, cx)
            .when_some(color, |cell, color| cell.bg(color))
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
    #[expect(
        clippy::too_many_arguments,
        reason = "all of it says how one cell looks"
    )]
    pub(super) fn cell(
        &self,
        row: &Row,
        property: &Property,
        lines: Lines,
        nest: Option<Nest>,
        can_edit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let page = row.page;
        let id = property.id;
        let kind = property.kind.kind();
        let value = row.cell(property, &clock().zone);
        let is_selected = self.selected == Some((page, id));
        let is_marked = self
            .marked
            .as_ref()
            .is_some_and(|marked| marked.has(page, id));
        let toggle = nest.map(|nest| self.nest_toggle(page, nest, "cell", cx));
        let blue = theme::link(cx);
        let theme = cx.theme();
        let (muted, hover, radius) = (theme.muted_foreground, theme.accent, theme.radius);
        let background = theme.background;
        let library = self.library.clone();
        let shown = match &property.kind {
            PropertyKind::Button(button) => Some(self.row_button(page, id, button, cx)),
            PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Number(_)
            | PropertyKind::Select(_)
            | PropertyKind::MultiSelect(_)
            | PropertyKind::Status(_)
            | PropertyKind::Date(_)
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::Files
            | PropertyKind::CreatedTime(_)
            | PropertyKind::EditedTime(_)
            | PropertyKind::UniqueId { .. }
            | PropertyKind::Relation(_)
            | PropertyKind::Rollup(_)
            | PropertyKind::Formula(_)
            | PropertyKind::Place => render_value(
                page,
                property,
                value.as_deref(),
                lines,
                &library,
                window,
                cx,
            ),
        };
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
                .children(toggle)
                .children(icon)
                .children(shown)
                .into_any_element()
        } else {
            div().min_w_0().children(shown).into_any_element()
        };
        let title = row.title.clone();
        let spoken = window.is_a11y_active().then(|| match value.as_deref() {
            Some(value) => property.text(value, dates::today()),
            None => "Empty".into(),
        });
        let button =
            |id: &'static str, name: &'static str, icon: &'static str, label: &'static str| {
                h_flex()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(name)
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
                    button("open-row", "Open", "panel-right", "OPEN").on_click(cx.listener(
                        move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_popup(window, cx);
                            this.open_row(page, how, window, cx);
                        },
                    )),
                )
            }
            (_, Some(Value::Text(text))) => address(property, text).map(|address| {
                button("open-link", "Open the link", "arrow-up-right", "").on_click(
                    move |_, _, cx| {
                        cx.stop_propagation();
                        cx.open_url(&address);
                    },
                )
            }),
            _ => None,
        };
        div()
            .id(SharedString::from(format!("cell-{page}-{id}")))
            .role(Role::Cell)
            .when_some(spoken, |cell, text| {
                cell.aria_label(property.name.to_string()).aria_value(text)
            })
            .aria_selected(is_selected || is_marked)
            .when(is_selected, |cell| cell.aria_active_descendant())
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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| this.pressed = Some((page, id))),
            )
            // Dragging over cells selects them.
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.pressed = None;
                    } else if let Some(pressed) = this.pressed
                        && !cx.has_active_drag()
                        && (this.anchor.is_some() || pressed != (page, id))
                        && this.selected != Some((page, id))
                    {
                        this.close_popup(window, cx);
                        this.focus.focus(window, cx);
                        this.anchor = Some(pressed);
                        this.selected = Some((page, id));
                        cx.notify();
                    }
                }),
            )
            .when(is_marked, |cell| cell.bg(blue.opacity(0.14)))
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

    pub(super) fn heading(&self, at: At, cx: &mut Context<Self>) -> AnyElement {
        let Some((key, label)) = self.group_label(at, cx) else {
            return div().into_any_element();
        };
        let access = self.access(cx);
        let schema = self.schema(cx);
        let which = Which::of(at);
        let is_closed = schema
            .as_ref()
            .and_then(|schema| which.of_view(schema.view(self.view)?))
            .is_some_and(|grouping| grouping.closed.contains(&key));
        let total = self.group_at(at).map(|group| group.total.clone());
        let keys = self.keys_at(at);
        let name = at.name();
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent;
        let toggled = key.clone();
        let menu = key;
        let dropped = keys.clone();
        h_flex()
            .id(SharedString::from(format!("heading-{name}")))
            .debug_selector(|| format!("heading-{name}"))
            .group("heading")
            .gap_1p5()
            .when(at.inner.is_some(), |line| line.pl_4())
            .pt_3()
            .pb_1()
            .child(
                div()
                    .id("toggle")
                    .role(Role::DisclosureTriangle)
                    .aria_label("Group")
                    .aria_expanded(!is_closed)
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
                            if let Some(grouping) = which.of_view_mut(view) {
                                grouping.toggle_closed(&key);
                            }
                        });
                    })),
            )
            .child(label)
            .children(total.map(|total| div().text_color(muted).child(SharedString::from(total))))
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
                                        this.group_menu(which, &menu, event.position(), window, cx);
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
                                    this.add_in(&keys, window, cx);
                                })),
                        )
                    }),
            )
            .drag_over::<DraggedRow>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(move |this, dragged: &DraggedRow, window, cx| {
                this.drop_row(dragged, None, &dropped, window, cx);
            }))
            .into_any_element()
    }

    /// The key of a group and how it is written.
    pub(super) fn group_label(&self, at: At, cx: &Context<Self>) -> Option<(GroupKey, AnyElement)> {
        let key = self.group_at(at)?.key.clone()?;
        let label = self.key_label(Which::of(at), &key, cx)?;
        Some((key, label))
    }

    /// How a group is called.
    pub(super) fn key_name(&self, grouping: &Grouping, key: &GroupKey, cx: &App) -> String {
        if let GroupKey::Page(page) = key {
            let note = self.library.read(cx).note(*page);
            return note.map_or("Untitled", |note| note.display_title()).into();
        }
        let schema = self.schema(cx);
        let property = schema
            .as_ref()
            .and_then(|schema| schema.property(grouping.property));
        property.map_or_else(String::new, |property| {
            grouping.label(key, property, dates::today())
        })
    }

    pub(super) fn key_label(
        &self,
        which: Which,
        key: &GroupKey,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let schema = self.schema(cx)?;
        let grouping = which.of_view(schema.view(self.view)?)?;
        let property = schema.property(grouping.property)?;
        let text = self.key_name(grouping, key, cx);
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

    /// Adds a row to some groups.
    pub(super) fn add_in(
        &mut self,
        groups: &[GroupKey],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new = NewRow {
            groups,
            ..NewRow::default()
        };
        self.add_and_edit(new, window, cx);
    }

    /// The line that adds a row under another one.
    pub(super) fn new_child(
        &self,
        parent: PageId,
        depth: u8,
        inset: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.access(cx).rows {
            return div().into_any_element();
        }
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent;
        div()
            .pl(rems(inset))
            .child(
                h_flex()
                    .id(SharedString::from(format!("new-under-{parent}")))
                    .debug_selector(|| format!("new-under-{parent}"))
                    .h(rems(ROW_HEIGHT))
                    .pl(rems(f32::from(depth) * NEST_WIDTH + 0.5))
                    .pr_2()
                    .gap_1p5()
                    .rounded(cx.theme().radius)
                    .text_color(muted)
                    .cursor_pointer()
                    .hover(move |line| line.bg(hover))
                    .child(symbol("plus", 0.85, muted))
                    .child("New sub-item")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.add_child(parent, window, cx);
                    })),
            )
            .into_any_element()
    }

    pub(super) fn new_line(&self, at: At, inset: f32, cx: &mut Context<Self>) -> AnyElement {
        if !self.access(cx).rows {
            return div().h(rems(0.5)).into_any_element();
        }
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent;
        let keys = self.keys_at(at);
        let name = at.name();
        div()
            .pl(rems(inset))
            .child(
                h_flex()
                    .id(SharedString::from(format!("new-{name}")))
                    .map(|line| pressable(line, Role::Button, "New row", cx))
                    .debug_selector(|| format!("new-{name}"))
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
                        this.add_in(&keys, window, cx);
                    })),
            )
            .into_any_element()
    }

    /// The button of a row, which does something.
    pub(super) fn row_button(
        &self,
        row: PageId,
        property: PropertyId,
        button: &tars_data::Button,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (border, hover, muted) = (theme.border, theme.accent, theme.muted_foreground);
        let is_ready = !button.steps.is_empty();
        let label = SharedString::from(button.label.clone());
        let button = button.clone();
        h_flex()
            .min_w_0()
            .child(
                div()
                    .id(SharedString::from(format!("button-{row}-{property}")))
                    .debug_selector(|| format!("button-{label}-{row}"))
                    .min_w_0()
                    .px_2()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(border)
                    .truncate()
                    .when(!is_ready, |one| one.text_color(muted))
                    .when(is_ready, |one| {
                        one.cursor_pointer().hover(move |one| one.bg(hover))
                    })
                    .child(if label.trim().is_empty() {
                        "Button".into()
                    } else {
                        label
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        // The card or cell around it would open.
                        cx.stop_propagation();
                        this.press(row, &button, window, cx);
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
        self.line(shape, Self::gutter().into_any_element(), cells, None, cx)
            .flex_none()
            .debug_selector(|| "totals".into())
            .when(!count, |line| line.border_t_1().border_color(border))
            .into_any_element()
    }
}

/// The background of a row that a rule coloured.
pub(super) fn row_color(color: Color, cx: &App) -> Hsla {
    tag_color(color, cx).opacity(0.5)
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
        | PropertyKind::UniqueId { .. }
        | PropertyKind::Relation(_)
        | PropertyKind::Rollup(_)
        | PropertyKind::Formula(_)
        | PropertyKind::Button(_)
        | PropertyKind::Place => return None,
    };
    tars_core::is_safe_link(&address).then_some(address)
}
