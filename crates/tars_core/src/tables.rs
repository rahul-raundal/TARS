//! Changing simple tables.
//!
//! Every row of a table has the same number of cells, and a cell holds nothing
//! but text. So a table is a grid of blocks right after the table block.

use std::ops::RangeInclusive;

use crate::{
    Block, BlockId, BlockKind, Document, Edit, EditKind, Position, RichText, Selection, Span,
    Style, Table, TextKind, Tint,
    document::{Operation, Progress},
};

/// A cell's place in its table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub row: usize,
    pub column: usize,
}

/// Rows or columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Row,
    Column,
}

/// Some neighbouring cells of a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cells {
    pub rows: RangeInclusive<usize>,
    pub columns: RangeInclusive<usize>,
}

impl Cells {
    pub fn between(a: Place, b: Place) -> Self {
        Self {
            rows: a.row.min(b.row)..=a.row.max(b.row),
            columns: a.column.min(b.column)..=a.column.max(b.column),
        }
    }

    pub fn contains(&self, place: Place) -> bool {
        self.rows.contains(&place.row) && self.columns.contains(&place.column)
    }

    fn places(&self) -> impl Iterator<Item = Place> + use<> {
        let columns = self.columns.clone();
        self.rows
            .clone()
            .flat_map(move |row| columns.clone().map(move |column| Place { row, column }))
    }
}

/// Where a table is and how big it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableSize {
    /// The table's own block.
    pub block: usize,
    pub rows: usize,
    pub columns: usize,
}

impl TableSize {
    /// The block of a cell.
    pub const fn cell(&self, place: Place) -> usize {
        self.row(place.row) + 1 + place.column
    }

    pub const fn row(&self, row: usize) -> usize {
        self.block + 1 + row * (self.columns + 1)
    }

    /// Where a block of the table is. The row's own block counts as its first
    /// cell.
    const fn place(&self, block: usize) -> Place {
        let offset = block - self.block - 1;
        Place {
            row: offset / (self.columns + 1),
            column: (offset % (self.columns + 1)).saturating_sub(1),
        }
    }
}

pub(crate) fn new_table(rows: usize, columns: usize) -> Vec<Block> {
    let mut blocks = vec![Block::new(BlockKind::Table(Table::new(columns)))];
    for _ in 0..rows.max(1) {
        blocks.push(Block::new(BlockKind::Row).at_depth(1));
        blocks.extend((0..columns.max(1)).map(|_| Block::cell("").at_depth(2)));
    }
    blocks
}

/// A cell that was read from another app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCell {
    pub text: RichText,
    pub span: Span,
    pub tint: Option<Tint>,
}

impl From<RichText> for TableCell {
    fn from(text: RichText) -> Self {
        Self {
            text,
            span: Span::ONE,
            tint: None,
        }
    }
}

/// The most columns that a table from another app keeps.
const MOST_COLUMNS: usize = 200;

/// A table from another app, where cells that cover others leave those out.
/// Empty if there are no cells.
pub fn table_blocks(
    rows: Vec<Vec<TableCell>>,
    header_row: bool,
    header_column: bool,
) -> Vec<Block> {
    let count = rows.len();
    // Every place that a cell is at or covers.
    let mut grid: Vec<Vec<Option<TableCell>>> = vec![Vec::new(); count];
    for (row, cells) in rows.into_iter().enumerate() {
        let mut column = 0;
        for mut cell in cells {
            while matches!(grid[row].get(column), Some(Some(_))) {
                column += 1;
            }
            if column >= MOST_COLUMNS {
                break;
            }
            let span = Span {
                columns: cell.span.columns.clamp(1, MOST_COLUMNS - column),
                rows: cell.span.rows.clamp(1, count - row),
            };
            cell.span = span;
            for (below, line) in grid[row..row + span.rows].iter_mut().enumerate() {
                if line.len() < column + span.columns {
                    line.resize(column + span.columns, None);
                }
                for (across, place) in line[column..column + span.columns].iter_mut().enumerate() {
                    let is_first = below == 0 && across == 0;
                    *place = Some(if is_first {
                        cell.clone()
                    } else {
                        TableCell::from(RichText::default())
                    });
                }
            }
            column += span.columns;
        }
    }
    let columns = grid.iter().map(Vec::len).max().unwrap_or_default();
    if columns == 0 {
        return Vec::new();
    }
    let mut blocks = vec![Block::new(BlockKind::Table(Table {
        header_row,
        header_column,
        ..Table::new(columns)
    }))];
    for mut line in grid {
        line.resize(columns, None);
        blocks.push(Block::new(BlockKind::Row).at_depth(1));
        blocks.extend(line.into_iter().map(|cell| {
            let cell = cell.unwrap_or_else(|| RichText::default().into());
            let mut block = Block::text_block(TextKind::Cell(cell.span), cell.text).at_depth(2);
            block.tint = cell.tint;
            block
        }));
    }
    blocks
}

