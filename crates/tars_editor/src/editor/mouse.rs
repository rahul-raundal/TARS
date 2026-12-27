//! Selecting with the mouse, and dragging blocks to another place.

use std::{ops::Range, time::Duration};

use gpui::{
    Bounds, Context, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Task, Window,
    point, px, size,
};
use tars_core::{BlockId, Line, PageLink, Position, Selection};

use super::{Editor, EditorEvent, pages::Target, places::COLUMN_GAP, resize::Resizing};
use crate::movement;

/// How often the page moves while the pointer is held past its edge.
const SCROLL_TICK: Duration = Duration::from_millis(16);
/// How far the pointer moves before a press becomes a drag.
const DRAG_DISTANCE: Pixels = px(4.);
/// Holding a block this close to the edge scrolls the page.
const EDGE: Pixels = px(24.);
/// A block let go this far left of another one goes beside it.
const BESIDE: Pixels = px(52.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Character,
    Word,
    Block,
}

/// The mouse button is held down.
pub(super) struct Drag {
    kind: DragKind,
    start: Point<Pixels>,
    pointer: Point<Pixels>,
    /// Whether the pointer has moved far enough to mean it.
    moved: bool,
    /// Runs while the pointer is at or past the edge of the page.
    scrolling: Option<Task<()>>,
}

enum DragKind {
    /// Selecting text.
    Text {
        unit: Unit,
        /// What the first click selected. It always stays selected.
        origin: Range<Position>,
        /// What to open if the button is let go without moving.
        link: Option<Target>,
    },
    /// Selecting whole blocks, starting beside this row.
    Blocks {
        row: usize,
        /// A page to open if the button is let go without moving.
        opens: Option<PageLink>,
        /// Whether that is a click on the block itself, not beside it.
        acts: bool,
    },
    /// Moving blocks by their handle.
    Handle {
        blocks: Vec<usize>,
        target: Option<DropTarget>,
    },
    /// Making something larger or smaller.
    Resize { block: BlockId, from: Resizing },
    /// Moving a row or column of a table by its handle.
    Line {
        table: BlockId,
        line: Line,
        from: usize,
        target: Option<(usize, Bounds<Pixels>)>,
    },
}

/// Where dragged blocks go if they are let go now.
#[derive(Debug, Clone, PartialEq)]
struct DropTarget {
    place: DropPlace,
    line: Bounds<Pixels>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DropPlace {
    Between {
        gap: usize,
        depth: usize,
    },
    /// Beside a block, in a column of their own.
    Beside {
        block: usize,
        right: bool,
    },
}

impl Editor {
    fn start_drag(&mut self, kind: DragKind, at: Point<Pixels>) {
        self.drag = Some(Drag {
            kind,
            start: at,
            pointer: at,
            moved: false,
            scrolling: None,
        });
    }

    pub(super) fn start_resizing(&mut self, block: BlockId, from: Resizing, at: Point<Pixels>) {
        self.start_drag(DragKind::Resize { block, from }, at);
    }

    pub(super) fn start_moving_line(
        &mut self,
        table: BlockId,
        line: Line,
        from: usize,
        at: Point<Pixels>,
    ) {
        let kind = DragKind::Line {
            table,
            line,
            from,
            target: None,
        };
        self.start_drag(kind, at);
    }

    pub(super) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.menu = None;
        // An input method can't be told to finish, so its text stays until then.
        if self.marked.is_some() {
            return;
        }
        let Some(row) = self.row_at(event.position) else {
            return;
        };
        let block = self.rows[row].block;
        let shift = event.modifiers.shift;
        if shift && event.modifiers.alt {
            return self.toggle_chosen(row, cx);
        }
        if shift
            && let Some(from) = self.chosen_anchor_or_cursor()
            && from != row
        {
            return self.choose_range(from, row, cx);
        }

        let below = self
            .painted_rows
            .get(&row)
            .is_some_and(|bounds| event.position.y >= bounds.bottom());
        if !self.is_text_shown(row) {
            if below && self.can_edit() {
                // The empty space under a divider at the end of the page.
                return self.edit(window, cx, |document, selection| {
                    document.insert_beside(block, false, selection)
                });
            }
            let is_on_it = !shift && !below && !self.is_beside(row, event.position.x, window);
            let is_twice = event.click_count == 2;
            if is_on_it && is_twice && self.open_drawing(self.rows[row].id, cx) {
                return;
            }
            let opens = self.page_of(block).filter(|_| is_on_it);
            if opens.is_none() {
                self.choose_range(row, row, cx);
            }
            let kind = DragKind::Blocks {
                row,
                opens,
                acts: is_on_it,
            };
            return self.start_drag(kind, event.position);
        }
        let Some((position, at_row_end)) = self.position_at(event.position) else {
            return;
        };
        let in_margin = !below && self.is_beside(row, event.position.x, window);

