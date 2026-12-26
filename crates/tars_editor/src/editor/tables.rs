//! Draws tables, and commands for their rows, columns and cells.

use gpui::{
    AnyElement, ClickEvent, Context, CursorStyle, Div, MouseButton, MouseDownEvent, Pixels,
    Stateful, Window, div, prelude::*, px, svg,
};
use tars_core::{BlockId, Cells, Line, Place, Position, Selection, Table, TableSize, Tint};

use super::{
    Editor,
    menu::{MenuKind, MenuPlace},
    places::CELL_PADDING,
    resize::{Resizing, edge_bar},
    view::remember_place,
};

/// What a table's menu is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TablePart {
    Line(Line, usize),
    /// Every cell between two.
    Cells(Place, Place),
}

/// Something that a menu does to a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TableCommand {
    Insert(Line, usize),
    Duplicate(Line, usize),
    Remove(Line, usize),
    Tint(Place, Place, Option<Tint>),
    Clear(Place, Place),
    Merge(Place, Place),
    Unmerge(Place),
    HeaderRow,
    HeaderColumn,
    FitWidth,
}

/// Adds up sizes, starting with 0.
fn starts(sizes: &[Pixels]) -> Vec<Pixels> {
    let mut at = px(0.);
    std::iter::once(at)
        .chain(sizes.iter().map(|size| {
            at += *size;
            at
        }))
        .collect()
}

impl Editor {
    /// The cells that are selected together: more than one, in one table.
    pub(super) fn selected_cells(&self) -> Option<(TableSize, Cells)> {
        let Selection { anchor, head } = self.selection;
        if self.chosen.is_some() || anchor.block == head.block {
            return None;
        }
        let (size, from) = self.document.cell_place(anchor.block)?;
        let (other, to) = self.document.cell_place(head.block)?;
        (size == other).then(|| {
            let cells = Cells::between(from, to);
            (size, self.document.whole_cells(size, cells))
        })
    }

    /// The height of each line of a table, so that every cell fits.
    fn line_heights(&self, size: TableSize, window: &Window) -> Vec<Pixels> {
        let least = self
            .sizes
            .as_ref()
            .map_or(px(0.), |sizes| sizes.text.line_height)
            + CELL_PADDING.y * 2.;
        let mut heights = vec![least; size.rows];
        let mut tall = Vec::new();
        for (row, line) in heights.iter_mut().enumerate() {
            for column in 0..size.columns {
                let place = Place { row, column };
                let block = size.cell(place);
                if self.document.covering(size, place) != place {
                    continue;
                }
                let Some(layout) = self.shape(block, window) else {
                    continue;
                };
                let height = layout.size().height + CELL_PADDING.y * 2.;
                let rows = self.document.blocks()[block].span().rows;
                if rows == 1 {
                    *line = (*line).max(height);
                } else {
                    tall.push((row, rows, height));
                }
            }
        }
        for (row, rows, height) in tall {
            let last = (row + rows).min(size.rows) - 1;
            let room = heights[row..=last]
                .iter()
                .fold(px(0.), |all, height| all + *height);
            heights[last] += (height - room).max(px(0.));
        }
        heights
    }

