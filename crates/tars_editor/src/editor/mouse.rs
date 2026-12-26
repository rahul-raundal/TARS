//! Selecting with the mouse, and dragging blocks to another place.

use std::{ops::Range, time::Duration};

use gpui::{
    Bounds, Context, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Task, Window,
    point, px, size,
};
use tars_core::{PageLink, Position, Selection};

use super::{Editor, EditorEvent, pages::Target};
use crate::movement;

/// How often the page moves while the pointer is held past its edge.
const SCROLL_TICK: Duration = Duration::from_millis(16);
/// How far the pointer moves before a press becomes a drag.
const DRAG_DISTANCE: Pixels = px(4.);
/// Holding a block this close to the edge scrolls the page.
const EDGE: Pixels = px(24.);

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
    },
    /// Moving blocks by their handle.
    Handle {
        blocks: Vec<usize>,
        target: Option<DropTarget>,
    },
}

/// Where dragged blocks go if they are let go now.
#[derive(Debug, Clone, PartialEq)]
struct DropTarget {
    gap: usize,
    depth: usize,
    line: Bounds<Pixels>,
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

    /// The row at a height in the window, or the nearest one.
    fn row_at(&self, y: Pixels) -> Option<usize> {
        self.painted_rows
            .iter()
            .find(|(_, bounds)| y < bounds.bottom())
            .or_else(|| self.painted_rows.last_key_value())
            .map(|(row, _)| *row)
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
        let Some(row) = self.row_at(event.position.y) else {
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
        if self.document.text(block).is_none() {
            if below && self.can_edit() {
                // The empty space under a divider at the end of the page.
                return self.edit(window, cx, |document, selection| {
                    document.insert_beside(block, false, selection)
                });
            }
            let opens = self
                .page_of(block)
                .filter(|_| !shift && !below && !self.is_beside(row, event.position.x, window));
            if opens.is_none() {
                self.choose_range(row, row, cx);
            }
            return self.start_drag(DragKind::Blocks { row, opens }, event.position);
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
            DragKind::Blocks { row, opens: None }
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
                cx.notify();
            }
            return;
        }
        let inside = self.viewport.contains(&event.position);
        let on_link = inside && self.target_at(event.position).is_some();
        let hovered = (inside && self.can_edit())
            .then(|| {
                self.painted_rows
                    .iter()
                    .find(|(_, bounds)| bounds.top() <= event.position.y)
                    .and_then(|_| self.row_at(event.position.y))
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
                if moved && let Some(to) = self.row_at(pointer.y) {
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
        let row = self.row_at(pointer.y)?;
        let bounds = self.painted_rows.get(&row)?;
        let after = pointer.y > bounds.center().y;
        let gap_row = row + usize::from(after);
        let gap = self
            .rows
            .get(gap_row)
            .map_or(self.document.blocks().len(), |row| row.block);
        let moving = self.document.whole_blocks(blocks);
        if moving
            .iter()
            .any(|range| range.start < gap && gap < range.end)
        {
            return None;
        }
        let above = (0..gap_row).rev().find(|row| {
            !moving
                .iter()
                .any(|range| range.contains(&self.rows[*row].block))
        });
        let lefts = self.lefts_below(above);
        let depths = self.document.depths_at(gap, &moving);
        let column = bounds.left() + self.margin(window);
        let half_step = self.indent_width() / 2.;
        let depth = depths
            .clone()
            .rev()
            .find(|depth| {
                lefts
                    .get(*depth)
                    .is_some_and(|left| column + *left - half_step <= pointer.x)
            })
            .unwrap_or(*depths.start());
        let left = column + lefts.get(depth).copied().unwrap_or_default();
        let right = bounds.right() - self.margin(window);
        let y = if after { bounds.bottom() } else { bounds.top() };
        Some(DropTarget {
            gap,
            depth,
            line: Bounds::new(
                point(left, y - px(1.5)),
                size((right - left).max(px(0.)), px(3.)),
            ),
        })
    }

    /// Where to draw the line that shows where blocks will go.
    pub(super) fn guide_line(&self) -> Option<Bounds<Pixels>> {
        match &self.drag.as_ref()?.kind {
            DragKind::Handle { target, .. } => Some(target.as_ref()?.line),
            DragKind::Text { .. } | DragKind::Blocks { .. } => None,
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
            DragKind::Text { .. } | DragKind::Blocks { .. } => false,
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
                    self.open_target(target, window, cx);
                }
            }
            DragKind::Blocks { opens, .. } => {
                if let Some(link) = opens.filter(|_| !drag.moved) {
                    cx.emit(EditorEvent::OpenPage(link));
                }
            }
            DragKind::Handle { blocks, target } => {
                if drag.moved {
                    if let Some(target) = target {
                        self.drop_blocks(&blocks, target.gap, target.depth, alt, window, cx);
                    }
                } else {
                    self.choose_blocks(&blocks, cx);
                    self.open_actions(cx);
                }
            }
        }
    }
}