        let unit = match event.click_count {
            0 | 1 => Unit::Character,
            2 => Unit::Word,
            _ => Unit::Block,
        };
        let origin = if shift {
            self.selection.anchor..self.selection.anchor
        } else {
            self.unit_around(unit, position)
        };
        let link = (unit == Unit::Character && !shift)
            .then(|| self.target_at(event.position))
            .flatten();
        let kind = if in_margin && !shift {
            DragKind::Blocks {
                row,
                opens: None,
                acts: false,
            }
        } else {
            DragKind::Text {
                unit,
                origin: origin.clone(),
                link,
            }
        };
        self.start_drag(kind, event.position);
        if unit == Unit::Character {
            self.move_to((position, at_row_end), shift, window, cx);
        } else {
            let selection = Selection {
                anchor: origin.start,
                head: origin.end,
            };
            self.select(selection, window, cx);
        }
        // The page is where the user clicked, so it should not move.
        self.reveal = false;
    }

    fn unit_around(&self, unit: Unit, at: Position) -> Range<Position> {
        match unit {
            Unit::Character => at..at,
            Unit::Word => movement::word_around(&self.document, at),
            Unit::Block => movement::block_around(&self.document, at),
        }
    }

    /// The handle beside a block was pressed.
    pub(super) fn handle_down(
        &mut self,
        row: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        self.menu = None;
        let Some(pressed) = self.rows.get(row) else {
            return;
        };
        let blocks = if self.is_chosen(row) {
            self.targets()
        } else {
            vec![pressed.block]
        };
        let target = None;
        self.start_drag(DragKind::Handle { blocks, target }, event.position);
        cx.notify();
    }

