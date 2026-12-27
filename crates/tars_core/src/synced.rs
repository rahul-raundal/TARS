//! Blocks that are shown in more than one place.
//!
//! Every place in an open page has its own copy of the blocks, and each edit
//! to one is repeated in the others as part of the same undo step.

use std::ops::Range;

use crate::{
    Block, BlockId, BlockKind, Document, Edit, EditKind, PageRole, Position, Selection, SyncId,
    SyncRole,
    document::{Change, Operation, Progress},
};

/// The same kind of block with the same text. A page lives in only one of the
/// places, so the others show a link to it.
fn is_same_kind(a: &BlockKind, b: &BlockKind) -> bool {
    match (a, b) {
        (
            BlockKind::Page { page, title, .. },
            BlockKind::Page {
                page: other,
                title: other_title,
                ..
            },
        ) => page == other && title == other_title,
        _ => a == b,
    }
}

/// The same content, whatever the IDs. `depth` is that of the block around it.
fn is_same(a: &[Block], a_depth: usize, b: &[Block], b_depth: usize) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            is_same_kind(&a.kind, &b.kind)
                && a.tint == b.tint
                && a.depth - a_depth == b.depth - b_depth
        })
}

/// `content` for a place that has `old` now. Its blocks keep their IDs.
fn fitted(content: &[Block], from: usize, old: &[Block], to: usize) -> Vec<Block> {
    let mut living: Vec<_> = old
        .iter()
        .filter_map(|block| match block.kind {
            BlockKind::Page { page, role, .. } => Some((page, role)),
            _ => None,
        })
        .filter(|(_, role)| *role != PageRole::Link)
        .collect();
    content
        .iter()
        .enumerate()
        .map(|(index, block)| {
            let mut block = Block {
                id: old.get(index).map_or_else(BlockId::new, |old| old.id),
                depth: block.depth - from + to,
                ..block.clone()
            };
            if let BlockKind::Page { page, role, .. } = &mut block.kind {
                // A page that lived in this place stays here.
                *role = match living.iter().position(|living| living.0 == *page) {
                    Some(index) => living.swap_remove(index).1,
                    None => PageRole::Link,
                };
            }
            block
        })
        .collect()
}