/// A table taken apart, for changing its shape.
struct Grid {
    head: Block,
    table: Table,
    rows: Vec<(Block, Vec<Block>)>,
}

const fn span_mut(cell: &mut Block) -> Option<&mut Span> {
    match &mut cell.kind {
        BlockKind::Text {
            kind: TextKind::Cell(span),
            ..
        } => Some(span),
        _ => None,
    }
}

impl Block {
    /// How many columns and rows a cell covers.
    pub const fn span(&self) -> Span {
        match &self.kind {
            BlockKind::Text {
                kind: TextKind::Cell(span),
                ..
            } => *span,
            _ => Span::ONE,
        }
    }
}

impl Grid {
    fn count(&self, line: Line) -> usize {
        match line {
            Line::Row => self.rows.len(),
            Line::Column => self.table.widths.len(),
        }
    }

    /// Every merged cell with where it starts along `line` and how far it goes.
    fn merged(&mut self, line: Line) -> impl Iterator<Item = (usize, &mut usize)> {
        self.rows
            .iter_mut()
            .enumerate()
            .flat_map(move |(row, (_, cells))| {
                cells
                    .iter_mut()
                    .enumerate()
                    .filter_map(move |(column, cell)| {
                        let span = span_mut(cell)?;
                        Some(match line {
                            Line::Row => (row, &mut span.rows),
                            Line::Column => (column, &mut span.columns),
                        })
                    })
            })
    }

    /// Whether a merged cell goes across the line before `at`.
    fn is_merged_across(&mut self, line: Line, at: usize) -> bool {
        self.merged(line)
            .any(|(start, length)| start < at && at < start + *length)
    }

    fn insert(&mut self, line: Line, at: usize) {
        for (start, length) in self.merged(line) {
            if start < at && at < start + *length {
                *length += 1;
            }
        }
        // A new line looks like the one before it.
        let like = at.saturating_sub(1);
        match line {
            Line::Row => {
                let cells = self.rows[like]
                    .1
                    .iter()
                    .map(|cell| Block {
                        tint: cell.tint,
                        ..Block::cell("")
                    })
                    .collect();
                self.rows.insert(at, (Block::new(BlockKind::Row), cells));
            }
            Line::Column => {
                self.table.widths.insert(at, Table::COLUMN_WIDTH);
                for (_, cells) in &mut self.rows {
                    let tint = cells[like].tint;
                    cells.insert(
                        at,
                        Block {
                            tint,
                            ..Block::cell("")
                        },
                    );
                }
            }
        }
    }

