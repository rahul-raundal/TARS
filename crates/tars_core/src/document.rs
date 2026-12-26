use std::{ops::Range, sync::Arc};

use jiff::civil::Date;

use crate::{
    Block, BlockKind, Mark, PageId, RichText, Style, TextKind, relabel,
    structure::{is_special, tidy},
};

/// A place between two characters. Offsets are UTF-8 bytes inside the block.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub block: usize,
    pub offset: usize,
}

impl Position {
    pub const fn new(block: usize, offset: usize) -> Self {
        Self { block, offset }
    }
}

/// Selected text. It is a plain cursor when both ends are equal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Selection {
    /// Where selecting started.
    pub anchor: Position,
    /// The end that moves, where the cursor is.
    pub head: Position,
}

impl Selection {
    pub const fn cursor(at: Position) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }

    pub fn is_cursor(&self) -> bool {
        self.anchor == self.head
    }

    pub fn range(&self) -> Range<Position> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

/// What the user did. It decides which edits one undo takes back together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// Typing joins into one step for each word.
    Typing,
    /// Holding Backspace or Delete is one step.
    Deleting,
    /// Everything until an input method finishes a word is one step.
    Composing,
    /// Always a step of its own.
    Other,
}

/// Which blocks an edit replaced, for updating what is on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub start: usize,
    pub removed: usize,
    pub inserted: usize,
}

impl Change {
    /// The one change equal to `self` and then `next`.
    fn then(self, next: Self) -> Self {
        let start = self.start.min(next.start);
        let end = (self.start + self.inserted).max(next.start + next.removed);
        Self {
            start,
            removed: end - start + self.removed - self.inserted,
            inserted: end - start + next.inserted - next.removed,
        }
    }
}

/// The result of an edit, undo or redo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edit {
    pub change: Change,
    pub selection: Selection,
}

/// The smallest change to a page. Each one has an exact reverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Operation {
    /// Replaces whole blocks.
    Blocks {
        start: usize,
        remove: usize,
        insert: Vec<Block>,
    },
    /// Replaces text inside one block.
    Text {
        block: usize,
        range: Range<usize>,
        with: RichText,
    },
}

/// The parts of an edit that are already done, until it becomes an undo step.
#[derive(Default)]
pub(crate) struct Progress {
    reverse: Vec<Operation>,
    change: Option<Change>,
    /// Whether nesting may need repairs.
    blocks_changed: bool,
}

impl Progress {
    /// What was done so far, as one change.
    pub(crate) const fn change(&self) -> Option<Change> {
        self.change
    }
}

/// One undo step.
#[derive(Debug, Clone)]
struct Step {
    /// Reverses of what was done, in the order it was done.
    reverse: Vec<Operation>,
    before: Selection,
    after: Selection,
    kind: EditKind,
}

/// An open page and everything needed to undo changes to it.
#[derive(Debug, Clone)]
pub struct Document {
    /// There is always a block with text, so the cursor has somewhere to go.
    /// Every block is at most one level deeper than the block that holds it, and
    /// that block accepts children.
    pub(crate) blocks: Vec<Block>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Whether the next edit may join the last step.
    joining: bool,
}

impl Document {
    pub fn new(blocks: Vec<Block>) -> Self {
        let mut document = Self {
            blocks,
            undo: Vec::new(),
            redo: Vec::new(),
            joining: false,
        };
        if document.is_editable() {
            document.repair(&mut Progress::default());
        }
        document
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// False if a newer version of Tars wrote part of the page. Editing around
    /// blocks we can't read could damage them, so every edit is refused.
    pub fn is_editable(&self) -> bool {
        !self
            .blocks
            .iter()
            .any(|block| matches!(block.kind, BlockKind::Unknown { .. }))
    }

    pub fn is_blank(&self) -> bool {
        matches!(
            &self.blocks[..],
            [Block { tint: None, kind: BlockKind::Text { kind: TextKind::Paragraph, text }, .. }]
                if text.is_empty()
        )
    }

    /// Brings the titles and dates in the text up to date. This is not an edit,
    /// so undo ignores it. Returns the blocks that changed.
    pub fn relabel(
        &mut self,
        today: Date,
        title: impl Fn(PageId) -> Option<Arc<str>>,
    ) -> Vec<usize> {
        relabel(&mut self.blocks, today, title)
    }

    /// Makes blocks of pages that live somewhere else into links to them. Like
    /// [`Self::relabel`], this is not an edit.
    pub fn link_moved_pages(&mut self, lives_here: impl Fn(PageId) -> bool) -> Vec<usize> {
        let mut changed = Vec::new();
        for (index, block) in self.blocks.iter_mut().enumerate() {
            if block.sub_page().is_some_and(|page| !lives_here(page)) {
                block.link_sub_page();
                changed.push(index);
            }
        }
        changed
    }

    pub(crate) fn forget_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.end_step();
    }

    pub const fn has_history(&self) -> bool {
        !self.undo.is_empty() || !self.redo.is_empty()
    }