impl Block {
    pub const fn synced(&self) -> Option<(SyncId, SyncRole)> {
        match &self.kind {
            BlockKind::Synced { sync, role } => Some((*sync, *role)),
            BlockKind::Text { .. }
            | BlockKind::Divider
            | BlockKind::Page { .. }
            | BlockKind::Columns
            | BlockKind::Column { .. }
            | BlockKind::Table(_)
            | BlockKind::Row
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
}

/// Turns synced blocks into ordinary ones, wherever they are.
pub fn without_sync(blocks: Vec<Block>) -> Vec<Block> {
    let mut around: Vec<usize> = Vec::new();
    let mut plain = Vec::with_capacity(blocks.len());
    for mut block in blocks {
        while around.last().is_some_and(|depth| block.depth <= *depth) {
            around.pop();
        }
        if block.synced().is_some() {
            around.push(block.depth);
            continue;
        }
        if !around.is_empty() {
            // The stored blocks stay with the other places.
            block.id = BlockId::new();
            block.depth -= around.len();
        }
        plain.push(block);
    }
    plain
}

impl Document {
    /// Puts other content in place of everything, such as an old version of the
    /// page. Blocks that are not in the page now get new IDs, as another page may
    /// have them by now.
    pub fn replace_all(&mut self, blocks: Vec<Block>, selection: Selection) -> Option<Edit> {
        let here: std::collections::HashSet<_> =
            self.blocks().iter().map(|block| block.id).collect();
        let mut insert = without_sync(blocks);
        for block in &mut insert {
            if !here.contains(&block.id) {
                block.id = BlockId::new();
            }
        }
        if !self.is_editable() || insert == self.blocks() {
            return None;
        }
        if insert.is_empty() {
            insert.push(Block::paragraph(""));
        }
        let mut progress = Progress::default();
        let remove = self.blocks().len();
        self.apply(
            &mut progress,
            Operation::Blocks {
                start: 0,
                remove,
                insert,
            },
        );
        let after = Selection::cursor(Position::default());
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// Every place that shows synced blocks.
    pub fn synced(&self) -> impl Iterator<Item = (usize, SyncId, SyncRole)> {
        self.blocks().iter().enumerate().filter_map(|(at, block)| {
            let (sync, role) = block.synced()?;
            Some((at, sync, role))
        })
    }

    /// The synced block that a block is or is inside of.
    pub fn synced_around(&self, block: usize) -> Option<usize> {
        std::iter::once(block)
            .chain(self.ancestors(block))
            .find(|around| self.blocks()[*around].synced().is_some())
    }

    /// The blocks inside a synced one, as if they were at the top of a page.
    pub fn synced_content(&self, sync: SyncId) -> Option<Vec<Block>> {
        let (at, ..) = self.synced().find(|(_, id, _)| *id == sync)?;
        let depth = self.blocks()[at].depth + 1;
        let content = &self.blocks()[at + 1..self.subtree(at).end];
        Some(
            content
                .iter()
                .map(|block| block.clone().at_depth(block.depth - depth))
                .collect(),
        )
    }

    /// Repeats a change to synced blocks in every other place that shows them.
    pub(crate) fn repeat_in_copies(&mut self, progress: &mut Progress) {
        let Some(change) = progress.change() else {
            return;
        };
        let places: Vec<_> = self.synced().map(|(at, sync, _)| (at, sync)).collect();
        if places.len() < 2 {
            return;
        }
        let Change {
            start, inserted, ..
        } = change;
        let changed = start..start + inserted;
        // Something that was removed was just before `start`.
        let near = |inside: &Range<usize>| start <= inside.end && changed.end >= inside.start;
        let within = |inside: &Range<usize>| start < inside.end && changed.end > inside.start;
        let mut sources: Vec<(SyncId, BlockId, bool)> = Vec::new();
        for (at, sync) in &places {
            let inside = at + 1..self.subtree(*at).end;
            if !near(&inside) {
                continue;
            }
            let found = (*sync, self.blocks()[*at].id, within(&inside));
            match sources.iter_mut().find(|(id, ..)| id == sync) {
                Some(source) if !source.2 && found.2 => *source = found,
                Some(_) => {}
                None => sources.push(found),
            }
        }
        for (sync, source, _) in sources {
            // Copies that were changed just now can have moved it.
            let Some(at) = self.blocks().iter().position(|block| block.id == source) else {
                continue;
            };
            let depth = self.blocks()[at].depth;
            let content = self.blocks()[at + 1..self.subtree(at).end].to_vec();
            // From the end, so earlier places stay where they are.
            let copies: Vec<_> = self
                .synced()
                .filter(|(at, id, _)| *id == sync && self.blocks()[*at].id != source)
                .map(|(at, ..)| at)
                .collect();
            for at in copies.into_iter().rev() {
                self.replace_inside(progress, at, &content, depth);
            }
        }
    }

    fn replace_inside(
        &mut self,
        progress: &mut Progress,
        at: usize,
        content: &[Block],
        from: usize,
    ) -> bool {
        let to = self.blocks()[at].depth;
        let old = at + 1..self.subtree(at).end;
        if is_same(content, from, &self.blocks()[old.clone()], to) {
            return false;
        }
        let insert = fitted(content, from, &self.blocks()[old.clone()], to);
        self.apply(
            progress,
            Operation::Blocks {
                start: old.start,
                remove: old.len(),
                insert,
            },
        );
        true
    }

    /// Shows synced blocks that were changed on another page. This is not an
    /// edit, and older undo steps may not fit any more, so they are dropped.
    /// Returns whether anything changed.
    pub fn update_synced(&mut self, sync: SyncId, content: &[Block]) -> bool {
        let content: Vec<_> = content
            .iter()
            .map(|block| block.clone().at_depth(block.depth + 1))
            .collect();
        let mut progress = Progress::default();
        let places: Vec<_> = self
            .synced()
            .filter(|(_, id, _)| *id == sync)
            .map(|(at, ..)| at)
            .collect();
        let mut changed = false;
        for at in places.into_iter().rev() {
            changed |= self.replace_inside(&mut progress, at, &content, 0);
        }
        if changed {
            self.forget_history();
        }
        changed
    }

    /// Puts blocks into a new synced block.
    pub fn make_synced(
        &mut self,
        blocks: &[usize],
        sync: SyncId,
        selection: Selection,
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let whole = self.whole_blocks(blocks);
        let (first, last) = (whole.first()?.start, whole.last()?.end);
        let depth = self.blocks()[first].depth;
        // Only neighbours can share one block.
        let is_together = whole.windows(2).all(|pair| pair[0].end == pair[1].start)
            && whole
                .iter()
                .all(|range| self.blocks()[range.start].depth == depth);
        if !is_together || self.synced_around(first).is_some() {
            return None;
        }
        let mut insert = vec![
            Block::new(BlockKind::Synced {
                sync,
                role: SyncRole::Original,
            })
            .at_depth(depth),
        ];
        insert.extend(self.blocks()[first..last].iter().map(|block| {
            let depth = block.depth + 1;
            block.clone().at_depth(depth)
        }));
        let mut progress = Progress::default();
        self.apply(
            &mut progress,
            Operation::Blocks {
                start: first,
                remove: last - first,
                insert,
            },
        );
        let down = |position: Position| {
            let inside = (first..last).contains(&position.block);
            Position::new(position.block + usize::from(inside), position.offset)
        };
        let after = Selection {
            anchor: down(selection.anchor),
            head: down(selection.head),
        };
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// Turns one place that shows synced blocks into ordinary blocks.
    pub fn unsync(&mut self, block: usize, selection: Selection) -> Option<Edit> {
        if !self.is_editable() || self.blocks().get(block)?.synced().is_none() {
            return None;
        }
        let whole = self.subtree(block);
        let insert: Vec<_> = self.blocks()[whole.start + 1..whole.end]
            .iter()
            .map(|block| Block {
                // The stored blocks stay with the other places.
                id: BlockId::new(),
                depth: block.depth - 1,
                ..block.clone()
            })
            .collect();
        let mut progress = Progress::default();
        self.apply(
            &mut progress,
            Operation::Blocks {
                start: whole.start,
                remove: whole.len(),
                insert,
            },
        );
        let after = Selection::cursor(Position::new(whole.start, 0));
        self.finish(progress, selection, after, EditKind::Other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RichText, plain_text};

    fn two_places() -> Document {
        let mut document = Document::new(vec![
            Block::paragraph("one"),
            Block::paragraph("two"),
            Block::paragraph("end"),
        ]);
        document
            .make_synced(&[0, 1], SyncId::new(), Selection::default())
            .unwrap();
        document.duplicate(&[0], Selection::default()).unwrap();
        document
    }

    fn type_at(document: &mut Document, block: usize, text: &str) -> Edit {
        let at = Position::new(block, 0);
        document
            .replace(
                &(at..at),
                vec![RichText::from(text)],
                Selection::cursor(at),
                EditKind::Typing,
            )
            .unwrap()
    }

    #[test]
    fn typing_in_one_place_shows_in_the_other() {
        let mut document = two_places();
        let before = document.blocks().to_vec();
        assert_eq!(plain_text(&before), "one\ntwo\none\ntwo\nend");
        let edit = type_at(&mut document, 4, "X");
        assert_eq!(plain_text(document.blocks()), "Xone\ntwo\nXone\ntwo\nend");
        assert_eq!(edit.selection.head, Position::new(4, 1));
        document.undo();
        assert_eq!(document.blocks(), before);
        document.redo();
        assert_eq!(plain_text(document.blocks()), "Xone\ntwo\nXone\ntwo\nend");
    }

    #[test]
    fn new_and_removed_lines_show_in_the_other_place() {
        let mut document = two_places();
        let before = document.blocks().to_vec();
        // The cursor is in the second place, and stays there.
        let at = Position::new(5, 3);
        let edit = document.split(Selection::cursor(at)).unwrap();
        type_at(&mut document, edit.selection.head.block, "new");
        assert_eq!(
            plain_text(document.blocks()),
            "one\ntwo\nnew\none\ntwo\nnew\nend"
        );
        assert_eq!(edit.selection.head, Position::new(7, 0));
        document.delete_blocks(&[3], Selection::default()).unwrap();
        document.delete_blocks(&[5], Selection::default()).unwrap();
        assert_eq!(plain_text(document.blocks()), "one\none\nend");
        while document.undo().is_some() {}
        while document.redo().is_some() {}
        assert_eq!(plain_text(document.blocks()), "one\none\nend");
        document.undo();
        document.undo();
        document.undo();
        document.undo();
        assert_eq!(document.blocks(), before);
    }

    #[test]
    fn unsynced_blocks_go_their_own_way() {
        let mut document = two_places();
        document.unsync(3, Selection::default()).unwrap();
        type_at(&mut document, 3, "X");
        assert_eq!(plain_text(document.blocks()), "one\ntwo\nXone\ntwo\nend");
    }

    #[test]
    fn changes_from_another_page_replace_every_place() {
        let mut document = two_places();
        let (_, sync, _) = document.synced().next().unwrap();
        let content = document.synced_content(sync).unwrap();
        assert_eq!(plain_text(&content), "one\ntwo");
        assert!(!document.update_synced(sync, &content));
        assert!(document.update_synced(sync, &[Block::paragraph("new")]));
        assert_eq!(plain_text(document.blocks()), "new\nnew\nend");
        assert!(!document.has_history());
    }

    #[test]
    fn an_old_version_comes_back_without_syncing_and_can_be_undone() {
        let synced = two_places().blocks().to_vec();
        let plain = plain_text(&synced);
        let mut now = Document::new(vec![Block::paragraph("now")]);
        let before = now.blocks().to_vec();
        let start = Selection::cursor(Position::new(0, 0));
        now.replace_all(synced, start).unwrap();
        assert_eq!(plain_text(now.blocks()), plain);
        assert!(now.synced().next().is_none());
        now.undo().unwrap();
        assert_eq!(now.blocks(), before);
    }
}