    fn remove(&mut self, line: Line, at: usize) {
        // A merged cell that starts here goes on in the next line.
        if at + 1 < self.count(line) {
            let next = |place: Place| match line {
                Line::Row => Place {
                    row: place.row + 1,
                    ..place
                },
                Line::Column => Place {
                    column: place.column + 1,
                    ..place
                },
            };
            let starts: Vec<Place> = match line {
                Line::Row => (0..self.count(Line::Column))
                    .map(|column| Place { row: at, column })
                    .collect(),
                Line::Column => (0..self.count(Line::Row))
                    .map(|row| Place { row, column: at })
                    .collect(),
            };
            for place in starts {
                let cell = self.rows[place.row].1[place.column].clone();
                let mut span = cell.span();
                let length = match line {
                    Line::Row => &mut span.rows,
                    Line::Column => &mut span.columns,
                };
                if *length > 1 {
                    *length -= 1;
                    let to = next(place);
                    let target = &mut self.rows[to.row].1[to.column];
                    target.kind = cell.kind;
                    target.tint = cell.tint;
                    if let Some(slot) = span_mut(target) {
                        *slot = span;
                    }
                }
            }
        }
        for (start, length) in self.merged(line) {
            if start < at && at < start + *length {
                *length -= 1;
            }
        }
        match line {
            Line::Row => {
                self.rows.remove(at);
            }
            Line::Column => {
                self.table.widths.remove(at);
                for (_, cells) in &mut self.rows {
                    cells.remove(at);
                }
            }
        }
    }

    fn move_line(&mut self, line: Line, from: usize, to: usize) {
        match line {
            Line::Row => {
                let row = self.rows.remove(from);
                self.rows.insert(to, row);
            }
            Line::Column => {
                let width = self.table.widths.remove(from);
                self.table.widths.insert(to, width);
                for (_, cells) in &mut self.rows {
                    let cell = cells.remove(from);
                    cells.insert(to, cell);
                }
            }
        }
    }

    fn duplicate(&mut self, line: Line, at: usize) {
        let copy = |block: &Block| Block {
            id: BlockId::new(),
            ..block.clone()
        };
        match line {
            Line::Row => {
                let (row, cells) = &self.rows[at];
                let new = (copy(row), cells.iter().map(copy).collect());
                self.rows.insert(at + 1, new);
            }
            Line::Column => {
                self.table.widths.insert(at + 1, self.table.widths[at]);
                for (_, cells) in &mut self.rows {
                    let new = copy(&cells[at]);
                    cells.insert(at + 1, new);
                }
            }
        }
    }

    fn into_blocks(self) -> Vec<Block> {
        let depth = self.head.depth;
        let mut out = vec![Block {
            kind: BlockKind::Table(self.table),
            ..self.head
        }];
        for (row, cells) in self.rows {
            out.push(row.at_depth(depth + 1));
            out.extend(cells.into_iter().map(|cell| cell.at_depth(depth + 2)));
        }
        out
    }
}

impl Document {
    /// The table that a block is, or is a part of.
    pub fn table_at(&self, block: usize) -> Option<TableSize> {
        let unit = self.unit(block);
        let BlockKind::Table(table) = &self.blocks().get(unit)?.kind else {
            return None;
        };
        let columns = table.widths.len();
        Some(TableSize {
            block: unit,
            rows: (self.subtree(unit).len() - 1) / (columns + 1),
            columns,
        })
    }

    pub fn table(&self, block: usize) -> Option<&Table> {
        match &self.blocks().get(block)?.kind {
            BlockKind::Table(table) => Some(table),
            _ => None,
        }
    }

    /// The table and place of a cell. `None` for any other block.
    pub fn cell_place(&self, block: usize) -> Option<(TableSize, Place)> {
        let is_cell = matches!(
            self.blocks().get(block)?.text_kind(),
            Some(TextKind::Cell(_))
        );
        let size = self.table_at(block).filter(|_| is_cell)?;
        Some((size, size.place(block)))
    }

    /// The merged cell that covers a place, or the cell at that place.
    pub fn covering(&self, size: TableSize, place: Place) -> Place {
        for row in (0..=place.row).rev() {
            for column in (0..=place.column).rev() {
                let span = self.blocks()[size.cell(Place { row, column })].span();
                if row + span.rows > place.row && column + span.columns > place.column {
                    let covers = Place { row, column };
                    if span != Span::ONE {
                        return covers;
                    }
                }
            }
        }
        place
    }

    /// Whether a cell is hidden under a merged one.
    pub fn is_covered(&self, block: usize) -> bool {
        self.cell_place(block)
            .is_some_and(|(size, place)| self.covering(size, place) != place)
    }