    pub fn text(&self, block: usize) -> Option<&RichText> {
        self.blocks.get(block)?.text()
    }

    pub fn len_of(&self, block: usize) -> usize {
        self.text(block).map_or(0, RichText::len)
    }

    /// The end of the last text, or of the text that hides it.
    pub fn end(&self) -> Position {
        let last = self.blocks.len().saturating_sub(1);
        self.nearest_text(Position::new(last, self.len_of(last)))
    }

    /// The nearest place where the cursor can be seen.
    pub fn nearest_text(&self, position: Position) -> Position {
        let position = self.clamp(position);
        let block = self.shown_block(position.block);
        if block == position.block && self.text(block).is_some() {
            return position;
        }
        let previous = std::iter::successors(Some(block), |block| self.shown_before(*block))
            .find(|block| self.text(*block).is_some())
            .map(|block| Position::new(block, self.len_of(block)));
        previous
            .or_else(|| self.next_text(block).map(|block| Position::new(block, 0)))
            .unwrap_or_default()
    }

    /// The nearest real position at or before `position`.
    pub fn clamp(&self, position: Position) -> Position {
        if position.block >= self.blocks.len() {
            let last = self.blocks.len().saturating_sub(1);
            return Position::new(last, self.len_of(last));
        }
        let offset = self
            .text(position.block)
            .map_or(0, |text| text.as_str().floor_char_boundary(position.offset));
        Position::new(position.block, offset)
    }

    pub(crate) fn clamp_range(&self, range: &Range<Position>) -> Range<Position> {
        let start = self.clamp(range.start);
        start..self.clamp(range.end).max(start)
    }

    /// The part of `block` that `range` covers.
    pub fn part_of(&self, range: &Range<Position>, block: usize) -> Range<usize> {
        let start = if block == range.start.block {
            range.start.offset
        } else {
            0
        };
        let end = if block == range.end.block {
            range.end.offset
        } else {
            self.len_of(block)
        };
        start..end
    }

    /// The text in a range, with one item for each block that has any.
    fn texts(&self, range: &Range<Position>) -> Vec<RichText> {
        let range = self.clamp_range(range);
        (range.start.block..=range.end.block)
            .filter_map(|block| Some(self.text(block)?.slice(self.part_of(&range, block))))
            .collect()
    }

    /// Copies a range. Only part of the first and last block may be in it.
    pub fn copy(&self, range: &Range<Position>) -> Vec<Block> {
        let range = self.clamp_range(range);
        (range.start.block..=range.end.block)
            .map(|index| {
                let mut block = self.blocks[index].clone();
                if let Some(text) = block.text_mut() {
                    *text = text.slice(self.part_of(&range, index));
                }
                block
            })
            .collect()
    }

    /// Whether all the text in `range` has `mark`. False if there is no text.
    pub fn has_mark(&self, range: &Range<Position>, mark: Mark) -> bool {
        all_have_mark(&self.texts(range), mark)
    }

    /// Whether all the text of these blocks has `mark`.
    pub fn blocks_have_mark(&self, blocks: &[usize], mark: Mark) -> bool {
        let texts: Vec<_> = blocks
            .iter()
            .filter_map(|block| self.text(*block).cloned())
            .collect();
        all_have_mark(&texts, mark)
    }

    /// Makes the next edit a new undo step, even if it is more typing.
    pub const fn end_step(&mut self) {
        self.joining = false;
    }

    /// Replaces `range` with `lines`. Each line after the first starts a
    /// paragraph.
    pub fn replace(
        &mut self,
        range: &Range<Position>,
        mut lines: Vec<RichText>,
        selection: Selection,
        kind: EditKind,
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let range = self.clamp_range(range);
        self.text(range.start.block)?;
        self.text(range.end.block)?;
        let last = lines.pop().unwrap_or_default();
        if range.start == range.end && lines.is_empty() && last.is_empty() {
            return None;
        }
        if kind == EditKind::Typing && self.starts_a_word(range.start, &last) {
            self.end_step();
        }
        let mut progress = Progress::default();
        let at = self.remove(&mut progress, &range);
        let after = if lines.is_empty() {
            let after = Position::new(at.block, at.offset + last.len());
            self.insert_text(&mut progress, at, last);
            after
        } else if self.keeps_lines(at.block) {
            let mut text = RichText::default();
            for line in lines {
                text.append(&line);
                text.append(&"\n".into());
            }
            text.append(&last);
            let after = Position::new(at.block, at.offset + text.len());
            self.insert_text(&mut progress, at, text);
            after
        } else {
            let first = lines.remove(0);
            let tail = self.cut_tail(&mut progress, at);
            self.insert_text(&mut progress, at, first);
            let (index, depth) = self.place_after(at.block);
            let mut insert: Vec<_> = lines.into_iter().map(Block::paragraph).collect();
            let after = Position::new(index + insert.len(), last.len());
            let mut text = last;
            text.append(&tail);
            insert.push(Block::paragraph(text));
            for block in &mut insert {
                block.depth = depth;
            }
            self.insert_blocks(&mut progress, index, insert);
            after
        };
        self.finish(progress, selection, Selection::cursor(after), kind)
    }

