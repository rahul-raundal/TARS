//! Which block is inside which, and what folding hides.

use std::ops::{Range, RangeInclusive};

use crate::{Block, BlockId, Document, Selection, TextKind};

/// A block that can be seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub block: usize,
    pub id: BlockId,
    /// The row of the block that this one is inside.
    pub parent: Option<usize>,
    pub depth: usize,
    /// The number that a numbered block shows. 0 for other blocks.
    pub number: usize,
    /// How many lists of the same kind this is inside, for the style of its
    /// bullet or number.
    pub list_level: usize,
}

impl Document {
    fn depth(&self, block: usize) -> usize {
        self.blocks()[block].depth
    }

    /// A block and everything inside it.
    pub fn subtree(&self, block: usize) -> Range<usize> {
        let depth = self.depth(block);
        let end = self.blocks()[block + 1..]
            .iter()
            .position(|next| next.depth <= depth)
            .map_or(self.blocks().len(), |inside| block + 1 + inside);
        block..end
    }

    pub fn has_children(&self, block: usize) -> bool {
        self.blocks()
            .get(block + 1)
            .is_some_and(|next| next.depth > self.depth(block))
    }

    pub fn parent(&self, block: usize) -> Option<usize> {
        let depth = self.depth(block).checked_sub(1)?;
        self.blocks()[..block]
            .iter()
            .rposition(|above| above.depth <= depth)
    }

    /// The blocks that this one is inside, nearest first.
    pub fn ancestors(&self, block: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(self.parent(block), |block| self.parent(*block))
    }

    pub(crate) fn previous_sibling(&self, block: usize) -> Option<usize> {
        let depth = self.depth(block);
        let above = self.blocks()[..block]
            .iter()
            .rposition(|above| above.depth <= depth)?;
        (self.depth(above) == depth).then_some(above)
    }

    pub(crate) fn next_sibling(&self, block: usize) -> Option<usize> {
        let next = self.subtree(block).end;
        (next < self.blocks().len() && self.depth(next) == self.depth(block)).then_some(next)
    }

    /// The block that `block` is a part of, such as the table around a cell.
    /// Most blocks are only part of themselves.
    pub fn unit(&self, block: usize) -> usize {
        std::iter::once(block)
            .chain(self.ancestors(block))
            .find(|around| !self.blocks()[*around].is_part())
            .unwrap_or(block)
    }

    /// The nearest block around this one that can move by itself.
    pub(crate) fn unit_around(&self, block: usize) -> Option<usize> {
        self.parent(block).map(|parent| self.unit(parent))
    }

    /// Whether a block may leave the one it is in.
    pub(crate) fn can_outdent(&self, block: usize) -> bool {
        self.parent(block).is_some_and(|parent| {
            let parent = &self.blocks()[parent];
            !parent.is_frame() && parent.accepts_children()
        })
    }

    /// The given blocks with everything inside them, without repeats. A part of
    /// a block, such as a cell, counts as the whole block.
    pub fn whole_blocks(&self, blocks: &[usize]) -> Vec<Range<usize>> {
        let mut blocks: Vec<_> = blocks
            .iter()
            .filter(|block| **block < self.blocks().len())
            .map(|block| self.unit(*block))
            .collect();
        blocks.sort_unstable();
        let mut whole: Vec<Range<usize>> = Vec::new();
        for block in blocks {
            let covered = whole.last().is_some_and(|last| block < last.end);
            if !covered {
                whole.push(self.subtree(block));
            }
        }
        whole
    }

    // Folding