    /// The cell that Tab goes to. `None` after the last one or before the first.
    pub fn next_cell(&self, block: usize, back: bool) -> Option<usize> {
        let (size, place) = self.cell_place(block)?;
        let mut index = place.row * size.columns + place.column;
        loop {
            index = if back {
                index.checked_sub(1)?
            } else {
                index + 1
            };
            if index >= size.rows * size.columns {
                return None;
            }
            let place = Place {
                row: index / size.columns,
                column: index % size.columns,
            };
            if self.covering(size, place) == place {
                return Some(size.cell(place));
            }
        }
    }

    /// The cell above or below. `None` at the table's edge.
    pub fn cell_beyond(&self, block: usize, down: bool) -> Option<usize> {
        let (size, place) = self.cell_place(block)?;
        let row = if down {
            place.row + self.blocks()[block].span().rows
        } else {
            place.row.checked_sub(1)?
        };
        (row < size.rows).then(|| size.cell(self.covering(size, Place { row, ..place })))
    }

    fn grid(&self, size: TableSize) -> Option<Grid> {
        let head = self.blocks()[size.block].clone();
        let table = self.table(size.block)?.clone();
        let rows = (0..size.rows)
            .map(|row| {
                let start = size.row(row);
                let cells = &self.blocks()[start + 1..=start + size.columns];
                (self.blocks()[start].clone(), cells.to_vec())
            })
            .collect();
        Some(Grid { head, table, rows })
    }

    /// Changes a table's shape. The cursor goes to the cell that `change` says.
    fn change_grid(
        &mut self,
        block: usize,
        selection: Selection,
        change: impl FnOnce(&mut Grid) -> Option<Place>,
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let size = self.table_at(block)?;
        let mut grid = self.grid(size)?;
        let place = change(&mut grid)?;
        let after = TableSize {
            block: size.block,
            rows: grid.rows.len(),
            columns: grid.table.widths.len(),
        };
        let place = Place {
            row: place.row.min(after.rows - 1),
            column: place.column.min(after.columns - 1),
        };
        let mut progress = Progress::default();
        self.apply(
            &mut progress,
            Operation::Blocks {
                start: size.block,
                remove: size.rows * (size.columns + 1) + 1,
                insert: grid.into_blocks(),
            },
        );
        let cell = after.cell(self.covering(after, place));
        let cursor = Position::new(cell, self.len_of(cell));
        self.finish(
            progress,
            selection,
            Selection::cursor(cursor),
            EditKind::Other,
        )
    }

    fn cursor_place(&self, block: usize, selection: Selection) -> Place {
        self.cell_place(selection.head.block)
            .filter(|(size, _)| Some(*size) == self.table_at(block))
            .map_or(Place { row: 0, column: 0 }, |(_, place)| place)
    }

    /// Adds a row or column before `at`, or at the end.
    pub fn insert_line(
        &mut self,
        table: usize,
        line: Line,
        at: usize,
        selection: Selection,
    ) -> Option<Edit> {
        let cursor = self.cursor_place(table, selection);
        self.change_grid(table, selection, |grid| {
            grid.insert(line, at.min(grid.count(line)));
            Some(match line {
                Line::Row => Place { row: at, ..cursor },
                Line::Column => Place {
                    column: at,
                    ..cursor
                },
            })
        })
    }

    /// Removes a row or column. Removing the last one removes the table.
    pub fn remove_line(
        &mut self,
        table: usize,
        line: Line,
        at: usize,
        selection: Selection,
    ) -> Option<Edit> {
        let size = self.table_at(table)?;
        let count = match line {
            Line::Row => size.rows,
            Line::Column => size.columns,
        };
        if count == 1 {
            return self.delete_blocks(&[size.block], selection);
        }
        let cursor = self.cursor_place(table, selection);
        self.change_grid(table, selection, |grid| {
            (at < count).then(|| grid.remove(line, at))?;
            Some(cursor)
        })
    }