    /// Whether Enter adds a line to a block instead of a new block.
    pub fn keeps_lines(&self, block: usize) -> bool {
        self.blocks
            .get(block)
            .and_then(Block::text_kind)
            .is_some_and(TextKind::keeps_lines)
    }

    /// The nearest block whose text stays apart from the text around it, such
    /// as a cell or a column. It can be the block itself.
    pub fn frame(&self, block: usize) -> Option<usize> {
        std::iter::once(block)
            .chain(self.ancestors(block))
            .find(|around| self.blocks[*around].is_frame())
    }

    fn remove_text(&mut self, progress: &mut Progress, block: usize, range: Range<usize>) {
        if !range.is_empty() {
            self.apply(
                progress,
                Operation::Text {
                    block,
                    range,
                    with: RichText::default(),
                },
            );
        }
    }

    /// Removes a range that starts and ends in different cells or columns. The
    /// text at the ends is not joined, and tables keep their cells.
    fn remove_apart(&mut self, progress: &mut Progress, range: &Range<Position>) {
        let Range { start, end } = range.clone();
        let mut gone: Vec<Range<usize>> = Vec::new();
        let mut index = start.block + 1;
        while index < end.block {
            let whole = self.subtree(index);
            if whole.end <= end.block && !self.blocks[index].is_part() {
                index = whole.end;
                gone.push(whole);
            } else {
                // A part stays, but its text goes.
                gone.push(index..index);
                index += 1;
            }
        }
        self.remove_text(progress, end.block, 0..end.offset);
        for blocks in gone.into_iter().rev() {
            if blocks.is_empty() {
                self.remove_text(progress, blocks.start, 0..self.len_of(blocks.start));
            } else {
                self.remove_blocks(progress, blocks);
            }
        }
        self.remove_text(
            progress,
            start.block,
            start.offset..self.len_of(start.block),
        );
    }

    /// Removes a range and joins what is left. Returns where it was.
    pub(crate) fn remove(&mut self, progress: &mut Progress, range: &Range<Position>) -> Position {
        let Range { start, end } = range.clone();
        if start == end {
            return start;
        }
        if start.block == end.block {
            self.apply(
                progress,
                Operation::Text {
                    block: start.block,
                    range: start.offset..end.offset,
                    with: RichText::default(),
                },
            );
            return start;
        }
        if self.frame(start.block) != self.frame(end.block) {
            self.remove_apart(progress, range);
            return start;
        }
        if start.offset == 0 && end.offset == 0 {
            // The text at `end` is not touched, so its block stays as it is.
            self.remove_blocks(progress, start.block..end.block);
            return start;
        }
        let tail = self
            .text(end.block)
            .map(|text| text.slice(end.offset..text.len()))
            .unwrap_or_default();
        self.apply(
            progress,
            Operation::Text {
                block: start.block,
                range: start.offset..self.len_of(start.block),
                with: tail,
            },
        );
        self.remove_blocks(progress, start.block + 1..end.block + 1);
        start
    }

    /// Removes and returns the rest of a block's text.
    pub(crate) fn cut_tail(&mut self, progress: &mut Progress, at: Position) -> RichText {
        let end = self.len_of(at.block);
        let tail = self
            .text(at.block)
            .map(|text| text.slice(at.offset..end))
            .unwrap_or_default();
        if !tail.is_empty() {
            self.apply(
                progress,
                Operation::Text {
                    block: at.block,
                    range: at.offset..end,
                    with: RichText::default(),
                },
            );
        }
        tail
    }

    pub(crate) fn insert_text(&mut self, progress: &mut Progress, at: Position, text: RichText) {
        if !text.is_empty() {
            self.apply(
                progress,
                Operation::Text {
                    block: at.block,
                    range: at.offset..at.offset,
                    with: text,
                },
            );
        }
    }

    pub(crate) fn insert_blocks(
        &mut self,
        progress: &mut Progress,
        start: usize,
        insert: Vec<Block>,
    ) {
        self.apply(
            progress,
            Operation::Blocks {
                start,
                remove: 0,
                insert,
            },
        );
    }

    pub(crate) fn remove_blocks(&mut self, progress: &mut Progress, blocks: Range<usize>) {
        self.apply(
            progress,
            Operation::Blocks {
                start: blocks.start,
                remove: blocks.len(),
                insert: Vec::new(),
            },
        );
    }

    /// Changes a block in place, if `change` makes a difference.
    pub(crate) fn change_block(
        &mut self,
        progress: &mut Progress,
        index: usize,
        change: impl FnOnce(&mut Block),
    ) {
        let mut block = self.blocks[index].clone();
        change(&mut block);
        if block != self.blocks[index] {
            self.apply(
                progress,
                Operation::Blocks {
                    start: index,
                    remove: 1,
                    insert: vec![block],
                },
            );
        }
    }