    pub(super) fn render_table(
        &self,
        row: usize,
        table: &Table,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(size) = self.document.table_at(self.rows[row].block) else {
            return div().into_any_element();
        };
        let id = self.rows[row].id;
        let widths = self.table_widths(row, window);
        let (lefts, tops) = (starts(&widths), starts(&self.line_heights(size, window)));
        let (width, height) = (lefts[size.columns], tops[size.rows]);
        let selected = self
            .selected_cells()
            .filter(|(other, _)| *other == size)
            .map(|(_, cells)| cells);
        let mut cells = Vec::with_capacity(size.rows * size.columns);
        for line in 0..size.rows {
            for column in 0..size.columns {
                let place = Place { row: line, column };
                let block = size.cell(place);
                if self.document.covering(size, place) != place {
                    continue;
                }
                let Some(cell) = self.row_of(block) else {
                    continue;
                };
                let span = self.document.blocks()[block].span();
                let is_header = line == 0 && table.header_row || column == 0 && table.header_column;
                let color = match self.document.blocks()[block].tint {
                    Some(Tint::Background(color)) => Some(self.style.background_tint(color)),
                    Some(Tint::Text(_)) | None => is_header.then_some(self.style.code_background),
                };
                let right = lefts[(column + span.columns).min(size.columns)];
                let bottom = tops[(line + span.rows).min(size.rows)];
                let is_selected = selected.as_ref().is_some_and(|cells| cells.contains(place));
                cells.push(
                    div()
                        .absolute()
                        .left(lefts[column])
                        .top(tops[line])
                        // One more, so neighbours share a line.
                        .w(right - lefts[column] + px(1.))
                        .h(bottom - tops[line] + px(1.))
                        .border_1()
                        .border_color(self.style.border)
                        .when_some(color, Div::bg)
                        .child(remember_place(cx.entity(), cell, px(0.)))
                        .child(
                            div()
                                .px(CELL_PADDING.x - px(1.))
                                .py(CELL_PADDING.y - px(1.))
                                .children(self.render_text(block, window, cx)),
                        )
                        .when(is_selected, |cell| {
                            cell.child(div().absolute().inset_0().bg(self.style.selection))
                        }),
                );
            }
        }
        let edges = self
            .can_edit()
            .then(|| self.render_column_edges(row, table, &lefts, window, cx));
        let scroll = self.scroll_of(id);
        self.reveal_cell(size, &lefts, &scroll, self.block_width(row, window));
        let content = div()
            .id(("table", row))
            .w_full()
            .overflow_x_scroll()
            .track_scroll(&scroll)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(width + px(1.))
                    .h(height + px(1.))
                    .children(cells)
                    .children(edges.into_iter().flatten()),
            );
        let hovered = self
            .hovered
            .filter(|_| self.can_edit() && !self.is_dragging())
            .and_then(|hovered| self.cell_at(hovered))
            .filter(|(table, ..)| *table == row)
            .map(|(_, _, place)| place);
        let handles = hovered.map(|place| {
            let shown = (width + scroll.offset().x).min(self.block_width(row, window));
            self.render_table_handles(
                id,
                size,
                place,
                (
                    lefts[place.column] + scroll.offset().x,
                    widths[place.column],
                ),
                (tops[place.row], tops[place.row + 1] - tops[place.row]),
                (shown, height),
                cx,
            )
        });
        div()
            .relative()
            .w_full()
            // Room for the button that adds a row.
            .pb(px(8.))
            .child(content)
            .children(handles.into_iter().flatten())
            .into_any_element()
    }

    /// Scrolls a wide table to the cell with the cursor.
    fn reveal_cell(
        &self,
        size: TableSize,
        lefts: &[Pixels],
        scroll: &gpui::ScrollHandle,
        room: Pixels,
    ) {
        if !self.reveal {
            return;
        }
        if let Some((_, place)) = self
            .document
            .cell_place(self.selection.head.block)
            .filter(|(other, _)| *other == size)
        {
            reveal(scroll, lefts[place.column], lefts[place.column + 1], room);
        }
    }

    fn render_column_edges(
        &self,
        row: usize,
        table: &Table,
        lefts: &[Pixels],
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let total: u32 = table.widths.iter().sum();
        let scale = if table.fit_width {
            self.block_width(row, window) / px(total.max(1) as f32)
        } else {
            self.em() / px(16.)
        };
        lefts[1..]
            .iter()
            .enumerate()
            .map(|(column, right)| {
                let area = div()
                    .group("edge")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(*right - px(4.))
                    .w(px(8.))
                    .flex()
                    .justify_center()
                    .child(edge_bar(self).w(px(3.)).h_full());
                let from = Resizing::Table {
                    column,
                    widths: table.widths.clone(),
                    scale,
                };
                self.resizes(
                    area,
                    ("table-edge", row * 1000 + column),
                    self.rows[row].id,
                    from,
                    cx,
                )
            })
            .collect()
    }

    /// The handles of the hovered row and column, and buttons that add more.
    #[expect(
        clippy::too_many_arguments,
        reason = "sizes that the table just worked out"
    )]
    fn render_table_handles(
        &self,
        id: BlockId,
        size: TableSize,
        place: Place,
        (left, width): (Pixels, Pixels),
        (top, height): (Pixels, Pixels),
        (table_width, table_height): (Pixels, Pixels),
        cx: &Context<Self>,
    ) -> [AnyElement; 4] {
        let handle = |name: &'static str, line, at, icon: &'static str| {
            div()
                .id(name)
                .absolute()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .bg(self.style.popover)
                .border_1()
                .border_color(self.style.border)
                .cursor(CursorStyle::OpenHand)
                .hover(|handle| handle.bg(self.style.hover))
                .child(svg().path(icon).size(px(12.)).text_color(self.style.muted))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.focus(window, cx);
                        this.menu = None;
                        this.start_moving_line(id, line, at, event.position);
                    }),
                )
        };
        let add = |name: &'static str, line, at| {
            div()
                .id(name)
                .absolute()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .cursor_pointer()
                .bg(self.style.code_background)
                .hover(|button| button.bg(self.style.hover))
                .child(
                    svg()
                        .path("icons/plus.svg")
                        .size(px(12.))
                        .text_color(self.style.muted),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.run_on_table(id, TableCommand::Insert(line, at), window, cx);
                }))
        };
        [
            handle(
                "column-handle",
                Line::Column,
                place.column,
                "icons/ellipsis.svg",
            )
            .left(left + width / 2. - px(12.))
            .top(px(-7.))
            .w(px(24.))
            .h(px(14.))
            .into_any_element(),
            handle(
                "row-handle",
                Line::Row,
                place.row,
                "icons/ellipsis-vertical.svg",
            )
            .left(px(-7.))
            .top(top + height / 2. - px(12.))
            .w(px(14.))
            .h(px(24.))
            .into_any_element(),
            add("add-column", Line::Column, size.columns)
                .left(table_width + px(3.))
                .top_0()
                .w(px(14.))
                .h(table_height)
                .into_any_element(),
            add("add-row", Line::Row, size.rows)
                .left_0()
                .top(table_height + px(3.))
                .w(table_width)
                .h(px(14.))
                .into_any_element(),
        ]
    }

    /// Shows what can be done with a row or column.
    pub(super) fn open_line_menu(
        &mut self,
        id: BlockId,
        line: Line,
        at: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(size) = self
            .document
            .index_of(id)
            .and_then(|table| self.document.table_at(table))
        else {
            return;
        };
        let (first, last) = match line {
            Line::Row => (
                Place { row: at, column: 0 },
                Place {
                    row: at,
                    column: size.columns - 1,
                },
            ),
            Line::Column => (
                Place { row: 0, column: at },
                Place {
                    row: size.rows - 1,
                    column: at,
                },
            ),
        };
        let beside = self.document.blocks()[size.cell(first)].id;
        self.selection = Selection {
            anchor: Position::new(size.cell(first), 0),
            head: Position::new(size.cell(last), self.document.len_of(size.cell(last))),
        };
        self.chosen = None;
        let part = TablePart::Line(line, at);
        self.open_menu(MenuKind::Table(id, part), MenuPlace::Block(beside), cx);
    }

    /// Shows what can be done with the selected cells, or the one at `block`.
    pub(super) fn open_cell_menu(&mut self, block: usize, cx: &mut Context<Self>) {
        let Some((size, place)) = self.document.cell_place(block) else {
            return;
        };
        let (from, to) = match self.selected_cells() {
            Some((other, cells)) if other == size && cells.contains(place) => (
                Place {
                    row: *cells.rows.start(),
                    column: *cells.columns.start(),
                },
                Place {
                    row: *cells.rows.end(),
                    column: *cells.columns.end(),
                },
            ),
            _ => (place, place),
        };
        let table = self.document.blocks()[size.block].id;
        let beside = self.document.blocks()[block].id;
        let part = TablePart::Cells(from, to);
        self.open_menu(MenuKind::Table(table, part), MenuPlace::Block(beside), cx);
    }

    pub(super) fn run_on_table(
        &mut self,
        id: BlockId,
        command: TableCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(window, cx, |document, selection| {
            let table = document.index_of(id)?;
            let cells = Cells::between;
            match command {
                TableCommand::Insert(line, at) => document.insert_line(table, line, at, selection),
                TableCommand::Duplicate(line, at) => {
                    document.duplicate_line(table, line, at, selection)
                }
                TableCommand::Remove(line, at) => document.remove_line(table, line, at, selection),
                TableCommand::Tint(from, to, tint) => {
                    document.tint_cells(table, &cells(from, to), tint, selection)
                }
                TableCommand::Clear(from, to) => {
                    document.clear_cells(table, &cells(from, to), selection)
                }
                TableCommand::Merge(from, to) => {
                    document.merge_cells(table, cells(from, to), selection)
                }
                TableCommand::Unmerge(place) => {
                    let size = document.table_at(table)?;
                    document.unmerge_cell(size.cell(place), selection)
                }
                TableCommand::HeaderRow => document.change_table(table, selection, |table| {
                    table.header_row = !table.header_row;
                }),
                TableCommand::HeaderColumn => document.change_table(table, selection, |table| {
                    table.header_column = !table.header_column;
                }),
                TableCommand::FitWidth => document.change_table(table, selection, |table| {
                    table.fit_width = !table.fit_width;
                }),
            }
        });
    }

    /// Empties the selected cells before something else is put there. Returns
    /// whether there were any.
    pub(crate) fn clear_selected_cells(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((size, cells)) = self.selected_cells() else {
            return false;
        };
        let first = Place {
            row: *cells.rows.start(),
            column: *cells.columns.start(),
        };
        self.edit(window, cx, |document, selection| {
            document.clear_cells(size.block, &cells, selection)
        });
        self.move_to(
            (Position::new(size.cell(first), 0), false),
            false,
            window,
            cx,
        );
        true
    }

    /// Tab and Shift+Tab. Returns whether the cursor was in a table.
    pub(super) fn move_cell(
        &mut self,
        back: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let cell = self.selection.head.block;
        if self.chosen.is_some() {
            return false;
        }
        let Some((size, _)) = self.document.cell_place(cell) else {
            return false;
        };
        let next = self.document.next_cell(cell, back);
        if next.is_none() && !back {
            // Tab in the last cell adds a row, as in other apps.
            self.edit(window, cx, |document, selection| {
                document.insert_line(size.block, Line::Row, size.rows, selection)
            });
        }
        if let Some(next) = next.or_else(|| self.document.next_cell(cell, back)) {
            self.go_into(next, window, cx);
        }
        true
    }

    /// Enter in a table goes to the cell below. Returns whether it did.
    pub(super) fn go_down_in_table(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let head = self.selection.head;
        let Some((size, _)) = self.document.cell_place(head.block) else {
            return false;
        };
        match self.document.cell_beyond(head.block, true) {
            Some(below) => self.go_into(below, window, cx),
            None => {
                // Below the last row is the block after the table.
                let end = self.document.subtree(size.block).end;
                if self.document.text(end).is_some() {
                    self.move_to((Position::new(end, 0), false), false, window, cx);
                }
            }
        }
        true
    }

    fn go_into(&mut self, cell: usize, window: &Window, cx: &mut Context<Self>) {
        let end = Position::new(cell, self.document.len_of(cell));
        self.move_to((end, false), false, window, cx);
    }
}

/// Scrolls sideways until everything from `left` to `right` can be seen.
pub(super) fn reveal(scroll: &gpui::ScrollHandle, left: Pixels, right: Pixels, room: Pixels) {
    let mut offset = scroll.offset();
    let shown = (right + offset.x).min(room);
    let moved = if left + offset.x < px(0.) {
        -left
    } else if right + offset.x > shown {
        room - right
    } else {
        return;
    };
    offset.x = moved.min(px(0.));
    scroll.set_offset(offset);
}
