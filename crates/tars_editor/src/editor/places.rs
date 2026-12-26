//! Where blocks are on the page.
//!
//! Most rows are below each other. Columns and tables put rows side by side, so
//! one with everything inside it is a single item of the page's list. A frame is
//! the page or the column that a row is in.

use gpui::{Bounds, Pixels, Point, Window, px};
use tars_core::{Block, BlockKind, Place, Table, TableSize, TextKind};

use super::Editor;

/// How far inside a block goes, compared with the text size.
const STEP: f32 = 1.6;
/// Room for the line beside a quote, compared with the text size.
const QUOTE_STEP: f32 = 1.;
/// Space between a callout's edge and its content, compared with the text size.
pub(super) const CALLOUT_PADDING: f32 = 0.7;
/// Space around code, compared with the text size.
pub(super) const CODE_PADDING: f32 = 1.2;
/// Room for a language and buttons above code, compared with the text size.
pub(super) const CODE_HEADER: f32 = 1.4;
/// Room between two columns, which also holds the buttons for a block.
pub(super) const COLUMN_GAP: Pixels = px(46.);
/// Space inside a cell of a table.
pub(super) const CELL_PADDING: Point<Pixels> = Point {
    x: px(9.),
    y: px(6.),
};

/// Where a block is in its frame.
#[derive(Debug, Clone, Copy)]
pub(super) struct Insets {
    /// From the frame's left edge to the block.
    pub left: Pixels,
    /// Room for a bullet, checkbox or the like.
    pub marker: Pixels,
    /// From the text to the frame's right edge.
    pub right: Pixels,
}

/// The first row of each item in the page's list.
pub(super) fn items(blocks: &[Block], rows: &[tars_core::Row]) -> Vec<usize> {
    let mut items = Vec::with_capacity(rows.len());
    let mut row = 0;
    while let Some(first) = rows.get(row) {
        items.push(row);
        row += 1;
        if holds_side_by_side(&blocks[first.block].kind) {
            while rows.get(row).is_some_and(|row| row.depth > first.depth) {
                row += 1;
            }
        }
    }
    items
}

const fn holds_side_by_side(kind: &BlockKind) -> bool {
    matches!(kind, BlockKind::Columns | BlockKind::Table(_))
}

impl Editor {
    pub(super) fn em(&self) -> Pixels {
        self.sizes
            .as_ref()
            .map_or(px(16.), |sizes| sizes.text.font_size)
    }

    pub(super) fn indent_width(&self) -> Pixels {
        self.em() * STEP
    }

    pub(super) fn margin(&self, window: &Window) -> Pixels {
        self.style.margin.to_pixels(window.rem_size())
    }

    pub(super) fn block_of(&self, row: usize) -> &Block {
        &self.document.blocks()[self.rows[row].block]
    }

    pub(super) fn kind_of(&self, row: usize) -> Option<&TextKind> {
        self.block_of(row).text_kind()
    }

    pub(super) fn is_callout(&self, row: usize) -> bool {
        matches!(self.kind_of(row), Some(TextKind::Callout { .. }))
    }

    /// The item of the page's list that shows a row.
    pub(super) fn item_of(&self, row: usize) -> usize {
        self.items
            .partition_point(|first| *first <= row)
            .saturating_sub(1)
    }

    /// The row after a row and everything drawn as a part of it.
    pub(super) fn row_after(&self, row: usize) -> usize {
        if !holds_side_by_side(&self.block_of(row).kind) {
            return row + 1;
        }
        let depth = self.rows[row].depth;
        self.rows[row + 1..]
            .iter()
            .position(|row| row.depth <= depth)
            .map_or(self.rows.len(), |inside| row + 1 + inside)
    }

    /// The column that a row is in. `None` for the page itself.
    pub(super) fn frame_of(&self, row: usize) -> Option<usize> {
        std::iter::successors(self.rows[row].parent, |row| self.rows[*row].parent)
            .find(|row| matches!(self.block_of(*row).kind, BlockKind::Column { .. }))
    }