    /// Every block that no closed toggle hides, with what is needed to draw it.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::with_capacity(self.blocks().len());
        // The row at each depth that the next one could be inside.
        let mut around: Vec<usize> = Vec::new();
        let mut numbers: Vec<usize> = Vec::new();
        let mut index = 0;
        while let Some(block) = self.blocks().get(index) {
            while around
                .last()
                .is_some_and(|row| self.depth(rows[*row].block) >= block.depth)
            {
                around.pop();
            }
            let parent = around.last().copied();
            let kind = block.text_kind();
            numbers.resize(around.len() + 1, 0);
            let number = &mut numbers[around.len()];
            *number = if kind == Some(&TextKind::Number) {
                *number + 1
            } else {
                0
            };
            let list_level = parent
                .filter(|parent| {
                    let above = self.blocks()[rows[*parent].block].text_kind();
                    kind.zip(above)
                        .is_some_and(|(kind, above)| kind.is_same_type(above))
                })
                .map_or(0, |parent| rows[parent].list_level + 1);
            let row = Row {
                block: index,
                id: block.id,
                parent,
                depth: around.len(),
                number: *number,
                list_level,
            };
            around.push(rows.len());
            rows.push(row);
            index = if block.is_closed() {
                self.subtree(index).end
            } else {
                index + 1
            };
        }
        rows
    }

    /// The block itself, or the closed toggle that hides it.
    pub fn shown_block(&self, block: usize) -> usize {
        self.ancestors(block)
            .filter(|above| self.blocks()[*above].is_closed())
            .last()
            .unwrap_or(block)
    }

    pub fn shown_before(&self, block: usize) -> Option<usize> {
        Some(self.shown_block(block.checked_sub(1)?))
    }

    pub fn shown_after(&self, block: usize) -> Option<usize> {
        let next = if self.blocks()[block].is_closed() {
            self.subtree(block).end
        } else {
            block + 1
        };
        (next < self.blocks().len()).then_some(next)
    }

    /// The next block down that the cursor can go to.
    pub fn next_text(&self, block: usize) -> Option<usize> {
        std::iter::successors(self.shown_after(block), |block| self.shown_after(*block))
            .find(|block| self.text(*block).is_some())
    }

    /// The next block up that the cursor can go to.
    pub fn previous_text(&self, block: usize) -> Option<usize> {
        std::iter::successors(self.shown_before(block), |block| self.shown_before(*block))
            .find(|block| self.text(*block).is_some())
    }

    /// Opens or closes a toggle. This is not an edit, so undo ignores it.
    /// Returns whether anything changed.
    pub fn set_open(&mut self, block: usize, open: bool) -> bool {
        let slot = self
            .blocks
            .get_mut(block)
            .and_then(Block::text_kind_mut)
            .and_then(TextKind::open_mut);
        match slot {
            Some(slot) if *slot != open => {
                *slot = open;
                true
            }
            _ => false,
        }
    }

    /// Opens every toggle, or closes them all if none is closed.
    pub fn toggle_all(&mut self) -> bool {
        let open = self.blocks().iter().any(Block::is_closed);
        let mut changed = false;
        for block in 0..self.blocks().len() {
            changed |= self.set_open(block, open);
        }
        changed
    }

    /// Opens the toggles that hide either end of a selection.
    pub(crate) fn show_selection(&mut self, selection: Selection) {
        for position in [selection.anchor, selection.head] {
            let block = self.clamp(position).block;
            let around: Vec<_> = self.ancestors(block).collect();
            for block in around {
                self.set_open(block, true);
            }
        }
    }

    // Dropping

    /// How deep blocks may be when they are moved to just before `gap`, so that
    /// no other block changes its parent. They stay inside `frame`, the column
    /// or synced block that they are dropped in.
    pub fn depths_at(
        &self,
        gap: usize,
        frame: Option<usize>,
        moving: &[Range<usize>],
    ) -> RangeInclusive<usize> {
        let moves = |block: &usize| moving.iter().any(|range| range.contains(block));
        let least = frame.map_or(0, |frame| self.depth(frame) + 1);
        let above = (0..gap)
            .rev()
            .find(|block| !moves(block))
            .map(|block| self.shown_block(block))
            // The end of a column is also right after its columns.
            .and_then(|above| {
                std::iter::once(above)
                    .chain(self.ancestors(above))
                    .find(|above| Some(*above) == frame || self.frame(*above) == frame)
            });
        let deepest = above.map_or(least, |above| {
            self.depth(above) + usize::from(self.blocks()[above].accepts_children())
        });
        let below = (gap..self.blocks().len()).find(|block| !moves(block));
        let shallowest = below.map_or(0, |below| self.depth(below)).max(least);
        shallowest.min(deepest)..=deepest
    }
}