    pub(super) fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.drag.is_some() {
            if event.pressed_button == Some(MouseButton::Left) {
                self.drag_to(event.position, window, cx);
            } else {
                // The button was let go outside the window.
                self.drag = None;
                self.resized = None;
                cx.notify();
            }
            return;
        }
        let inside = self.viewport.contains(&event.position);
        let on_link = inside && self.target_at(event.position).is_some();
        let hovered = inside
            .then(|| {
                self.painted_rows
                    .iter()
                    .find(|(_, bounds)| bounds.top() <= event.position.y)
                    .and_then(|_| self.row_at(event.position))
            })
            .flatten();
        if on_link != self.pointer_on_link || hovered != self.hovered {
            self.pointer_on_link = on_link;
            self.hovered = hovered;
            cx.notify();
        }
    }

    fn drag_to(&mut self, pointer: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        drag.pointer = pointer;
        let distance = pointer - drag.start;
        drag.moved |= distance.x.abs() > DRAG_DISTANCE || distance.y.abs() > DRAG_DISTANCE;
        let moved = drag.moved;
        match &drag.kind {
            DragKind::Text { unit, origin, .. } => {
                let (unit, origin) = (*unit, origin.clone());
                self.drag_text(unit, &origin, pointer, window, cx);
            }
            DragKind::Blocks { row, .. } => {
                let from = *row;
                if moved && let Some(to) = self.row_at(pointer) {
                    self.choose_range(from, to, cx);
                    self.reveal = false;
                }
            }
            DragKind::Handle { blocks, .. } => {
                if moved {
                    let blocks = blocks.clone();
                    let found = self.drop_target(&blocks, pointer, window);
                    if let Some(Drag {
                        kind: DragKind::Handle { target, .. },
                        ..
                    }) = &mut self.drag
                    {
                        *target = found;
                    }
                    cx.notify();
                }
            }
            DragKind::Resize { block, from } => {
                let (block, from) = (*block, from.clone());
                self.resize_to(block, &from, distance);
                cx.notify();
                return;
            }
            DragKind::Line {
                table, line, from, ..
            } => {
                let (table, line, from) = (*table, *line, *from);
                if moved {
                    let found = self.line_target(table, line, from, pointer);
                    if let Some(Drag {
                        kind: DragKind::Line { target, .. },
                        ..
                    }) = &mut self.drag
                    {
                        *target = found;
                    }
                    cx.notify();
                }
                return;
            }
        }
        self.scroll_while_dragging(window, cx);
    }

    fn drag_text(
        &mut self,
        unit: Unit,
        origin: &Range<Position>,
        pointer: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some((position, at_row_end)) = self.position_at(pointer) else {
            return;
        };
        let around = self.unit_around(unit, position);
        let selection = if around.start < origin.start {
            Selection {
                anchor: origin.end,
                head: around.start,
            }
        } else {
            Selection {
                anchor: origin.start,
                head: around.end.max(origin.end),
            }
        };
        if selection != self.selection {
            if let Some(Drag {
                kind: DragKind::Text { link, .. },
                ..
            }) = &mut self.drag
            {
                *link = None;
            }
            self.select(selection, window, cx);
            self.at_row_end = at_row_end && unit == Unit::Character;
            // Scrolling follows the pointer instead of the cursor.
            self.reveal = false;
        }
    }

    /// The gap between rows nearest to the pointer, and how deep to go there.
    fn drop_target(
        &self,
        blocks: &[usize],
        pointer: Point<Pixels>,
        window: &Window,
    ) -> Option<DropTarget> {
        let row = self.unit_row(self.row_at(pointer)?);
        let bounds = self.painted_rows.get(&row)?;
        let frame = self.frame_of(row);
        let moving = self.document.whole_blocks(blocks);
        let is_moving = |block: usize| moving.iter().any(|range| range.contains(&block));
        let (gutter, margin) = if frame.is_some() {
            (COLUMN_GAP, px(0.))
        } else {
            (self.margin(window), self.margin(window))
        };
        let (left, right) = (bounds.left() + gutter, bounds.right() - margin);
        let block = self.rows[row].block;
        let to_the_right = pointer.x > right - (right - left).min(px(400.)) * 0.12;
        // Past the handle, or a block could never be dropped above another one.
        let to_the_left = pointer.x < left - BESIDE;
        let is_level = pointer.y >= bounds.top() && pointer.y < bounds.bottom();
        if (to_the_left || to_the_right) && is_level && !is_moving(block) && !self.is_synced(row) {
            let x = if to_the_right { right } else { left - px(8.) };
            let line = Bounds::new(point(x, bounds.top()), size(px(3.), bounds.size.height));
            let place = DropPlace::Beside {
                block,
                right: to_the_right,
            };
            return Some(DropTarget { place, line });
        }
        let after = pointer.y > bounds.center().y;
        let gap_row = if after { self.row_after(row) } else { row };
        let gap = self
            .rows
            .get(gap_row)
            .map_or(self.document.blocks().len(), |row| row.block);
        if moving
            .iter()
            .any(|range| range.start < gap && gap < range.end)
        {
            return None;
        }
        // The row above in the same frame, which says how deep each depth is.
        let above = self
            .rows_in(frame)
            .take_while(|row| *row < gap_row)
            .filter(|row| !is_moving(self.rows[*row].block))
            .last();
        let depths =
            self.document
                .depths_at(gap, frame.map(|frame| self.rows[frame].block), &moving);
        let top = frame.map_or(0, |frame| self.rows[frame].depth + 1);
        let lefts = self.lefts_below(above);
        let left_of = |depth: usize| lefts.get(depth.saturating_sub(top)).copied();
        let half_step = self.indent_width() / 2.;
        let depth = depths
            .clone()
            .rev()
            .find(|depth| left_of(*depth).is_some_and(|step| left + step - half_step <= pointer.x))
            .unwrap_or(*depths.start());
        let left = left + left_of(depth).unwrap_or_default();
        let y = if after { bounds.bottom() } else { bounds.top() };
        Some(DropTarget {
            place: DropPlace::Between { gap, depth },
            line: Bounds::new(
                point(left, y - px(1.5)),
                size((right - left).max(px(0.)), px(3.)),
            ),
        })
    }

    fn is_synced(&self, row: usize) -> bool {
        self.block_of(row).synced().is_some()
    }

    /// Where a dragged row or column of a table would go.
    fn line_target(
        &self,
        table: BlockId,
        line: Line,
        from: usize,
        pointer: Point<Pixels>,
    ) -> Option<(usize, Bounds<Pixels>)> {
        let row = self.row_of(self.document.index_of(table)?)?;
        let (_, _, place) = self.cell_at(self.cell_near(row, pointer)?)?;
        let to = match line {
            Line::Row => place.row,
            Line::Column => place.column,
        };
        let cells = self
            .painted_rows
            .range(row + 1..self.row_after(row))
            .filter(|(cell, _)| {
                self.cell_at(**cell)
                    .is_some_and(|(_, _, place)| match line {
                        Line::Row => place.row == to,
                        Line::Column => place.column == to,
                    })
            })
            .map(|(_, bounds)| *bounds);
        let all = cells.reduce(|all, next| all.union(&next))?;
        // The line is on the side where the moved one ends up.
        let is_after = to > from;
        let bar = match line {
            Line::Row => {
                let y = if is_after { all.bottom() } else { all.top() };
                Bounds::new(point(all.left(), y - px(1.5)), size(all.size.width, px(3.)))
            }
            Line::Column => {
                let x = if is_after { all.right() } else { all.left() };
                Bounds::new(point(x - px(1.5), all.top()), size(px(3.), all.size.height))
            }
        };
        (to != from).then_some((to, bar))
    }

    /// Where to draw the line that shows where blocks will go.
    pub(super) fn guide_line(&self) -> Option<Bounds<Pixels>> {
        match &self.drag.as_ref()?.kind {
            DragKind::Handle { target, .. } => Some(target.as_ref()?.line),
            DragKind::Line { target, .. } => Some(target.as_ref()?.1),
            DragKind::Text { .. } | DragKind::Blocks { .. } | DragKind::Resize { .. } => None,
        }
    }

    /// Whether a block is being dragged somewhere else.
    pub(super) fn is_moving(&self, block: usize) -> bool {
        let Some(drag) = self.drag.as_ref().filter(|drag| drag.moved) else {
            return false;
        };
        match &drag.kind {
            DragKind::Handle { blocks, .. } => {
                blocks.contains(&block)
                    || self
                        .document
                        .ancestors(block)
                        .any(|above| blocks.contains(&above))
            }
            DragKind::Text { .. }
            | DragKind::Blocks { .. }
            | DragKind::Resize { .. }
            | DragKind::Line { .. } => false,
        }
    }

    pub(super) const fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// How far to scroll each tick. It grows with the distance from the edge.
    fn drag_scroll(&self) -> Pixels {
        let Some(drag) = &self.drag else {
            return px(0.);
        };
        // Blocks are dropped inside the page, so they scroll it before the edge.
        let inset = match drag.kind {
            DragKind::Handle { .. } if drag.moved => EDGE,
            DragKind::Handle { .. } | DragKind::Text { .. } | DragKind::Blocks { .. } => px(0.),
            DragKind::Resize { .. } | DragKind::Line { .. } => return px(0.),
        };
        let above = (self.viewport.top() + inset - drag.pointer.y).max(px(0.));
        let below = (drag.pointer.y - self.viewport.bottom() + inset).max(px(0.));
        ((below - above) * 0.25).clamp(px(-40.), px(40.))
    }

    fn scroll_while_dragging(&mut self, window: &Window, cx: &mut Context<Self>) {
        let moving = self.drag_scroll() != px(0.);
        let Some(drag) = &mut self.drag else {
            return;
        };
        if !moving {
            drag.scrolling = None;
        } else if drag.scrolling.is_none() {
            drag.scrolling = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(SCROLL_TICK).await;
                    let moved = this.update_in(cx, |this, window, cx| this.scroll_tick(window, cx));
                    // An error here only means the window is closing.
                    if moved.is_err() {
                        return;
                    }
                }
            }));
        }
    }

    fn scroll_tick(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.list.scroll_by(self.drag_scroll());
        cx.notify();
        if let Some(pointer) = self.drag.as_ref().map(|drag| drag.pointer) {
            self.drag_to(pointer, window, cx);
        }
    }

    pub(super) fn mouse_up(&mut self, alt: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        // The toolbar waits for the button to be let go.
        cx.notify();
        match drag.kind {
            DragKind::Text { link, .. } => {
                if let Some(target) = link {
                    match target {
                        Target::Page(link) => Self::follow(link, window.modifiers(), cx),
                        target => self.open_target(target, window, cx),
                    }
                } else if !drag.moved
                    && let Some(comment) = self.comment_at(drag.start)
                {
                    cx.emit(EditorEvent::OpenComment(comment));
                }
            }
            DragKind::Blocks { opens, row, acts } => {
                if drag.moved {
                } else if let Some(link) = opens {
                    Self::follow(link, window.modifiers(), cx);
                } else if acts && row < self.rows.len() {
                    self.click_block(row, window, cx);
                }
            }
            DragKind::Resize { .. } => self.finish_resizing(window, cx),
            DragKind::Line {
                table,
                line,
                from,
                target,
            } => {
                if !drag.moved {
                    self.open_line_menu(table, line, from, cx);
                } else if let Some((to, _)) = target {
                    self.edit(window, cx, |document, selection| {
                        let table = document.index_of(table)?;
                        document.move_line(table, line, from, to, selection)
                    });
                    self.reveal = false;
                }
            }
            DragKind::Handle { blocks, target } => {
                if drag.moved {
                    if let Some(target) = target {
                        self.drop_blocks(&blocks, target.place, alt, window, cx);
                    }
                } else {
                    self.choose_blocks(&blocks, cx);
                    self.open_actions(cx);
                }
            }
        }
    }
}