    /// The rows of a frame that are below each other.
    pub(super) fn rows_in(&self, frame: Option<usize>) -> impl Iterator<Item = usize> {
        let (first, depth) = frame.map_or((0, None), |row| (row + 1, Some(self.rows[row].depth)));
        std::iter::successors(Some(first), |row| {
            (*row < self.rows.len()).then(|| self.row_after(*row))
        })
        .take_while(move |row| {
            self.rows
                .get(*row)
                .is_some_and(|row| depth.is_none_or(|depth| row.depth > depth))
        })
    }

    /// The rows directly inside a row.
    pub(super) fn children_of(&self, row: usize) -> impl Iterator<Item = usize> {
        let depth = self.rows[row].depth;
        self.rows[row + 1..]
            .iter()
            .enumerate()
            .take_while(move |(_, row)| row.depth > depth)
            .filter(move |(_, inside)| inside.parent == Some(row))
            .map(move |(index, _)| row + 1 + index)
    }

    fn marker_width(&self, row: usize) -> Pixels {
        match self.kind_of(row) {
            None | Some(TextKind::Paragraph | TextKind::Heading(_) | TextKind::Caption) => px(0.),
            Some(
                TextKind::Bullet
                | TextKind::Number
                | TextKind::ToDo { .. }
                | TextKind::Toggle { .. }
                | TextKind::ToggleHeading { .. },
            ) => self.indent_width(),
            Some(TextKind::Quote) => self.em() * QUOTE_STEP,
            Some(TextKind::Callout { .. }) => self.indent_width() + self.em() * CALLOUT_PADDING,
            Some(TextKind::Code { .. }) => self.em() * CODE_PADDING,
            Some(TextKind::Cell(_)) => CELL_PADDING.x,
        }
    }

    /// How much further right the blocks inside this one start.
    fn child_step(&self, row: usize) -> Pixels {
        match &self.block_of(row).kind {
            // Only a caption is inside these, and it starts where they do.
            BlockKind::Media(_)
            | BlockKind::Embed(_)
            | BlockKind::Text {
                kind: TextKind::Code { .. },
                ..
            }
            | BlockKind::Synced { .. }
            | BlockKind::Columns
            | BlockKind::Column { .. }
            | BlockKind::Table(_)
            | BlockKind::Row => px(0.),
            BlockKind::Text { .. }
            | BlockKind::Divider
            | BlockKind::Page { .. }
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Bookmark(_)
            | BlockKind::Equation(_)
            | BlockKind::Button(_)
            | BlockKind::Unknown { .. } => match self.marker_width(row) {
                Pixels::ZERO => self.indent_width(),
                width => width,
            },
        }
    }

    /// The row and every row of its frame that it is inside, outermost first.
    pub(super) fn chain(&self, row: usize) -> Vec<usize> {
        let mut chain: Vec<_> = std::iter::successors(Some(row), |row| self.rows[*row].parent)
            .take_while(|row| !matches!(self.block_of(*row).kind, BlockKind::Column { .. }))
            .collect();
        chain.reverse();
        chain
    }

    pub(super) fn insets(&self, row: usize) -> Insets {
        let mut left = px(0.);
        let mut right = px(0.);
        for around in self.chain(row) {
            if around != row {
                left += self.child_step(around);
            }
            if self.is_callout(around) {
                right += self.em() * CALLOUT_PADDING;
            }
        }
        if matches!(self.kind_of(row), Some(TextKind::Code { .. })) {
            right += self.em() * CODE_PADDING;
        }
        Insets {
            left,
            marker: self.marker_width(row),
            right,
        }
    }

    /// Where each depth starts in its frame, for a block under `above`.
    pub(super) fn lefts_below(&self, above: Option<usize>) -> Vec<Pixels> {
        let mut lefts = vec![px(0.)];
        for around in above.map(|row| self.chain(row)).unwrap_or_default() {
            let left = lefts.last().copied().unwrap_or_default();
            lefts.push(left + self.child_step(around));
        }
        lefts
    }