    fn starts_a_word(&self, at: Position, typed: &RichText) -> bool {
        let before = self
            .text(at.block)
            .and_then(|text| text.as_str()[..at.offset].chars().next_back());
        before.is_some_and(char::is_whitespace) && !typed.as_str().starts_with(char::is_whitespace)
    }

    /// Changes the style of all the text in `range`.
    pub fn restyle(
        &mut self,
        range: &Range<Position>,
        selection: Selection,
        change: impl Fn(&mut Style),
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let range = self.clamp_range(range);
        let mut progress = Progress::default();
        for block in range.start.block..=range.end.block {
            let part = self.part_of(&range, block);
            let Some(old) = self.text(block).map(|text| text.slice(part.clone())) else {
                continue;
            };
            let with = old.restyled(&change);
            if with != old {
                let range = part;
                self.apply(&mut progress, Operation::Text { block, range, with });
            }
        }
        self.finish(progress, selection, selection, EditKind::Other)
    }

    /// Forgets an input method's text that was cancelled before it was finished.
    pub fn forget_empty_composition(&mut self) {
        let empty = self
            .undo
            .last()
            .is_some_and(|step| step.kind == EditKind::Composing && step.before == step.after);
        if self.joining && empty {
            self.undo.pop();
        }
        self.end_step();
    }

    pub fn undo(&mut self) -> Option<Edit> {
        let step = self.undo.pop()?;
        let (reverse, change) = self.take_back(step.reverse)?;
        let selection = step.before;
        self.redo.push(Step { reverse, ..step });
        self.end_step();
        self.show_selection(selection);
        Some(Edit { change, selection })
    }

    pub fn redo(&mut self) -> Option<Edit> {
        let step = self.redo.pop()?;
        let (reverse, change) = self.take_back(step.reverse)?;
        let selection = step.after;
        self.undo.push(Step { reverse, ..step });
        self.end_step();
        self.show_selection(selection);
        Some(Edit { change, selection })
    }

    /// Applies reverses, last one first, and returns the way back.
    fn take_back(&mut self, reverse: Vec<Operation>) -> Option<(Vec<Operation>, Change)> {
        let mut progress = Progress::default();
        for operation in reverse.into_iter().rev() {
            self.apply(&mut progress, operation);
        }
        Some((progress.reverse, progress.change?))
    }

    /// Makes an undo step of what was done. `None` if that was nothing.
    pub(crate) fn finish(
        &mut self,
        mut progress: Progress,
        before: Selection,
        after: Selection,
        kind: EditKind,
    ) -> Option<Edit> {
        // Repairs and copies can move the block that the cursor is in.
        let ids = self.selection_ids(after);
        if progress.blocks_changed {
            self.repair(&mut progress);
        }
        self.repeat_in_copies(&mut progress);
        let change = progress.change?;
        let after = if progress.blocks_changed {
            self.selection_from_ids(ids, after)
        } else {
            after
        };
        self.show_selection(after);
        let after = Selection {
            anchor: self.nearest_text(after.anchor),
            head: self.nearest_text(after.head),
        };
        self.redo.clear();
        let joins = self.joining
            && match kind {
                EditKind::Typing | EditKind::Deleting => self
                    .undo
                    .last()
                    .is_some_and(|step| step.kind == kind && step.after == before),
                EditKind::Composing => self.undo.last().is_some_and(|step| step.kind == kind),
                EditKind::Other => false,
            };
        match self.undo.last_mut() {
            Some(step) if joins => {
                step.reverse.extend(progress.reverse);
                step.after = after;
            }
            _ => self.undo.push(Step {
                reverse: progress.reverse,
                before,
                after,
                kind,
            }),
        }
        self.joining = true;
        Some(Edit {
            change,
            selection: after,
        })
    }

    /// Puts the page in order after blocks were added, removed or changed.
    fn repair(&mut self, progress: &mut Progress) {
        self.add_text(progress);
        self.repair_structure(progress);
        self.add_text(progress);
    }

    /// Adds a paragraph if there is nowhere to type.
    fn add_text(&mut self, progress: &mut Progress) {
        if self.blocks.iter().all(|block| block.text().is_none()) {
            let end = self.blocks.len();
            self.insert_blocks(progress, end, vec![Block::paragraph("")]);
        }
    }

