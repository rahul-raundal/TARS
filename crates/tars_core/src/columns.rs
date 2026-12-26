//! Blocks side by side.

use crate::{
    Block, BlockKind, Document, Edit, EditKind, Selection,
    document::{Operation, Progress},
    structure::SHARE,
};

/// The narrowest a column can get, compared with [`SHARE`].
const LEAST_SHARE: u32 = 100;

impl Document {
    /// The column that a block is in, if it is in one.
    pub fn column_around(&self, block: usize) -> Option<usize> {
        self.ancestors(block)
            .find(|around| self.blocks()[*around].is_frame())
            .filter(|around| matches!(self.blocks()[*around].kind, BlockKind::Column { .. }))
    }

    /// The columns of a columns block, each with its share of the width.
    pub fn columns(&self, block: usize) -> Vec<(usize, u32)> {
        let mut columns = Vec::new();
        let end = self.subtree(block).end;
        let mut index = block + 1;
        while index < end {
            if let BlockKind::Column { share } = self.blocks()[index].kind {
                columns.push((index, share));
            }
            index = self.subtree(index).end;
        }
        columns
    }

    /// Moves blocks to the left or right of another one, in a column of their
    /// own.
    pub fn move_beside(
        &mut self,
        blocks: &[usize],
        target: usize,
        right: bool,
        selection: Selection,
    ) -> Option<Edit> {
        if !self.is_editable() || target >= self.blocks().len() {
            return None;
        }
        let whole = self.whole_blocks(blocks);
        let target = self.unit(target);
        if whole.is_empty() || whole.iter().any(|range| range.contains(&target)) {
            return None;
        }
        let around = if matches!(self.blocks()[target].kind, BlockKind::Columns) {
            let columns = self.columns(target);
            if right {
                columns.last().map(|(column, _)| *column)
            } else {
                columns.first().map(|(column, _)| *column)
            }
        } else {
            self.column_around(target)
        };
        // An existing column gets a neighbour. Any other block goes into
        // columns together with the new one.
        let beside = self.subtree(around.unwrap_or(target));
        let top = self.blocks()[beside.start].depth;
        let (column_depth, share) = if let Some(column) = around {
            let columns = self.columns(self.parent(column)?);
            let total: u32 = columns.iter().map(|(_, share)| share).sum();
            let count = u32::try_from(columns.len()).unwrap_or(u32::MAX).max(1);
            (top, (total / count).max(LEAST_SHARE))
        } else {
            (top + 1, SHARE)
        };
        let new_column = |share| Block::new(BlockKind::Column { share }).at_depth(column_depth);

        let mut added = vec![new_column(share)];
        for range in &whole {
            let depth = self.blocks()[range.start].depth;
            added.extend(self.blocks()[range.clone()].iter().map(|block| {
                block
                    .clone()
                    .at_depth(column_depth + 1 + block.depth - depth)
            }));
        }
        let is_moving = |index: &usize| whole.iter().any(|range| range.contains(index));
        let staying = |range: std::ops::Range<usize>, deeper: usize| {
            let mut out = Vec::with_capacity(range.len());
            for index in range.filter(|index| !is_moving(index)) {
                let block = &self.blocks()[index];
                out.push(block.clone().at_depth(block.depth + deeper));
            }
            out
        };
        let (first, last) = (whole.first()?.start, whole.last()?.end);
        let region = first.min(beside.start)..last.max(beside.end);
        let mut insert = staying(region.start..beside.start, 0);
        let old = if around.is_some() {
            staying(beside.clone(), 0)
        } else {
            insert.push(Block::new(BlockKind::Columns).at_depth(top));
            let mut old = vec![new_column(SHARE)];
            old.extend(staying(beside.clone(), 2));
            old
        };
        if right {
            insert.extend(old);
            insert.append(&mut added);
        } else {
            insert.append(&mut added);
            insert.extend(old);
        }
        insert.extend(staying(beside.end..region.end, 0));

        let ids = self.selection_ids(selection);
        let mut progress = Progress::default();
        self.apply(
            &mut progress,
            Operation::Blocks {
                start: region.start,
                remove: region.len(),
                insert,
            },
        );
        let after = self.selection_from_ids(ids, selection);
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// Makes columns wider or narrower. `shares` has one number for each column.
    pub fn set_shares(
        &mut self,
        block: usize,
        shares: &[u32],
        selection: Selection,
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let mut progress = Progress::default();
        for ((column, _), new) in self.columns(block).into_iter().zip(shares) {
            self.change_block(&mut progress, column, |block| {
                if let BlockKind::Column { share } = &mut block.kind {
                    *share = (*new).max(LEAST_SHARE);
                }
            });
        }
        self.finish(progress, selection, selection, EditKind::Other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NewBlock, Position, plain_text};

    fn page(lines: &[&str]) -> Document {
        Document::new(lines.iter().map(|line| Block::paragraph(*line)).collect())
    }

    /// The text of each column, with `|` between columns.
    fn shape(document: &Document) -> String {
        let mut out = String::new();
        for block in document.blocks() {
            match (&block.kind, block.text()) {
                (BlockKind::Columns, _) => out.push('['),
                (BlockKind::Column { .. }, _) => out.push('|'),
                (_, Some(text)) => {
                    out.push_str(text.as_str());
                    out.push(' ');
                }
                _ => {}
            }
        }
        out
    }

    #[test]
    fn a_block_dropped_beside_another_makes_columns() {
        let mut document = page(&["a", "b", "c"]);
        let before = document.blocks().to_vec();
        let cursor = Selection::cursor(Position::new(2, 1));
        let edit = document.move_beside(&[2], 0, true, cursor).unwrap();
        assert_eq!(shape(&document), "[|a |c b ");
        // The cursor went with its block.
        assert_eq!(edit.selection.head, Position::new(4, 1));
        // A third one, on the left.
        document.move_beside(&[5], 2, false, cursor).unwrap();
        assert_eq!(shape(&document), "[|b |a |c ");
        document.undo();
        document.undo();
        assert_eq!(document.blocks(), before);
    }

    #[test]
    fn columns_go_away_when_only_one_is_left() {
        let mut document = page(&["a", "b", "c"]);
        let nowhere = Selection::default();
        document.move_beside(&[1], 0, true, nowhere).unwrap();
        assert_eq!(shape(&document), "[|a |b c ");
        // Moving `b` out leaves one column, so it is an ordinary block again.
        document.move_blocks(&[4], 6, 0, nowhere).unwrap();
        assert_eq!(shape(&document), "a c b ");
        assert!(document.blocks().iter().all(|block| block.depth == 0));
    }

    #[test]
    fn text_is_never_joined_across_columns() {
        let mut document = page(&["a", "b", "c"]);
        let nowhere = Selection::default();
        document.move_beside(&[1], 0, true, nowhere).unwrap();
        assert!(document.delete_at_start(4).is_none());
        assert!(document.delete_at_end(2).is_none());
        assert!(document.delete_at_start(5).is_none());
        // Deleting over an edge keeps both sides.
        let range = Position::new(2, 0)..Position::new(5, 0);
        document
            .replace(&range, Vec::new(), nowhere, EditKind::Deleting)
            .unwrap();
        assert_eq!(plain_text(document.blocks()), "\nc");
    }

    #[test]
    fn new_columns_start_with_the_cursor_in_the_first_one() {
        let mut document = page(&[""]);
        let at = Position::new(0, 0);
        let edit = document
            .insert_new(&(at..at), NewBlock::columns(3), Selection::cursor(at))
            .unwrap();
        assert_eq!(shape(&document), "[| | |  ");
        assert_eq!(edit.selection.head, Position::new(2, 0));
        document
            .set_shares(0, &[1500, 500, 0], Selection::default())
            .unwrap();
        let shares: Vec<_> = document
            .columns(0)
            .iter()
            .map(|(_, share)| *share)
            .collect();
        assert_eq!(shares, [1500, 500, LEAST_SHARE]);
    }
}