    // Widths and left edges

    /// The width of the page's column of text, with its margins.
    pub(super) fn page_width(&self, window: &Window) -> Pixels {
        let page = self.viewport.size.width;
        self.style
            .column_width()
            .map_or(page, |width| width.to_pixels(window.rem_size()).min(page))
    }

    /// The columns of a row, and how wide each one is.
    pub(super) fn column_widths(&self, columns: usize, window: &Window) -> Vec<(usize, Pixels)> {
        let rows: Vec<_> = self.children_of(columns).collect();
        let shares: Vec<_> = rows
            .iter()
            .map(|row| match self.block_of(*row).kind {
                BlockKind::Column { share } => share.max(1) as f32,
                _ => 1.,
            })
            .collect();
        let shares = self
            .resized_shares(self.rows[columns].id)
            .filter(|resized| resized.len() == shares.len())
            .map_or(shares, |resized| {
                resized.iter().map(|share| *share as f32).collect()
            });
        let total: f32 = shares.iter().sum();
        let gaps = COLUMN_GAP * rows.len().saturating_sub(1) as f32;
        let room = (self.block_width(columns, window) - gaps).max(px(1.));
        rows.into_iter()
            .zip(shares)
            .map(|(row, share)| (row, (room * (share / total)).floor()))
            .collect()
    }

    fn frame_width(&self, frame: Option<usize>, window: &Window) -> Pixels {
        let width = match frame {
            None => self.page_width(window) - self.margin(window) * 2.,
            Some(column) => self.rows[column]
                .parent
                .and_then(|columns| {
                    self.column_widths(columns, window)
                        .into_iter()
                        .find(|(row, _)| *row == column)
                })
                .map_or(px(0.), |(_, width)| width),
        };
        width.max(px(1.))
    }

    /// The room for a row's block, with its marker.
    pub(super) fn block_width(&self, row: usize, window: &Window) -> Pixels {
        let insets = self.insets(row);
        (self.frame_width(self.frame_of(row), window) - insets.left - insets.right).max(px(1.))
    }

    /// The width of each column of a table.
    pub(super) fn table_widths(&self, row: usize, window: &Window) -> Vec<Pixels> {
        let BlockKind::Table(table) = &self.block_of(row).kind else {
            return Vec::new();
        };
        self.widths_of(table, row, window)
    }

    fn widths_of(&self, table: &Table, row: usize, window: &Window) -> Vec<Pixels> {
        let widths = self
            .resized_table(self.rows[row].id)
            .unwrap_or(&table.widths);
        let scale = if table.fit_width {
            let total: u32 = widths.iter().sum();
            self.block_width(row, window) / px(total.max(1) as f32)
        } else {
            self.em() / px(16.)
        };
        widths
            .iter()
            .map(|width| (px(*width as f32) * scale).round())
            .collect()
    }

    /// The row of a table that a cell's row is in, and the cell's place.
    pub(super) fn cell_at(&self, row: usize) -> Option<(usize, TableSize, Place)> {
        let (size, place) = self.document.cell_place(self.rows[row].block)?;
        Some((self.row_of(size.block)?, size, place))
    }

    /// The width of a row's text.
    pub(super) fn content_width(&self, row: usize, window: &Window) -> Pixels {
        if let Some((table, _, place)) = self.cell_at(row) {
            let span = self.block_of(row).span();
            let width = self
                .table_widths(table, window)
                .iter()
                .skip(place.column)
                .take(span.columns)
                .fold(px(0.), |all, width| all + *width);
            return (width - CELL_PADDING.x * 2.).max(px(1.));
        }
        let width = match self.kind_of(row) {
            Some(TextKind::Caption) => self.caption_place(row, window).1,
            _ => self.block_width(row, window) - self.marker_width(row),
        };
        width.max(px(1.))
    }