    /// Moves a row or column to where another one is. Merged cells can't be
    /// pulled apart, so then nothing happens.
    pub fn move_line(
        &mut self,
        table: usize,
        line: Line,
        from: usize,
        to: usize,
        selection: Selection,
    ) -> Option<Edit> {
        self.change_grid(table, selection, |grid| {
            let count = grid.count(line);
            let gap = if to > from { to + 1 } else { to };
            if from == to
                || from >= count
                || to >= count
                || [from, from + 1, gap]
                    .into_iter()
                    .any(|at| grid.is_merged_across(line, at))
            {
                return None;
            }
            grid.move_line(line, from, to);
            Some(match line {
                Line::Row => Place { row: to, column: 0 },
                Line::Column => Place { row: 0, column: to },
            })
        })
    }

    pub fn duplicate_line(
        &mut self,
        table: usize,
        line: Line,
        at: usize,
        selection: Selection,
    ) -> Option<Edit> {
        self.change_grid(table, selection, |grid| {
            if at >= grid.count(line)
                || grid.is_merged_across(line, at)
                || grid.is_merged_across(line, at + 1)
            {
                return None;
            }
            grid.duplicate(line, at);
            Some(match line {
                Line::Row => Place {
                    row: at + 1,
                    column: 0,
                },
                Line::Column => Place {
                    row: 0,
                    column: at + 1,
                },
            })
        })
    }

    /// Changes how the table looks, without its cells.
    pub fn change_table(
        &mut self,
        block: usize,
        selection: Selection,
        change: impl FnOnce(&mut Table),
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let size = self.table_at(block)?;
        let mut progress = Progress::default();
        self.change_block(&mut progress, size.block, |block| {
            if let BlockKind::Table(table) = &mut block.kind {
                let columns = table.widths.len();
                change(table);
                table.widths.resize(columns, Table::COLUMN_WIDTH);
                for width in &mut table.widths {
                    *width = (*width).clamp(Table::NARROWEST, Table::WIDEST);
                }
            }
        });
        self.finish(progress, selection, selection, EditKind::Other)
    }

    fn change_cells(
        &mut self,
        block: usize,
        cells: &Cells,
        selection: Selection,
        change: impl Fn(&mut Block),
    ) -> Option<Edit> {
        let size = self.table_at(block).filter(|_| self.is_editable())?;
        let mut progress = Progress::default();
        for place in cells.places() {
            if place.row < size.rows && place.column < size.columns {
                self.change_block(&mut progress, size.cell(place), &change);
            }
        }
        self.finish(progress, selection, selection, EditKind::Other)
    }

    /// Empties cells. They keep their colours.
    pub fn clear_cells(
        &mut self,
        block: usize,
        cells: &Cells,
        selection: Selection,
    ) -> Option<Edit> {
        self.change_cells(block, cells, selection, |cell| {
            if let Some(text) = cell.text_mut() {
                *text = "".into();
            }
        })
    }

    pub fn tint_cells(
        &mut self,
        block: usize,
        cells: &Cells,
        tint: Option<Tint>,
        selection: Selection,
    ) -> Option<Edit> {
        self.change_cells(block, cells, selection, |cell| cell.tint = tint)
    }

    /// Cells grown until they cut through no merged cell.
    pub fn whole_cells(&self, size: TableSize, cells: Cells) -> Cells {
        let mut cells = cells;
        loop {
            let mut grown = cells.clone();
            for place in cells.places() {
                let start = self.covering(size, place);
                let span = self.blocks()[size.cell(start)].span();
                let end = Place {
                    row: start.row + span.rows - 1,
                    column: start.column + span.columns - 1,
                };
                let (rows, columns) = (grown.rows, grown.columns);
                grown = Cells {
                    rows: *rows.start().min(&start.row)..=*rows.end().max(&end.row),
                    columns: *columns.start().min(&start.column)..=*columns.end().max(&end.column),
                };
            }
            if grown == cells {
                return cells;
            }
            cells = grown;
        }
    }