    fn repair_structure(&mut self, progress: &mut Progress) {
        let changed = progress.change.map_or(0..self.blocks.len(), |change| {
            change.start..change.start + change.inserted
        });
        // Blocks at depth 0 don't depend on anything above them.
        let is_top = |index: &usize| self.blocks[*index].depth == 0;
        // The block above can have lost what was inside it.
        let start = (0..=changed.start.saturating_sub(1).min(self.blocks.len() - 1))
            .rev()
            .find(is_top)
            .unwrap_or(0);
        let end = (changed.end..self.blocks.len())
            .find(is_top)
            .unwrap_or(self.blocks.len());

        if self.blocks[start..end].iter().any(is_special) {
            let old = &self.blocks[start..end];
            let mut tidied = tidy(old);
            let front = old.iter().zip(&tidied).take_while(|(a, b)| a == b).count();
            let back = old[front..]
                .iter()
                .rev()
                .zip(tidied[front..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let remove = old.len() - front - back;
            tidied.truncate(tidied.len() - back);
            let insert = tidied.split_off(front);
            if remove + insert.len() > 0 {
                self.apply(
                    progress,
                    Operation::Blocks {
                        start: start + front,
                        remove,
                        insert,
                    },
                );
            }
            return;
        }

        // Each block that the next one could be inside: its old depth, its new
        // depth, and whether it accepts children.
        let mut around: Vec<(usize, usize, bool)> = Vec::new();
        let mut depths = Vec::with_capacity(end - start);
        for block in &self.blocks[start..end] {
            while around.last().is_some_and(|(old, ..)| *old >= block.depth) {
                around.pop();
            }
            let depth = around
                .last()
                .map_or(0, |(_, new, accepts)| new + usize::from(*accepts));
            around.push((block.depth, depth, block.accepts_children()));
            depths.push(depth);
        }
        let wrong = |(block, depth): &(&Block, &usize)| block.depth != **depth;
        let pairs = || self.blocks[start..end].iter().zip(&depths);
        let Some(first) = pairs().position(|pair| wrong(&pair)) else {
            return;
        };
        let last = (first..depths.len())
            .rfind(|index| self.blocks[start + index].depth != depths[*index])
            .unwrap_or(first);
        let insert: Vec<_> = pairs()
            .take(last + 1)
            .skip(first)
            .map(|(block, depth)| block.clone().at_depth(*depth))
            .collect();
        self.apply(
            progress,
            Operation::Blocks {
                start: start + first,
                remove: insert.len(),
                insert,
            },
        );
    }

    /// The only place that changes the text or order of blocks.
    pub(crate) fn apply(&mut self, progress: &mut Progress, operation: Operation) {
        let (back, change) = match operation {
            Operation::Blocks {
                start,
                remove,
                insert,
            } => {
                progress.blocks_changed = true;
                let inserted = insert.len();
                let removed = self.blocks.splice(start..start + remove, insert).collect();
                let back = Operation::Blocks {
                    start,
                    remove: inserted,
                    insert: removed,
                };
                let change = Change {
                    start,
                    removed: remove,
                    inserted,
                };
                (back, change)
            }
            Operation::Text { block, range, with } => {
                let removed = self.blocks[block]
                    .text_mut()
                    .map(|text| text.replace(range.clone(), &with))
                    .unwrap_or_default();
                let back = Operation::Text {
                    block,
                    range: range.start..range.start + with.len(),
                    with: removed,
                };
                let change = Change {
                    start: block,
                    removed: 1,
                    inserted: 1,
                };
                (back, change)
            }
        };
        progress.reverse.push(back);
        progress.change = Some(
            progress
                .change
                .map_or(change, |earlier| earlier.then(change)),
        );
    }
}

fn all_have_mark(texts: &[RichText], mark: Mark) -> bool {
    let mut styles = texts
        .iter()
        .flat_map(|text| text.runs().map(|(_, style)| style))
        .peekable();
    styles.peek().is_some() && styles.all(|style| style.marks.has(mark))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BlockId, Cells, Color, Fragment, Level, Line, Media, MediaKind, Mention, NewBlock,
        PageRole, Place, Shortcut, SyncId, Tint, plain_text,
    };

    fn document(lines: &[&str]) -> Document {
        Document::new(lines.iter().map(|line| Block::paragraph(*line)).collect())
    }

    fn at(block: usize, offset: usize) -> Position {
        Position::new(block, offset)
    }

    fn lines(lines: &[&str]) -> Vec<RichText> {
        lines.iter().map(|line| RichText::from(*line)).collect()
    }

    fn replace(document: &mut Document, range: Range<Position>, with: &[&str], kind: EditKind) {
        let selection = Selection {
            anchor: range.start,
            head: range.end,
        };
        document.replace(&range, lines(with), selection, kind);
    }

    fn type_text(document: &mut Document, mut position: Position, text: &str) {
        for char in text.chars() {
            let typed = char.to_string();
            replace(document, position..position, &[&typed], EditKind::Typing);
            position.offset += typed.len();
        }
    }

    fn ids(document: &Document) -> Vec<BlockId> {
        document.blocks().iter().map(|block| block.id).collect()
    }

    #[test]
    fn replacing_across_blocks_joins_them() {
        let mut document = document(&["one", "two", "three"]);
        let before = ids(&document);
        replace(&mut document, at(0, 1)..at(2, 2), &["X"], EditKind::Other);
        assert_eq!(plain_text(document.blocks()), "oXree");
        assert_eq!(ids(&document), before[..1]);
    }

    #[test]
    fn pasting_lines_splits_a_block() {
        let mut document = document(&["ab"]);
        replace(
            &mut document,
            at(0, 1)..at(0, 1),
            &["1", "2", "3"],
            EditKind::Other,
        );
        assert_eq!(plain_text(document.blocks()), "a1\n2\n3b");
    }

    #[test]
    fn a_new_line_before_text_does_not_change_its_id() {
        let mut document = document(&["text"]);
        let before = ids(&document);
        document.split(Selection::cursor(at(0, 0)));
        assert_eq!(plain_text(document.blocks()), "\ntext");
        assert_eq!(ids(&document)[1], before[0]);
        // Removing the empty line again also keeps it.
        document.delete_at_start(1);
        assert_eq!(ids(&document), before);
    }

    #[test]
    fn undo_takes_back_one_word_at_a_time() {
        let mut document = document(&[""]);
        type_text(&mut document, at(0, 0), "नमस्ते big world");
        document.undo();
        assert_eq!(plain_text(document.blocks()), "नमस्ते big ");
        document.undo();
        document.undo();
        assert!(document.is_blank());
        assert_eq!(document.undo(), None);
        document.redo();
        document.redo();
        assert_eq!(plain_text(document.blocks()), "नमस्ते big ");
    }

    #[test]
    fn typing_somewhere_else_is_a_new_step() {
        let mut document = document(&["", ""]);
        type_text(&mut document, at(0, 0), "a");
        type_text(&mut document, at(1, 0), "b");
        document.undo();
        assert_eq!(plain_text(document.blocks()), "a\n");
    }

    #[test]
    fn an_edit_after_undo_clears_redo() {
        let mut document = document(&[""]);
        type_text(&mut document, at(0, 0), "a");
        document.undo();
        type_text(&mut document, at(0, 0), "b");
        assert_eq!(document.redo(), None);
    }

    #[test]
    fn a_composition_is_one_step_and_a_cancelled_one_is_none() {
        let mut document = document(&["x"]);
        let compose = |document: &mut Document, old: usize, text: &str| {
            document.replace(
                &(at(0, 1)..at(0, 1 + old)),
                lines(&[text]),
                Selection::cursor(at(0, 1 + old)),
                EditKind::Composing,
            );
        };
        compose(&mut document, 0, "に");
        compose(&mut document, 3, "日本");
        document.end_step();
        assert_eq!(plain_text(document.blocks()), "x日本");
        document.undo();
        assert_eq!(plain_text(document.blocks()), "x");

        compose(&mut document, 0, "に");
        compose(&mut document, 3, "");
        document.forget_empty_composition();
        assert_eq!(plain_text(document.blocks()), "x");
        assert!(!document.has_history());
    }

    #[test]
    fn marks_apply_across_blocks_as_one_step() {
        let mut document = document(&["one", "two"]);
        let range = at(0, 1)..at(1, 2);
        let set = |style: &mut Style| style.marks.set(Mark::Bold, true);
        document.restyle(&range, Selection::default(), set);
        assert!(document.has_mark(&range, Mark::Bold));
        assert!(!document.has_mark(&(at(0, 0)..at(1, 2)), Mark::Bold));
        assert!(!document.has_mark(&(at(0, 1)..at(0, 1)), Mark::Bold));
        // Doing it again changes nothing, so it adds no step.
        assert_eq!(document.restyle(&range, Selection::default(), set), None);
        document.undo();
        assert!(!document.has_mark(&range, Mark::Bold));
        assert_eq!(document.undo(), None);
    }

    #[test]
    fn a_page_from_a_newer_version_is_not_edited() {
        let unknown = Block {
            kind: BlockKind::Unknown {
                kind: "hologram".into(),
                body: "{}".into(),
            },
            ..Block::divider()
        };
        let blocks = vec![Block::paragraph("text"), unknown];
        let mut document = Document::new(blocks.clone());
        replace(&mut document, at(0, 0)..at(1, 0), &["x"], EditKind::Other);
        document.restyle(&(at(0, 0)..at(1, 0)), Selection::default(), |style| {
            style.marks.set(Mark::Bold, true);
        });
        assert_eq!(document.blocks(), blocks);
    }

    /// Small and repeatable, so a failing seed can be run again.
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % limit as u64) as usize
        }

        fn position(&mut self, document: &Document) -> Position {
            let block = self.below(document.blocks().len());
            let offset = self.below(document.len_of(block) + 1);
            document.clamp(at(block, offset))
        }

        fn edit(&mut self, document: &mut Document) -> Option<Edit> {
            const TEXT: [&str; 7] = ["", "a", " ", "नि", "🙂👨‍👩‍👧", "é日本", "two words"];
            let (a, b) = (self.position(document), self.position(document));
            let selection = Selection { anchor: a, head: b };
            // Most edits are small, as in real use.
            let range = if self.below(3) == 0 {
                selection.range()
            } else {
                a..a
            };
            if self.below(2) == 0 {
                return self.command(document, selection);
            }
            if self.below(4) == 0 {
                let mark = Mark::ALL[self.below(5)];
                let on = self.below(2) == 0;
                let link = (self.below(3) == 0).then(|| Arc::from("https://a.b"));
                return document.restyle(&selection.range(), selection, |style| {
                    style.marks.set(mark, on);
                    style.link.clone_from(&link);
                });
            }
            let kind = [
                EditKind::Typing,
                EditKind::Deleting,
                EditKind::Composing,
                EditKind::Other,
            ][self.below(4)];
            let lines = (0..self.below(4))
                .map(|_| {
                    let mut line = RichText::from(TEXT[self.below(TEXT.len())]);
                    if self.below(4) == 0 {
                        line.append(&self.mention());
                    }
                    line
                })
                .collect();
            document.replace(&range, lines, selection, kind)
        }
    }

    impl Random {
        fn kind(&mut self) -> TextKind {
            let open = self.below(2) == 0;
            let kinds = [
                TextKind::Paragraph,
                TextKind::Heading(Level::Two),
                TextKind::ToggleHeading {
                    level: Level::One,
                    open,
                },
                TextKind::Bullet,
                TextKind::Number,
                TextKind::ToDo { checked: open },
                TextKind::Toggle { open },
                TextKind::Quote,
                TextKind::callout(),
                TextKind::code(),
            ];
            kinds[self.below(kinds.len())].clone()
        }

        fn mention(&mut self) -> RichText {
            let mention = if self.below(2) == 0 {
                Mention::NoPage {
                    title: "Later".into(),
                }
            } else {
                Mention::Tag("work".parse().unwrap())
            };
            RichText::mention(mention, &Style::default())
        }

        /// Any command that works on blocks.
        fn command(&mut self, document: &mut Document, selection: Selection) -> Option<Edit> {
            let count = document.blocks().len();
            let blocks: Vec<_> = (0..=self.below(3)).map(|_| self.below(count)).collect();
            let block = blocks[0];
            let gap = self.below(count + 1);
            let flag = self.below(2) == 0;
            let tint = flag.then_some(Tint::Background(Color::Blue));
            let range = selection.range();
            match self.below(26) {
                0 => document.split(selection),
                1 => document.delete_at_start(block),
                2 => document.delete_at_end(block),
                3 => document.turn_into(&blocks, &self.kind(), selection),
                4 => document.set_tint(&blocks, tint, selection),
                5 => document.set_checked(&blocks, flag, true, selection),
                6 => document.indent(&blocks, selection),
                7 => document.outdent(&blocks, selection),
                8 => document.delete_blocks(&blocks, selection),
                9 if count < 40 => document.duplicate(&blocks, selection).map(|done| done.0),
                10 => {
                    let depths = document.depths_at(gap, None, &document.whole_blocks(&blocks));
                    document.move_blocks(&blocks, gap, *depths.end(), selection)
                }
                11 => document.move_by_one(&blocks, flag, selection),
                12 => {
                    let new = match self.below(3) {
                        0 => NewBlock::Divider,
                        1 => NewBlock::Text(self.kind()),
                        _ => NewBlock::Page {
                            page: PageId::new(),
                            title: "Page".into(),
                            role: PageRole::SubPage,
                        },
                    };
                    document.insert_new(&range, new, selection)
                }
                13 => document.insert_beside(block, flag, selection),
                14 if count < 40 => {
                    let copied = document.copy(&range);
                    document.paste(&(range.end..range.end), Fragment::Blocks(copied), selection)
                }
                15 => {
                    let text = document.text(block)?.as_str().to_owned();
                    let kind = document.blocks()[block].text_kind()?.clone();
                    let found = Shortcut::find(&text, text.len(), &kind)?;
                    document.apply_shortcut(block, found)
                }
                17 => document.move_beside(&blocks, gap.min(count - 1), flag, selection),
                18 if count < 60 => {
                    let new = if flag {
                        NewBlock::columns(2)
                    } else {
                        NewBlock::table()
                    };
                    document.insert_new(&range, new, selection)
                }
                19 | 20 => {
                    let table = document
                        .blocks()
                        .iter()
                        .position(|block| matches!(block.kind, BlockKind::Table(_)))?;
                    let size = document.table_at(table)?;
                    let line = if flag { Line::Row } else { Line::Column };
                    let lines = if flag { size.rows } else { size.columns };
                    let (from, to) = (self.below(lines), self.below(lines));
                    let mut place = || Place {
                        row: self.below(size.rows),
                        column: self.below(size.columns),
                    };
                    let cells = Cells::between(place(), place());
                    match self.below(7) {
                        0 if count < 60 => document.insert_line(table, line, from, selection),
                        1 => document.remove_line(table, line, from, selection),
                        2 => document.move_line(table, line, from, to, selection),
                        3 if count < 60 => document.duplicate_line(table, line, from, selection),
                        4 => document.clear_cells(table, &cells, selection),
                        5 => document.unmerge_cell(block, selection),
                        _ => document.merge_cells(table, cells, selection),
                    }
                }
                21 => document.make_synced(&blocks, SyncId::new(), selection),
                22 => document.unsync(block, selection),
                23 => {
                    let media = Media::empty(MediaKind::Image);
                    let new = NewBlock::of(BlockKind::Media(Box::new(media)));
                    document.insert_new(&range, new, selection)
                }
                16 => document.turn_into_pages(&blocks, selection, |_, _| Some(PageId::new())),
                _ => {
                    // Folding is not an edit, but edits must work around it.
                    document.set_open(block, flag);
                    None
                }
            }
        }
    }

    /// Folding is not undone, so it is left out when pages are compared.
    fn unfolded(blocks: &[Block]) -> Vec<Block> {
        let mut blocks = blocks.to_vec();
        for block in &mut blocks {
            if let Some(open) = block.text_kind_mut().and_then(TextKind::open_mut) {
                *open = true;
            }
        }
        blocks
    }

    fn assert_in_order(document: &Document, seed: u64) {
        let blocks = document.blocks();
        assert!(blocks.iter().any(|block| block.text().is_some()));
        for (index, block) in blocks.iter().enumerate() {
            let parent = document.parent(index);
            assert_eq!(parent.is_some(), block.depth > 0, "seed {seed}");
            if let Some(parent) = parent {
                assert_eq!(blocks[parent].depth + 1, block.depth, "seed {seed}");
                assert!(
                    blocks[parent].accepts_children() || block.is_part(),
                    "seed {seed}: {:?} in {:?}",
                    block.kind,
                    blocks[parent].kind
                );
            }
        }
        assert_eq!(crate::structure::tidy(blocks), blocks, "seed {seed}");
        let places: Vec<_> = document.synced().collect();
        for (at, sync, _) in places {
            let inside = &blocks[at + 1..document.subtree(at).end];
            let first = document.synced_content(sync).unwrap();
            assert_eq!(plain_text(inside), plain_text(&first), "seed {seed}");
            assert_eq!(inside.len(), first.len(), "seed {seed}");
        }
        let mut ids = ids(document);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), blocks.len(), "seed {seed}");
        let mut pages: Vec<_> = blocks.iter().filter_map(Block::sub_page).collect();
        let count = pages.len();
        pages.sort_unstable();
        pages.dedup();
        assert_eq!(pages.len(), count, "a page lives in one place, seed {seed}");
    }

    #[test]
    fn random_edits_always_undo_to_the_exact_start() {
        for seed in 1..=400 {
            let mut random = Random(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed));
            let mut document = document(&["first", "", "नमस्ते 🙂", "last one"]);
            let start = unfolded(document.blocks());
            for _ in 0..80 {
                let before = unfolded(document.blocks());
                let Some(edit) = random.edit(&mut document) else {
                    assert_eq!(unfolded(document.blocks()), before, "seed {seed}");
                    continue;
                };
                assert_in_order(&document, seed);
                // Blocks outside the reported change must not have changed.
                let Change {
                    start,
                    removed,
                    inserted,
                } = edit.change;
                let after = unfolded(document.blocks());
                assert_eq!(after[..start], before[..start], "seed {seed}");
                assert_eq!(
                    after[start + inserted..],
                    before[start + removed..],
                    "seed {seed}"
                );
                for end in [edit.selection.anchor, edit.selection.head] {
                    assert_eq!(document.nearest_text(end), end, "seed {seed}");
                }
                if random.below(5) == 0 {
                    document.undo();
                }
                if random.below(8) == 0 {
                    document.redo();
                }
                assert_in_order(&document, seed);
            }
            while document.redo().is_some() {}
            let end = unfolded(document.blocks());
            while document.undo().is_some() {}
            assert_eq!(unfolded(document.blocks()), start, "seed {seed}");
            while document.redo().is_some() {}
            assert_eq!(unfolded(document.blocks()), end, "seed {seed}");
        }
    }

    #[test]
    fn a_block_becomes_a_page_with_what_was_inside_it() {
        let mut document = Document::new(vec![
            Block::text_block(TextKind::Toggle { open: true }, "Plan"),
            Block::paragraph("inside").at_depth(1),
            Block::paragraph("after"),
        ]);
        let before = document.blocks().to_vec();
        let mut made = None;
        let page = PageId::new();
        document
            .turn_into_pages(&[0], Selection::default(), |title, blocks| {
                made = Some((title.to_owned(), plain_text(&blocks)));
                Some(page)
            })
            .unwrap();
        assert_eq!(made, Some(("Plan".into(), "inside".into())));
        assert_eq!(document.blocks().len(), 2);
        assert_eq!(document.blocks()[0].sub_page(), Some(page));
        // A copy is a link, because the page still lives in the first block.
        document.duplicate(&[0], Selection::default()).unwrap();
        assert_eq!(document.blocks()[1].sub_page(), None);
        document.undo();
        document.undo();
        assert_eq!(document.blocks(), before);
    }
}