    fn frame_left(&self, frame: Option<usize>, window: &Window) -> Pixels {
        match frame {
            None => {
                let around = (self.viewport.size.width - self.page_width(window)) / 2.;
                self.viewport.left() + around + self.margin(window)
            }
            Some(column) => {
                let Some(columns) = self.rows[column].parent else {
                    return px(0.);
                };
                let before = self
                    .column_widths(columns, window)
                    .into_iter()
                    .take_while(|(row, _)| *row != column)
                    .fold(px(0.), |all, (_, width)| all + width + COLUMN_GAP);
                self.block_left(columns, window) + before
            }
        }
    }

    /// The left edge of a row's block in the window.
    pub(super) fn block_left(&self, row: usize, window: &Window) -> Pixels {
        self.frame_left(self.frame_of(row), window) + self.insets(row).left
    }

    /// The left edge of a row's text in the window.
    pub(super) fn text_left(&self, row: usize, window: &Window) -> Pixels {
        if let Some((table, _, place)) = self.cell_at(row) {
            let before = self
                .table_widths(table, window)
                .iter()
                .take(place.column)
                .fold(px(0.), |all, width| all + *width);
            return self.block_left(table, window) + before + CELL_PADDING.x;
        }
        let inset = match self.kind_of(row) {
            Some(TextKind::Caption) => self.caption_place(row, window).0,
            _ => self.marker_width(row),
        };
        self.block_left(row, window) + inset
    }

    /// Whether a point is left or right of a row's block.
    pub(super) fn is_beside(&self, row: usize, x: Pixels, window: &Window) -> bool {
        let left = self.block_left(row, window);
        x < left || x > left + self.block_width(row, window) + self.insets(row).right
    }

    // Finding rows

    /// The row at a point in the window, or the nearest one that is drawn.
    pub(super) fn row_at(&self, point: Point<Pixels>) -> Option<usize> {
        let drawn = self.painted_rows.keys().copied();
        let mut row = nearest_below(
            drawn
                .filter(|row| self.frame_of(*row).is_none() && !self.is_drawn_by_another(*row))
                .filter_map(|row| Some((row, *self.painted_rows.get(&row)?))),
            point.y,
        )?;
        loop {
            let inside = match self.block_of(row).kind {
                BlockKind::Columns => {
                    let column = self.children_of(row).min_by(|a, b| {
                        let far = |row| {
                            self.painted_rows
                                .get(row)
                                .map_or(px(f32::MAX), |bounds| distance(bounds, point.x))
                        };
                        f32::from(far(a)).total_cmp(&f32::from(far(b)))
                    })?;
                    nearest_below(
                        self.rows_in(Some(column))
                            .filter_map(|row| Some((row, *self.painted_rows.get(&row)?))),
                        point.y,
                    )
                }
                BlockKind::Table(_) => return self.cell_near(row, point).or(Some(row)),
                _ => None,
            };
            match inside {
                Some(inside) => row = inside,
                None => return Some(row),
            }
        }
    }

    /// Whether a row is part of a table or of columns.
    fn is_drawn_by_another(&self, row: usize) -> bool {
        self.block_of(row).is_part() && self.kind_of(row) != Some(&TextKind::Caption)
    }

    /// The row whose handle moves a row: the table for a cell.
    pub(super) fn unit_row(&self, row: usize) -> usize {
        self.cell_at(row).map_or(row, |(table, ..)| table)
    }

    /// The cell of a table nearest to a point.
    pub(super) fn cell_near(&self, table: usize, point: Point<Pixels>) -> Option<usize> {
        let far = |bounds: &Bounds<Pixels>| {
            let y = (bounds.top() - point.y).max(point.y - bounds.bottom());
            f32::from(distance(bounds, point.x)) + f32::from(y.max(px(0.)))
        };
        self.painted_rows
            .range(table + 1..self.row_after(table))
            .filter(|(row, _)| matches!(self.kind_of(**row), Some(TextKind::Cell(_))))
            .min_by(|(_, a), (_, b)| far(a).total_cmp(&far(b)))
            .map(|(row, _)| *row)
    }