    /// Joins cells into the top left one, which gets the text of all of them.
    pub fn merge_cells(
        &mut self,
        block: usize,
        cells: Cells,
        selection: Selection,
    ) -> Option<Edit> {
        let size = self.table_at(block)?;
        let cells = self.whole_cells(size, cells);
        let first = Place {
            row: *cells.rows.start(),
            column: *cells.columns.start(),
        };
        let span = Span {
            columns: cells.columns.clone().count(),
            rows: cells.rows.clone().count(),
        };
        if span == Span::ONE
            || *cells.rows.end() >= size.rows
            || *cells.columns.end() >= size.columns
        {
            return None;
        }
        self.change_grid(block, selection, |grid| {
            let mut joined = RichText::default();
            for place in cells.places() {
                let cell = &mut grid.rows[place.row].1[place.column];
                if let Some(text) = cell.text_mut() {
                    let text = std::mem::take(text);
                    if !text.as_str().is_empty() && !joined.as_str().is_empty() {
                        joined.push("\n", &Style::default());
                    }
                    joined.append(&text);
                }
                if let Some(slot) = span_mut(cell) {
                    *slot = if place == first { span } else { Span::ONE };
                }
            }
            if let Some(text) = grid.rows[first.row].1[first.column].text_mut() {
                *text = joined;
            }
            Some(first)
        })
    }