/// How a numbered block's number is written. The style changes with each level.
pub fn number_label(number: usize, level: usize) -> String {
    match level % 3 {
        0 => format!("{number}."),
        1 => format!("{}.", letters(number)),
        _ => format!("{}.", roman(number)),
    }
}

/// a to z, then aa, ab and so on.
fn letters(mut number: usize) -> String {
    let mut letters = Vec::new();
    while number > 0 {
        number -= 1;
        letters.push(char::from(b'a' + (number % 26) as u8));
        number /= 26;
    }
    letters.iter().rev().collect()
}

fn roman(mut number: usize) -> String {
    const PARTS: [(usize, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for (value, part) in PARTS {
        while number >= value {
            out.push_str(part);
            number -= value;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Position;

    fn item(kind: TextKind, depth: usize) -> Block {
        Block::text_block(kind, "x").at_depth(depth)
    }

    #[test]
    fn nesting_is_repaired_when_a_page_opens() {
        let heading = TextKind::Heading(crate::Level::One);
        let document = Document::new(vec![
            item(TextKind::Bullet, 4),
            item(TextKind::Bullet, 9),
            item(heading, 9),
            item(TextKind::Bullet, 10),
            item(TextKind::Bullet, 2),
        ]);
        let depths: Vec<_> = document.blocks().iter().map(|block| block.depth).collect();
        // Nothing can be inside the heading. The last block was deeper than none.
        assert_eq!(depths, [0, 1, 1, 1, 0]);
    }

    #[test]
    fn a_page_of_dividers_gets_somewhere_to_type() {
        let document = Document::new(vec![Block::divider()]);
        assert_eq!(document.blocks().len(), 2);
        assert_eq!(document.end(), Position::new(1, 0));
        assert_eq!(document.nearest_text(Position::new(0, 0)).block, 1);
    }

    fn shown(document: &Document) -> Vec<usize> {
        document.rows().iter().map(|row| row.block).collect()
    }

    #[test]
    fn closed_toggles_hide_everything_inside() {
        let mut document = Document::new(vec![
            item(TextKind::Toggle { open: false }, 0),
            item(TextKind::Toggle { open: true }, 1),
            item(TextKind::Paragraph, 2),
            item(TextKind::Paragraph, 0),
        ]);
        assert_eq!(shown(&document), [0, 3]);
        assert_eq!(document.shown_block(2), 0);
        assert_eq!(document.shown_before(3), Some(0));
        assert_eq!(document.shown_after(0), Some(3));
        assert!(document.toggle_all());
        assert_eq!(shown(&document), [0, 1, 2, 3]);
        assert!(document.toggle_all());
        assert_eq!(shown(&document), [0, 3]);
        assert!(!document.has_history());
    }

    #[test]
    fn numbers_start_again_after_another_block_and_inside_a_list() {
        let document = Document::new(vec![
            item(TextKind::Number, 0),
            item(TextKind::Number, 1),
            item(TextKind::Number, 1),
            item(TextKind::Number, 0),
            item(TextKind::Paragraph, 0),
            item(TextKind::Number, 0),
        ]);
        let rows = document.rows();
        let parents: Vec<_> = rows.iter().map(|row| row.parent).collect();
        assert_eq!(parents, [None, Some(0), Some(0), None, None, None]);
        let numbers: Vec<_> = rows
            .iter()
            .filter(|row| row.number > 0)
            .map(|row| number_label(row.number, row.list_level))
            .collect();
        assert_eq!(numbers, ["1.", "a.", "b.", "2.", "1."]);
        assert_eq!(number_label(28, 1), "ab.");
        assert_eq!(number_label(1994, 2), "mcmxciv.");
    }
}