    /// The nearest block with text above or below a block, near `x` in the
    /// window. It goes over columns and tables as they are drawn.
    pub(super) fn text_beyond(
        &self,
        block: usize,
        down: bool,
        x: Pixels,
        window: &Window,
    ) -> Option<usize> {
        if let Some(cell) = self.document.cell_beyond(block, down) {
            return Some(cell);
        }
        let row = self.row_of(block)?;
        let mut at = self.cell_at(row).map_or(row, |(table, ..)| table);
        loop {
            let frame = self.frame_of(at);
            let next = if down {
                self.rows_in(frame).find(|row| *row > at)
            } else {
                self.rows_in(frame).take_while(|row| *row < at).last()
            };
            match next {
                Some(next) => {
                    if let Some(row) = self.enter(next, down, x, window) {
                        return Some(self.rows[row].block);
                    }
                    at = next;
                }
                // Past the end of a column is what is below all the columns.
                None => at = self.rows[frame?].parent?,
            }
        }
    }

    /// The first or last row with text in a row, near `x`.
    fn enter(&self, row: usize, first: bool, x: Pixels, window: &Window) -> Option<usize> {
        match &self.block_of(row).kind {
            BlockKind::Text { .. } => self.is_text_shown(row).then_some(row),
            BlockKind::Columns => {
                let widths = self.column_widths(row, window);
                let last = widths.last().map(|(row, _)| *row);
                let mut right = self.block_left(row, window) - COLUMN_GAP / 2.;
                let column = widths
                    .into_iter()
                    .find(|(_, width)| {
                        right += *width + COLUMN_GAP;
                        x < right
                    })
                    .map(|(row, _)| row)
                    .or(last)?;
                let mut rows: Vec<_> = self.rows_in(Some(column)).collect();
                if !first {
                    rows.reverse();
                }
                rows.into_iter()
                    .find_map(|row| self.enter(row, first, x, window))
            }
            BlockKind::Table(_) => {
                let size = self.document.table_at(self.rows[row].block)?;
                let mut right = self.block_left(row, window);
                let column = self
                    .table_widths(row, window)
                    .iter()
                    .position(|width| {
                        right += *width;
                        x < right
                    })
                    .unwrap_or(size.columns - 1);
                let line = if first { 0 } else { size.rows - 1 };
                let place = Place { row: line, column };
                self.row_of(size.cell(self.document.covering(size, place)))
            }
            BlockKind::Column { .. }
            | BlockKind::Row
            | BlockKind::Divider
            | BlockKind::Page { .. }
            | BlockKind::Synced { .. }
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Media(_)
            | BlockKind::Bookmark(_)
            | BlockKind::Embed(_)
            | BlockKind::Equation(_)
            | BlockKind::Button(_)
            | BlockKind::Unknown { .. } => None,
        }
    }

    /// A diagram that only shows its picture has text that nobody sees.
    pub(super) fn is_text_shown(&self, row: usize) -> bool {
        self.kind_of(row).is_some_and(|kind| {
            !kind.is_diagram()
                || !matches!(
                    kind,
                    TextKind::Code {
                        view: tars_core::CodeView::Preview,
                        ..
                    }
                )
        })
    }
}

fn distance(bounds: &Bounds<Pixels>, x: Pixels) -> Pixels {
    (bounds.left() - x).max(x - bounds.right()).max(px(0.))
}

/// The first row that ends below `y`, or the last one.
fn nearest_below(rows: impl Iterator<Item = (usize, Bounds<Pixels>)>, y: Pixels) -> Option<usize> {
    let mut last = None;
    for (row, bounds) in rows {
        // Something without a height can't be meant.
        if bounds.size.height > px(0.) {
            last = Some(row);
            if y < bounds.bottom() {
                break;
            }
        }
    }
    last
}