    /// Splits a merged cell. Its text stays in the first of the cells.
    pub fn unmerge_cell(&mut self, cell: usize, selection: Selection) -> Option<Edit> {
        let (_, place) = self.cell_place(cell)?;
        if self.blocks()[cell].span() == Span::ONE {
            return None;
        }
        self.change_grid(cell, selection, |grid| {
            *span_mut(&mut grid.rows[place.row].1[place.column])? = Span::ONE;
            Some(place)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NewBlock, plain_text};

    /// A table with the cells `a1 b1 c1`, `a2 b2 c2` and so on, then a line.
    fn table(rows: usize, columns: usize) -> Document {
        let mut blocks = new_table(rows, columns);
        for row in 0..rows {
            for column in 0..columns {
                let name = format!("{}{}", char::from(b'a' + column as u8), row + 1);
                let cell = 1 + row * (columns + 1) + 1 + column;
                *blocks[cell].text_mut().unwrap() = name.as_str().into();
            }
        }
        blocks.push(Block::paragraph("end"));
        Document::new(blocks)
    }

    fn rows(document: &Document) -> Vec<String> {
        let size = document.table_at(0).unwrap();
        (0..size.rows)
            .map(|row| {
                let start = size.row(row);
                plain_text(&document.blocks()[start..=start + size.columns]).replace('\n', " ")
            })
            .collect()
    }

    fn cells(from: (usize, usize), to: (usize, usize)) -> Cells {
        let place = |(row, column)| Place { row, column };
        Cells::between(place(from), place(to))
    }

    const NOWHERE: Selection = Selection::cursor(Position::new(0, 0));

    #[test]
    fn rows_and_columns_can_be_added_removed_moved_and_copied() {
        let mut document = table(2, 2);
        let before = document.blocks().to_vec();
        document.insert_line(0, Line::Row, 1, NOWHERE).unwrap();
        document.insert_line(0, Line::Column, 2, NOWHERE).unwrap();
        assert_eq!(rows(&document), ["a1 b1 ", "  ", "a2 b2 "]);
        document.move_line(0, Line::Row, 2, 0, NOWHERE).unwrap();
        document.move_line(0, Line::Column, 0, 1, NOWHERE).unwrap();
        assert_eq!(rows(&document), ["b2 a2 ", "b1 a1 ", "  "]);
        document.remove_line(0, Line::Column, 2, NOWHERE).unwrap();
        document.remove_line(0, Line::Row, 2, NOWHERE).unwrap();
        document
            .duplicate_line(0, Line::Column, 0, NOWHERE)
            .unwrap();
        assert_eq!(rows(&document), ["b2 b2 a2", "b1 b1 a1"]);
        while document.undo().is_some() {}
        assert_eq!(document.blocks(), before);
    }

    #[test]
    fn merging_joins_the_text_and_hides_the_other_cells() {
        let mut document = table(3, 3);
        let size = document.table_at(0).unwrap();
        document
            .merge_cells(0, cells((0, 0), (1, 1)), NOWHERE)
            .unwrap();
        assert_eq!(rows(&document), ["a1 b1 a2 b2  c1", "  c2", "a3 b3 c3"]);
        assert!(document.is_covered(size.cell(Place { row: 1, column: 1 })));
        assert!(!document.is_covered(size.cell(Place { row: 0, column: 0 })));
        // Tab skips the hidden cells.
        let first = size.cell(Place { row: 0, column: 0 });
        let next = document.next_cell(first, false).unwrap();
        assert_eq!(document.text(next).unwrap().as_str(), "c1");
        // A selection that touches a merged cell takes all of it.
        assert_eq!(
            document.whole_cells(size, cells((1, 1), (2, 1))),
            cells((0, 0), (2, 1))
        );
        // Rows and columns can't be pulled out of it.
        assert!(document.move_line(0, Line::Row, 0, 2, NOWHERE).is_none());
        document.unmerge_cell(first, NOWHERE).unwrap();
        assert!(!document.is_covered(size.cell(Place { row: 1, column: 1 })));
    }

    #[test]
    fn a_merged_cell_grows_and_shrinks_with_its_rows() {
        let mut document = table(3, 2);
        document
            .merge_cells(0, cells((0, 0), (1, 0)), NOWHERE)
            .unwrap();
        document.insert_line(0, Line::Row, 1, NOWHERE).unwrap();
        let span = |document: &Document, row| {
            let size = document.table_at(0).unwrap();
            document.blocks()[size.cell(Place { row, column: 0 })].span()
        };
        assert_eq!(
            span(&document, 0),
            Span {
                columns: 1,
                rows: 3
            }
        );
        // Its first row goes, but its text stays.
        document.remove_line(0, Line::Row, 0, NOWHERE).unwrap();
        assert_eq!(
            span(&document, 0),
            Span {
                columns: 1,
                rows: 2
            }
        );
        assert_eq!(rows(&document)[0], "a1 a2 ");
    }

    #[test]
    fn deleting_text_across_cells_keeps_the_table() {
        let mut document = table(2, 2);
        let size = document.table_at(0).unwrap();
        let from = Position::new(size.cell(Place { row: 0, column: 0 }), 1);
        let to = Position::new(size.cell(Place { row: 1, column: 0 }), 1);
        document
            .replace(&(from..to), Vec::new(), NOWHERE, EditKind::Deleting)
            .unwrap();
        assert_eq!(rows(&document), ["a ", "2 b2"]);
        // From inside the table to the line below it.
        let end = Position::new(document.blocks().len() - 1, 1);
        document
            .replace(&(from..end), Vec::new(), NOWHERE, EditKind::Deleting)
            .unwrap();
        assert_eq!(rows(&document), ["a ", " "]);
        assert_eq!(
            document.blocks().last().unwrap().text().unwrap().as_str(),
            "nd"
        );
    }

    #[test]
    fn a_new_table_leaves_a_line_below_and_starts_in_its_first_cell() {
        let mut document = Document::new(vec![Block::paragraph("/table")]);
        let typed = Position::new(0, 0)..Position::new(0, 6);
        let edit = document
            .insert_new(&typed, NewBlock::table(), NOWHERE)
            .unwrap();
        assert_eq!(edit.selection.head, Position::new(2, 0));
        assert_eq!(rows(&document), [" ", " ", " "]);
        assert_eq!(document.blocks().last(), document.blocks().get(10));
        // Enter adds a line inside a cell.
        document.split(edit.selection).unwrap();
        assert_eq!(document.text(2).unwrap().as_str(), "\n");
        // Lines pasted into a cell stay in it.
        let at = Position::new(2, 0);
        document
            .replace(
                &(at..at),
                vec!["1".into(), "2".into()],
                NOWHERE,
                EditKind::Other,
            )
            .unwrap();
        assert_eq!(document.text(2).unwrap().as_str(), "1\n2\n");
    }
}
