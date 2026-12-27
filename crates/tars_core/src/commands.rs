//! Edits that know about kinds of blocks and nesting. Each is one undo step.

use std::{collections::HashSet, ops::Range, sync::Arc};

use crate::{
    Block, BlockId, BlockKind, Document, Edit, EditKind, MediaKind, Mention, PageId, PageRole,
    Position, RichText, Selection, StoredFile, Style, SyncRole, TextKind, Tint,
    document::{Operation, Progress},
    shortcut::Shortcut,
    structure::SHARE,
    tables::new_table,
};

/// A block that a menu or shortcut can make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewBlock {
    Text(TextKind),
    Divider,
    Page {
        page: PageId,
        title: Arc<str>,
        role: PageRole,
    },
    /// Any other block, with what is inside it.
    Blocks(Vec<Block>),
}

impl NewBlock {
    /// A table like the one Notion starts with.
    pub fn table() -> Self {
        Self::Blocks(new_table(3, 2))
    }

    pub fn columns(count: usize) -> Self {
        let mut blocks = vec![Block::new(BlockKind::Columns)];
        for _ in 0..count.max(2) {
            blocks.push(Block::new(BlockKind::Column { share: SHARE }).at_depth(1));
            blocks.push(Block::paragraph("").at_depth(2));
        }
        Self::Blocks(blocks)
    }

    pub fn of(kind: BlockKind) -> Self {
        Self::Blocks(vec![Block::new(kind)])
    }
}

/// What was copied: a piece of one line, or whole blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fragment {
    Text(RichText),
    Blocks(Vec<Block>),
}

impl Document {
    /// Where a block goes when it is added right after `block`, and how deep.
    /// It never lands inside a closed toggle, where it would not be seen.
    pub(crate) fn place_after(&self, block: usize) -> (usize, usize) {
        let depth = self.blocks[block].depth;
        if self.blocks[block].is_closed() {
            (self.subtree(block).end, depth)
        } else {
            (block + 1, depth + usize::from(self.has_children(block)))
        }
    }

    fn is_last_child(&self, block: usize) -> bool {
        self.can_outdent(block) && self.next_sibling(block).is_none()
    }

    fn set_text_kind(&mut self, progress: &mut Progress, block: usize, to: &TextKind) {
        self.change_block(progress, block, |block| turn_into(block, to));
    }

    /// Moves blocks and everything inside them one level in or out.
    fn shift(&mut self, progress: &mut Progress, blocks: Range<usize>, deeper: bool) {
        let insert: Vec<_> = self.blocks[blocks.clone()]
            .iter()
            .map(|block| {
                let depth = if deeper {
                    block.depth + 1
                } else {
                    block.depth.saturating_sub(1)
                };
                block.clone().at_depth(depth)
            })
            .collect();
        self.apply(
            progress,
            Operation::Blocks {
                start: blocks.start,
                remove: insert.len(),
                insert,
            },
        );
    }

    // Typing

    /// What Enter does.
    pub fn split(&mut self, selection: Selection) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let range = self.clamp_range(&selection.range());
        let mut progress = Progress::default();
        self.text(range.end.block)?;
        self.text(range.start.block)?;
        let at = self.remove(&mut progress, &range);
        let kind = self.blocks[at.block].text_kind()?.clone();
        if kind.keeps_lines() {
            return self.split_line(progress, at, &kind, selection);
        }
        let done = |document: &mut Self, progress, after| {
            document.finish(
                progress,
                selection,
                Selection::cursor(after),
                EditKind::Other,
            )
        };

        let length = self.len_of(at.block);
        if length == 0 && range.start == range.end {
            // Enter in an empty item leaves the list, one level at a time.
            if self.can_outdent(at.block) && (kind.is_list() || self.is_last_child(at.block)) {
                let whole = self.subtree(at.block);
                self.shift(&mut progress, whole, false);
                return done(self, progress, at);
            }
            if kind != TextKind::Paragraph {
                self.set_text_kind(&mut progress, at.block, &TextKind::Paragraph);
                return done(self, progress, at);
            }
        }

        let tint = self.blocks[at.block].tint.filter(|_| kind.is_list());
        let depth = self.blocks[at.block].depth;
        if at.offset == 0 && length > 0 {
            // The text keeps its block, so links to it still work.
            let mut above = Block::text_block(kind.next_item(), "").at_depth(depth);
            above.tint = tint;
            self.insert_blocks(&mut progress, at.block, vec![above]);
            return done(self, progress, Position::new(at.block + 1, 0));
        }

        let at_end = at.offset == length;
        let (index, new_depth, new_kind) = match &kind {
            TextKind::Toggle { open: true }
            | TextKind::ToggleHeading { open: true, .. }
            | TextKind::Callout { .. } => (at.block + 1, depth + 1, TextKind::Paragraph),
            TextKind::Toggle { open: false } | TextKind::ToggleHeading { open: false, .. } => {
                (self.subtree(at.block).end, depth, kind.next_item())
            }
            TextKind::Paragraph
            | TextKind::Heading(_)
            | TextKind::Bullet
            | TextKind::Number
            | TextKind::ToDo { .. }
            | TextKind::Quote
            | TextKind::Code { .. }
            | TextKind::Cell(_)
            | TextKind::Caption => {
                if at_end && self.has_children(at.block) {
                    let child = self.blocks[at.block + 1].text_kind();
                    let kind = child.map_or_else(TextKind::default, TextKind::next_item);
                    (at.block + 1, depth + 1, kind)
                } else if at_end || kind.is_list() {
                    (at.block + 1, depth, kind.next_item())
                } else {
                    (at.block + 1, depth, kind)
                }
            }
        };
        let tail = self.cut_tail(&mut progress, at);
        let mut block = Block::text_block(new_kind, tail).at_depth(new_depth);
        block.tint = tint;
        self.insert_blocks(&mut progress, index, vec![block]);
        done(self, progress, Position::new(index, 0))
    }

    /// Enter in text that keeps its lines together.
    fn split_line(
        &mut self,
        mut progress: Progress,
        at: Position,
        kind: &TextKind,
        selection: Selection,
    ) -> Option<Edit> {
        if *kind == TextKind::Caption {
            // A caption is one line, so writing goes on below.
            let owner = self.parent(at.block)?;
            let (index, depth) = (self.subtree(owner).end, self.blocks[owner].depth);
            self.insert_blocks(
                &mut progress,
                index,
                vec![Block::paragraph("").at_depth(depth)],
            );
            let after = Selection::cursor(Position::new(index, 0));
            return self.finish(progress, selection, after, EditKind::Other);
        }
        let mut line = String::from("\n");
        if matches!(kind, TextKind::Code { .. }) {
            // Code goes on with the same indent.
            let above = &self.text(at.block)?.as_str()[..at.offset];
            let above = &above[above.rfind('\n').map_or(0, |end| end + 1)..];
            let indent = above.trim_start_matches([' ', '\t']).len();
            line.push_str(&above[..above.len() - indent]);
        }
        let after = Position::new(at.block, at.offset + line.len());
        self.insert_text(&mut progress, at, line.as_str().into());
        self.finish(
            progress,
            selection,
            Selection::cursor(after),
            EditKind::Other,
        )
    }

    /// What Backspace does at the start of a block.
    pub fn delete_at_start(&mut self, block: usize) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let cursor = Position::new(block, 0);
        let selection = Selection::cursor(cursor);
        let kind = self.blocks.get(block)?.text_kind()?;
        let mut progress = Progress::default();
        if kind.is_part() {
            if *kind != TextKind::Caption || self.len_of(block) > 0 {
                return None;
            }
            self.remove_blocks(&mut progress, block..block + 1);
        } else if *kind != TextKind::Paragraph {
            self.set_text_kind(&mut progress, block, &TextKind::Paragraph);
        } else if self.is_last_child(block) {
            let whole = self.subtree(block);
            self.shift(&mut progress, whole, false);
        } else {
            let above = self.shown_before(block)?;
            if self.frame(above) != self.frame(block) || self.blocks[above].is_frame() {
                return self.remove_empty(block, above, selection);
            }
            return self.join(above, block, selection);
        }
        self.finish(progress, selection, selection, EditKind::Other)
    }

    /// What Delete does at the end of a block.
    pub fn delete_at_end(&mut self, block: usize) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let selection = Selection::cursor(Position::new(block, self.len_of(block)));
        let below = self.shown_after(block)?;
        if self.frame(block) != self.frame(below)
            || self.blocks[below].is_frame()
            || !self.blocks[below].accepts_children() && self.has_children(below)
        {
            return self.remove_empty(block, below, selection);
        }
        self.join(block, below, selection)
    }

    /// Removes a block without text that is beside a table, column or synced
    /// block. Text never joins across their edges.
    fn remove_empty(&mut self, block: usize, next_to: usize, selection: Selection) -> Option<Edit> {
        if self.len_of(block) > 0 || self.blocks[block].is_part() || self.has_children(block) {
            return None;
        }
        // The only block there stays, so there is always somewhere to type.
        let around = self.parent(block);
        let is_alone = self.next_sibling(block).is_none() && self.previous_sibling(block).is_none();
        if is_alone
            && around
                .is_none_or(|around| matches!(self.blocks[around].kind, BlockKind::Synced { .. }))
        {
            return None;
        }
        let near = self.nearest_text(Position::new(next_to, self.len_of(next_to)));
        let near = if next_to > block && self.text(next_to).is_none() {
            self.next_text(block)
                .map_or(near, |next| Position::new(next, 0))
        } else {
            near
        };
        let mut progress = Progress::default();
        self.remove_blocks(&mut progress, block..block + 1);
        let moved = near.block - usize::from(near.block > block);
        let after = Selection::cursor(Position::new(moved, near.offset));
        self.finish(progress, selection, after, EditKind::Deleting)
    }

    /// Adds the text of `second` to `first`, or removes the one without text.
    fn join(&mut self, first: usize, second: usize, selection: Selection) -> Option<Edit> {
        let mut progress = Progress::default();
        let end = Position::new(first, self.len_of(first));
        let after = match (self.text(first), self.text(second).cloned()) {
            (None, _) => {
                self.remove_blocks(&mut progress, first..first + 1);
                Position::new(second - 1, 0)
            }
            (Some(_), None) => {
                self.remove_blocks(&mut progress, second..second + 1);
                end
            }
            (Some(text), Some(_))
                if text.is_empty()
                    && second == first + 1
                    && self.blocks[first].text_kind() == Some(&TextKind::Paragraph) =>
            {
                self.remove_blocks(&mut progress, first..first + 1);
                Position::new(first, 0)
            }
            (Some(_), Some(tail)) => {
                // Hidden blocks may be in between, and must not swallow these.
                if self.blocks[first].is_closed() && self.has_children(second) {
                    let inside = second + 1..self.subtree(second).end;
                    self.shift(&mut progress, inside, false);
                }
                self.insert_text(&mut progress, end, tail);
                self.remove_blocks(&mut progress, second..second + 1);
                end
            }
        };
        let after = Selection::cursor(after);
        self.finish(progress, selection, after, EditKind::Deleting)
    }

    /// Turns Markdown that was just typed into what it means.
    pub fn apply_shortcut(&mut self, block: usize, shortcut: Shortcut) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let at = |offset| Position::new(block, offset);
        match shortcut {
            Shortcut::Block { typed, new } => {
                self.insert_new(&(at(0)..at(typed)), new, Selection::cursor(at(typed)))
            }
            Shortcut::Equation { start, source } => {
                let mention = Mention::Equation {
                    source: self.text(block)?.as_str()[source.clone()].into(),
                };
                let end = source.end + (source.start - start);
                let with = RichText::mention(mention, &Style::default());
                let after = Selection::cursor(at(start + with.len()));
                let mut progress = Progress::default();
                self.apply(
                    &mut progress,
                    Operation::Text {
                        block,
                        range: start..end,
                        with,
                    },
                );
                self.finish(progress, Selection::cursor(at(end)), after, EditKind::Other)
            }
            Shortcut::Mark { start, text, mark } => {
                let selection = Selection::cursor(at(text.end + (text.start - start)));
                let mut styled = self.text(block)?.slice(text.clone());
                styled = styled.restyled(|style| style.marks.set(mark, true));
                let after = Selection::cursor(at(start + text.len()));
                let mut progress = Progress::default();
                self.apply(
                    &mut progress,
                    Operation::Text {
                        block,
                        range: start..selection.head.offset,
                        with: styled,
                    },
                );
                self.finish(progress, selection, after, EditKind::Other)
            }
        }
    }

    // Making blocks

    /// Replaces `typed`, such as `/todo`, with a new block. An empty block
    /// becomes the new one. Otherwise it goes below.
    pub fn insert_new(
        &mut self,
        typed: &Range<Position>,
        new: NewBlock,
        selection: Selection,
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let typed = self.clamp_range(typed);
        self.text(typed.start.block)?;
        self.text(typed.end.block)?;
        let mut progress = Progress::default();
        let at = self.remove(&mut progress, &typed);
        let empty = self.len_of(at.block) == 0;
        let is_shortcut = typed.start.offset == 0 && !empty && matches!(new, NewBlock::Text(_));
        let after = match new {
            // Typing `# ` in front of text turns that text into a heading.
            NewBlock::Text(kind) if empty || is_shortcut => {
                self.set_text_kind(&mut progress, at.block, &kind);
                Position::new(at.block, 0)
            }
            NewBlock::Text(kind) => {
                let (index, depth) = self.place_after(at.block);
                let block = Block::text_block(kind, "").at_depth(depth);
                self.insert_blocks(&mut progress, index, vec![block]);
                Position::new(index, 0)
            }
            NewBlock::Divider | NewBlock::Page { .. } => {
                let (index, depth) = self.place_after(at.block);
                let line = match new {
                    NewBlock::Page { page, title, role } => Block::page(page, title, role),
                    NewBlock::Divider | NewBlock::Text(_) | NewBlock::Blocks(_) => Block::divider(),
                };
                let line = line.at_depth(depth);
                if empty && !self.has_children(at.block) {
                    // The empty block moves below the new one.
                    self.insert_blocks(&mut progress, at.block, vec![line]);
                    self.set_text_kind(&mut progress, at.block + 1, &TextKind::Paragraph);
                    Position::new(at.block + 1, 0)
                } else {
                    let below = Block::paragraph("").at_depth(depth);
                    self.insert_blocks(&mut progress, index, vec![line, below]);
                    Position::new(index + 1, 0)
                }
            }
            NewBlock::Blocks(blocks) => {
                let (mut index, mut depth) = self.place_after(at.block);
                let frame = self.unit(at.block);
                if frame != at.block {
                    // It goes below the table that the cursor is in.
                    (index, depth) = (self.subtree(frame).end, self.blocks[frame].depth);
                } else if empty && !self.has_children(at.block) {
                    self.remove_blocks(&mut progress, at.block..at.block + 1);
                    index = at.block;
                }
                let count = blocks.len();
                let first_text = blocks.iter().position(|block| block.text().is_some());
                let blocks = blocks
                    .into_iter()
                    .map(|block| {
                        let inside = block.depth;
                        block.at_depth(depth + inside)
                    })
                    .collect();
                self.insert_blocks(&mut progress, index, blocks);
                let below = index + count;
                // There is always a line to go on writing.
                if below == self.blocks.len() || self.blocks[below].depth < depth {
                    self.insert_blocks(
                        &mut progress,
                        below,
                        vec![Block::paragraph("").at_depth(depth)],
                    );
                }
                Position::new(first_text.map_or(below, |text| index + text), 0)
            }
        };
        self.finish(
            progress,
            selection,
            Selection::cursor(after),
            EditKind::Other,
        )
    }

    /// Adds an empty paragraph above or below a block.
    pub fn insert_beside(
        &mut self,
        block: usize,
        above: bool,
        selection: Selection,
    ) -> Option<Edit> {
        if !self.is_editable() || block >= self.blocks.len() {
            return None;
        }
        let (index, depth) = if above {
            (block, self.blocks[block].depth)
        } else {
            self.place_after(block)
        };
        let block = self.unit(block);
        let (index, depth) = if self.blocks[block].accepts_children() {
            (index, depth)
        } else if above {
            (block, self.blocks[block].depth)
        } else {
            (self.subtree(block).end, self.blocks[block].depth)
        };
        let mut progress = Progress::default();
        let new = Block::paragraph("").at_depth(depth);
        self.insert_blocks(&mut progress, index, vec![new]);
        let after = Selection::cursor(Position::new(index, 0));
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// Adds blocks above or below another one, as deep as it is. At the edge of
    /// the page they are not inside anything.
    pub fn insert_near(
        &mut self,
        block: usize,
        above: bool,
        is_edge: bool,
        blocks: Vec<Block>,
        selection: Selection,
    ) -> Option<Edit> {
        if !self.is_editable() || block >= self.blocks.len() || blocks.is_empty() {
            return None;
        }
        let (index, depth) = match (is_edge, above) {
            (true, true) => (0, 0),
            (true, false) => (self.blocks.len(), 0),
            (false, true) => (block, self.blocks[block].depth),
            (false, false) => (self.subtree(block).end, self.blocks[block].depth),
        };
        let count = blocks.len();
        let blocks = blocks.into_iter().map(|block| {
            let deep = block.depth + depth;
            block.at_depth(deep)
        });
        let mut progress = Progress::default();
        self.insert_blocks(&mut progress, index, blocks.collect());
        // What was selected stays selected.
        let moved = |at: Position| {
            let is_after = at.block >= index;
            Position::new(at.block + if is_after { count } else { 0 }, at.offset)
        };
        let after = Selection {
            anchor: moved(selection.anchor),
            head: moved(selection.head),
        };
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// Replaces a range with what was copied.
    pub fn paste(
        &mut self,
        range: &Range<Position>,
        fragment: Fragment,
        selection: Selection,
    ) -> Option<Edit> {
        let mut blocks = match fragment {
            Fragment::Text(text) => {
                return self.replace(range, vec![text], selection, EditKind::Other);
            }
            Fragment::Blocks(blocks) if blocks.is_empty() => return None,
            Fragment::Blocks(blocks) => blocks,
        };
        if !self.is_editable() {
            return None;
        }
        let range = self.clamp_range(range);
        self.text(range.start.block)?;
        self.text(range.end.block)?;
        for block in &mut blocks {
            // The same text can be pasted twice.
            block.id = BlockId::new();
        }
        if self.keeps_lines(range.start.block) {
            let lines = blocks
                .iter()
                .filter_map(|block| block.text().cloned())
                .collect();
            return self.replace(&range, lines, selection, EditKind::Other);
        }
        let mut progress = Progress::default();
        let at = self.remove(&mut progress, &range);
        self.link_repeated_pages(&mut blocks);
        let mut blocks = self.refresh_synced(blocks);
        let top = blocks.iter().map(|block| block.depth).min().unwrap_or(0);

        let is_plain = |block: &Block| block.text_kind() == Some(&TextKind::Paragraph);
        let replaces = self.len_of(at.block) == 0
            && is_plain(&self.blocks[at.block])
            && !self.has_children(at.block);
        let tail = self.cut_tail(&mut progress, at);
        let (mut index, depth) = self.place_after(at.block);
        let depth = if replaces {
            self.blocks[at.block].depth
        } else {
            depth
        };
        for block in &mut blocks {
            block.depth = block.depth - top + depth;
        }
        if replaces {
            self.remove_blocks(&mut progress, at.block..at.block + 1);
            index = at.block;
        } else if is_plain(&blocks[0]) {
            let first = blocks.remove(0);
            if let BlockKind::Text { text, .. } = first.kind {
                self.insert_text(&mut progress, at, text);
            }
        }

        let mut after = Position::new(index + blocks.len(), 0);
        match blocks.last_mut() {
            None => {
                after = Position::new(at.block, self.len_of(at.block));
                self.insert_text(&mut progress, after, tail);
            }
            Some(last) => {
                // Text after the cursor continues the last line, if that is plain.
                let joins = tail.is_empty() || is_plain(last);
                match last.text_mut().filter(|_| joins) {
                    Some(text) => {
                        after = Position::new(after.block - 1, text.len());
                        text.append(&tail);
                    }
                    None => blocks.push(Block::paragraph(tail).at_depth(depth)),
                }
                self.insert_blocks(&mut progress, index, blocks);
            }
        }
        self.finish(
            progress,
            selection,
            Selection::cursor(after),
            EditKind::Other,
        )
    }

    /// Copies of synced blocks show what the page has now, not what was copied.
    fn refresh_synced(&self, blocks: Vec<Block>) -> Vec<Block> {
        let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
        let mut originals: HashSet<_> = self
            .synced()
            .filter(|(.., role)| *role == SyncRole::Original)
            .map(|(_, sync, _)| sync)
            .collect();
        // Blocks deeper than this were replaced.
        let mut inside: Option<usize> = None;
        for mut block in blocks {
            if inside.is_some_and(|depth| block.depth > depth) {
                continue;
            }
            inside = None;
            let mut content = None;
            if let BlockKind::Synced { sync, role } = &mut block.kind {
                if *role == SyncRole::Original && !originals.insert(*sync) {
                    *role = SyncRole::Copy;
                }
                content = self.synced_content(*sync);
            }
            let depth = block.depth;
            out.push(block);
            if let Some(content) = content {
                inside = Some(depth);
                out.extend(content.into_iter().map(|mut block| {
                    block.id = BlockId::new();
                    block.link_sub_page();
                    let inside = block.depth;
                    block.at_depth(depth + 1 + inside)
                }));
            }
        }
        out
    }

    /// A page can only live in one place, so copies of it become links.
    fn link_repeated_pages(&self, blocks: &mut [Block]) {
        let mut living: HashSet<PageId> = self.blocks.iter().filter_map(Block::sub_page).collect();
        for block in blocks {
            if block.sub_page().is_some_and(|page| !living.insert(page)) {
                block.link_sub_page();
            }
        }
    }

    /// Turns blocks into pages inside this one. `create` makes each page from
    /// its title and content.
    pub fn turn_into_pages(
        &mut self,
        blocks: &[usize],
        selection: Selection,
        mut create: impl FnMut(&str, Vec<Block>) -> Option<PageId>,
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let mut progress = Progress::default();
        let mut first = None;
        for whole in self.whole_blocks(blocks).into_iter().rev() {
            let Some(text) = self.text(whole.start) else {
                continue;
            };
            let title = text.to_text().replace('\n', " ").trim().to_owned();
            let inside = self.blocks[whole.start + 1..whole.end].to_vec();
            let Some(page) = create(&title, inside) else {
                continue;
            };
            let depth = self.blocks[whole.start].depth;
            let block = Block::page(page, title, PageRole::SubPage).at_depth(depth);
            first = Some(whole.start);
            self.apply(
                &mut progress,
                Operation::Blocks {
                    start: whole.start,
                    remove: whole.len(),
                    insert: vec![block],
                },
            );
        }
        let after = Selection::cursor(Position::new(first?, 0));
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// Replaces a table with a database that is shown whole. The owner makes the
    /// page with the text of the table.
    pub fn turn_into_database(
        &mut self,
        table: BlockId,
        page: PageId,
        selection: Selection,
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let start = self.index_of(table)?;
        self.table(start)?;
        let whole = self.whole_blocks(&[start]).pop()?;
        let block = Block::page(page, "New database", PageRole::Inline);
        let mut progress = Progress::default();
        self.apply(
            &mut progress,
            Operation::Blocks {
                start: whole.start,
                remove: whole.len(),
                insert: vec![block.at_depth(self.blocks[start].depth)],
            },
        );
        let after = Selection::cursor(Position::new(start, 0));
        self.finish(progress, selection, after, EditKind::Other)
    }

    // Changing whole blocks

    fn change_blocks(
        &mut self,
        blocks: &[usize],
        selection: Selection,
        change: impl Fn(&mut Block),
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let mut progress = Progress::default();
        for block in blocks {
            self.change_block(&mut progress, *block, &change);
        }
        self.finish(progress, selection, selection, EditKind::Other)
    }

    /// Turns blocks into another kind. Their text and nesting stay.
    pub fn turn_into(
        &mut self,
        blocks: &[usize],
        to: &TextKind,
        selection: Selection,
    ) -> Option<Edit> {
        self.change_blocks(blocks, selection, |block| turn_into(block, to))
    }

    pub fn set_tint(
        &mut self,
        blocks: &[usize],
        tint: Option<Tint>,
        selection: Selection,
    ) -> Option<Edit> {
        self.change_blocks(blocks, selection, |block| block.tint = tint)
    }

    /// Changes the style of all the text in some blocks.
    pub fn restyle_blocks(
        &mut self,
        blocks: &[usize],
        selection: Selection,
        change: impl Fn(&mut Style),
    ) -> Option<Edit> {
        self.change_blocks(blocks, selection, |block| {
            if let Some(text) = block.text_mut() {
                *text = text.restyled(&change);
            }
        })
    }

    /// Goes to the caption under a picture, an embed or code. Makes one first
    /// if there is none.
    pub fn add_caption(&mut self, block: usize, selection: Selection) -> Option<Edit> {
        if !self.is_editable() || !self.blocks.get(block)?.has_caption() {
            return None;
        }
        let mut progress = Progress::default();
        if self.caption(block).is_none() {
            let depth = self.blocks[block].depth + 1;
            let caption = Block::text_block(TextKind::Caption, "").at_depth(depth);
            self.insert_blocks(&mut progress, block + 1, vec![caption]);
        }
        let after = Selection::cursor(Position::new(block + 1, usize::MAX));
        let after = Selection::cursor(self.clamp(after.head));
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// The caption under a block.
    pub fn caption(&self, block: usize) -> Option<usize> {
        let below = self.blocks.get(block + 1)?;
        (below.text_kind() == Some(&TextKind::Caption) && below.depth > self.blocks[block].depth)
            .then_some(block + 1)
    }

    /// Changes what one block is, such as the size of its picture. The new kind
    /// must hold the same things inside it as the old one.
    pub fn change_kind(
        &mut self,
        block: usize,
        selection: Selection,
        change: impl Fn(&mut BlockKind),
    ) -> Option<Edit> {
        self.change_blocks(&[block], selection, |block| change(&mut block.kind))
    }

    /// Puts a new picture of a drawing in its block. Without one there is
    /// nothing on the drawing, and the block goes away.
    pub fn set_drawing(
        &mut self,
        id: BlockId,
        file: Option<&StoredFile>,
        selection: Selection,
    ) -> Option<Edit> {
        let block = self.index_of(id)?;
        let Some(file) = file else {
            return self.delete_blocks(&[block], selection);
        };
        self.change_kind(block, selection, |kind| {
            if let BlockKind::Media(media) = kind {
                media.kind = MediaKind::Image;
                media.file = Some(file.clone());
                media.crop = None;
                media.from = None;
            }
        })
    }

    pub fn set_icon(&mut self, block: usize, new: &str, selection: Selection) -> Option<Edit> {
        self.change_blocks(&[block], selection, |block| {
            if let Some(TextKind::Callout { icon }) = block.text_kind_mut() {
                *icon = new.into();
            }
        })
    }

    /// Ticks or unticks to-dos. With `sort`, ticked ones go below the others in
    /// the same list.
    pub fn set_checked(
        &mut self,
        blocks: &[usize],
        checked: bool,
        sort: bool,
        selection: Selection,
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let is_to_do = |document: &Self, block: usize| {
            matches!(
                document.blocks[block].text_kind(),
                Some(TextKind::ToDo { .. })
            )
        };
        let mut progress = Progress::default();
        let ids = self.selection_ids(selection);
        let blocks: Vec<_> = blocks
            .iter()
            .filter(|block| is_to_do(self, **block))
            .map(|block| self.blocks[*block].id)
            .collect();
        for id in blocks {
            let Some(block) = self.index_of(id) else {
                continue;
            };
            let old = self.blocks[block].text_kind().cloned();
            self.change_block(&mut progress, block, |block| {
                if let Some(TextKind::ToDo { checked: slot }) = block.text_kind_mut() {
                    *slot = checked;
                }
            });
            if !sort || self.blocks[block].text_kind() == old.as_ref() {
                continue;
            }
            // It goes after the last open to-do in this list, whichever way it changed.
            let first = std::iter::successors(Some(block), |block| self.previous_sibling(*block))
                .take_while(|block| is_to_do(self, *block))
                .last()
                .unwrap_or(block);
            let target = std::iter::successors(Some(first), |block| self.next_sibling(*block))
                .take_while(|block| is_to_do(self, *block))
                .filter(|other| {
                    *other != block
                        && self.blocks[*other].text_kind()
                            == Some(&TextKind::ToDo { checked: false })
                })
                .last()
                .map_or(first, |last| self.subtree(last).end);
            let depth = self.blocks[block].depth;
            let whole = self.subtree(block);
            self.move_whole(&mut progress, &[whole], target, depth);
        }
        let after = self.selection_from_ids(ids, selection);
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// Moves blocks into the one above them.
    pub fn indent(&mut self, blocks: &[usize], selection: Selection) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let mut progress = Progress::default();
        for whole in self.whole_blocks(blocks) {
            let Some(parent) = self.previous_sibling(whole.start).filter(|above| {
                let above = &self.blocks[*above];
                above.accepts_children() && !above.is_frame()
            }) else {
                continue;
            };
            self.set_open(parent, true);
            self.shift(&mut progress, whole, true);
        }
        self.finish(progress, selection, selection, EditKind::Other)
    }

    /// Moves blocks out of the one they are in.
    pub fn outdent(&mut self, blocks: &[usize], selection: Selection) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let mut progress = Progress::default();
        for whole in self.whole_blocks(blocks) {
            if self.can_outdent(whole.start) {
                self.shift(&mut progress, whole, false);
            }
        }
        self.finish(progress, selection, selection, EditKind::Other)
    }

    pub fn delete_blocks(&mut self, blocks: &[usize], selection: Selection) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let whole = self.whole_blocks(blocks);
        let first = whole.first()?.start;
        let mut progress = Progress::default();
        for range in whole.into_iter().rev() {
            self.remove_blocks(&mut progress, range);
        }
        let after = Selection::cursor(Position::new(first, 0));
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// Copies blocks to just below the last of them. Also returns the IDs of
    /// the copies.
    pub fn duplicate(
        &mut self,
        blocks: &[usize],
        selection: Selection,
    ) -> Option<(Edit, Vec<BlockId>)> {
        let whole = self.whole_blocks(blocks);
        let gap = whole.last()?.end;
        let depth = self.blocks[whole.last()?.start].depth;
        self.copy_to(blocks, gap, depth, selection)
    }

    /// Copies blocks to just before `gap`.
    pub fn copy_to(
        &mut self,
        blocks: &[usize],
        gap: usize,
        depth: usize,
        selection: Selection,
    ) -> Option<(Edit, Vec<BlockId>)> {
        let mut copies = Vec::new();
        for whole in self.whole_blocks(blocks) {
            let top = self.blocks[whole.start].depth;
            copies.extend(self.blocks[whole].iter().map(|block| Block {
                depth: block.depth - top,
                ..block.clone()
            }));
        }
        self.insert_copies(copies, gap, depth, selection)
    }

    /// Adds copied blocks below a block, without joining any text.
    pub fn paste_below(
        &mut self,
        block: usize,
        mut blocks: Vec<Block>,
        selection: Selection,
    ) -> Option<(Edit, Vec<BlockId>)> {
        let top = blocks.iter().map(|block| block.depth).min()?;
        for block in &mut blocks {
            block.depth -= top;
        }
        let gap = self.subtree(block).end;
        self.insert_copies(blocks, gap, self.blocks[block].depth, selection)
    }

    /// Adds blocks with new IDs, and returns the IDs of the outermost ones.
    fn insert_copies(
        &mut self,
        mut blocks: Vec<Block>,
        gap: usize,
        depth: usize,
        selection: Selection,
    ) -> Option<(Edit, Vec<BlockId>)> {
        if !self.is_editable() {
            return None;
        }
        self.link_repeated_pages(&mut blocks);
        let mut blocks = self.refresh_synced(blocks);
        let mut tops = Vec::new();
        for (index, block) in blocks.iter_mut().enumerate() {
            block.id = BlockId::new();
            if block.depth == 0 {
                tops.push(index);
            }
            block.depth += depth;
        }
        let last = *tops.last()?;
        let ids = tops.iter().map(|top| blocks[*top].id).collect();
        let after = Selection::cursor(if blocks[last].text().is_some() {
            Position::new(gap + last, blocks[last].text().map_or(0, RichText::len))
        } else {
            let inside = blocks[last..]
                .iter()
                .position(|block| block.text().is_some());
            Position::new(gap + last + inside.unwrap_or(0), 0)
        });
        let mut progress = Progress::default();
        self.insert_blocks(&mut progress, gap, blocks);
        let edit = self.finish(progress, selection, after, EditKind::Other)?;
        Some((edit, ids))
    }

    /// Moves blocks to just before `gap`.
    pub fn move_blocks(
        &mut self,
        blocks: &[usize],
        gap: usize,
        depth: usize,
        selection: Selection,
    ) -> Option<Edit> {
        if !self.is_editable() {
            return None;
        }
        let whole = self.whole_blocks(blocks);
        let ids = self.selection_ids(selection);
        let mut progress = Progress::default();
        self.move_whole(&mut progress, &whole, gap, depth);
        let after = self.selection_from_ids(ids, selection);
        self.finish(progress, selection, after, EditKind::Other)
    }

    /// Moves blocks past the one above or below, or out of the block they are
    /// in when they are already first or last.
    pub fn move_by_one(
        &mut self,
        blocks: &[usize],
        down: bool,
        selection: Selection,
    ) -> Option<Edit> {
        let whole = self.whole_blocks(blocks);
        let (first, last) = (whole.first()?.start, whole.last()?.start);
        let edge = if down { last } else { first };
        let sibling = if down {
            self.next_sibling(edge)
        } else {
            self.previous_sibling(edge)
        };
        let target = sibling.or_else(|| self.unit_around(edge))?;
        let gap = if down {
            self.subtree(target).end
        } else {
            target
        };
        self.move_blocks(blocks, gap, self.blocks[target].depth, selection)
    }

    fn move_whole(
        &mut self,
        progress: &mut Progress,
        whole: &[Range<usize>],
        gap: usize,
        depth: usize,
    ) {
        let (Some(first), Some(last)) = (whole.first(), whole.last()) else {
            return;
        };
        let gap = gap.min(self.blocks.len());
        if whole
            .iter()
            .any(|range| range.start < gap && gap < range.end)
        {
            // A block can't go inside itself.
            return;
        }
        let region = first.start.min(gap)..last.end.max(gap);
        let staying = |index: &usize| !whole.iter().any(|range| range.contains(index));
        let mut order: Vec<Block> = Vec::with_capacity(region.len());
        let keep = |index: usize| self.blocks[index].clone();
        order.extend((region.start..gap).filter(staying).map(keep));
        for range in whole {
            let top = self.blocks[range.start].depth;
            order.extend(self.blocks[range.clone()].iter().map(|block| {
                let inside = block.depth - top;
                block.clone().at_depth(depth + inside)
            }));
        }
        order.extend((gap..region.end).filter(staying).map(keep));
        if order != self.blocks[region.clone()] {
            self.apply(
                progress,
                Operation::Blocks {
                    start: region.start,
                    remove: order.len(),
                    insert: order,
                },
            );
        }
    }

    // Keeping the selection on its blocks while they move

    pub fn index_of(&self, id: BlockId) -> Option<usize> {
        self.blocks.iter().position(|block| block.id == id)
    }

    pub(crate) fn selection_ids(&self, selection: Selection) -> [Option<BlockId>; 2] {
        [selection.anchor, selection.head]
            .map(|position| self.blocks.get(position.block).map(|block| block.id))
    }

    pub(crate) fn selection_from_ids(
        &self,
        ids: [Option<BlockId>; 2],
        old: Selection,
    ) -> Selection {
        let find = |id: Option<BlockId>, old: Position| {
            let block = id.and_then(|id| self.index_of(id)).unwrap_or(old.block);
            Position::new(block, old.offset)
        };
        Selection {
            anchor: find(ids[0], old.anchor),
            head: find(ids[1], old.head),
        }
    }
}

/// Changes what kind of text a block is. Parts of other blocks stay as they are.
fn turn_into(block: &mut Block, to: &TextKind) {
    let BlockKind::Text { kind, text } = &mut block.kind else {
        return;
    };
    if kind.is_same_type(to) || kind.is_part() || to.is_part() {
        return;
    }
    if matches!(to, TextKind::Code { .. }) {
        // Code has no formatting of its own.
        let plain = text.to_text().into_owned();
        *text = plain.as_str().into();
    }
    *kind = to.clone();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Level, Mark, text_for_other_apps};

    const OPEN: TextKind = TextKind::ToDo { checked: false };
    const DONE: TextKind = TextKind::ToDo { checked: true };

    /// A page from lines such as `    - [ ] text`, written as other apps see it.
    fn page(lines: &[&str]) -> Document {
        let blocks = lines
            .iter()
            .map(|line| {
                let text = line.trim_start();
                let depth = (line.len() - text.len()) / 4;
                let (kind, text) = [
                    ("- [ ] ", OPEN),
                    ("- [x] ", DONE),
                    ("- ", TextKind::Bullet),
                    ("# ", TextKind::Heading(Level::One)),
                    ("v ", TextKind::Toggle { open: true }),
                    ("> ", TextKind::Toggle { open: false }),
                ]
                .into_iter()
                .find_map(|(start, kind)| Some((kind, text.strip_prefix(start)?)))
                .unwrap_or((TextKind::Paragraph, text));
                if text == "---" {
                    Block::divider().at_depth(depth)
                } else {
                    Block::text_block(kind, text).at_depth(depth)
                }
            })
            .collect();
        Document::new(blocks)
    }

    fn at(block: usize, offset: usize) -> Position {
        Position::new(block, offset)
    }

    fn cursor(block: usize, offset: usize) -> Selection {
        Selection::cursor(at(block, offset))
    }

    #[track_caller]
    fn assert_page(document: &Document, lines: &[&str]) {
        let text = text_for_other_apps(document.blocks());
        assert_eq!(text.split('\n').collect::<Vec<_>>(), lines);
    }

    #[test]
    fn enter_continues_a_list_and_leaves_it_when_empty() {
        let mut document = page(&["- a", "    - [x] bc"]);
        document.split(cursor(1, 1));
        assert_page(&document, &["- a", "    - [x] b", "    - [ ] c"]);
        document.split(cursor(2, 1));
        document.split(cursor(3, 0));
        assert_eq!(document.blocks()[3].depth, 0);
        document.split(cursor(3, 0));
        assert_eq!(document.blocks()[3].text_kind(), Some(&TextKind::Paragraph));
    }

    #[test]
    fn enter_in_a_toggle_goes_inside_only_when_it_is_open() {
        let mut document = page(&["v a", "    b"]);
        document.split(cursor(0, 1));
        assert_eq!(document.blocks()[1].depth, 1);
        let mut document = page(&["> a", "    hidden", "end"]);
        let edit = document.split(cursor(0, 1)).unwrap();
        assert_eq!(edit.selection, cursor(2, 0));
        assert_eq!(document.blocks()[2].depth, 0);
        assert!(document.blocks()[0].is_closed());
    }

    #[test]
    fn enter_after_a_heading_starts_plain_text() {
        let mut document = page(&["# ab"]);
        document.split(cursor(0, 2));
        assert_page(&document, &["# ab", ""]);
    }

    #[test]
    fn backspace_removes_the_kind_then_the_nesting_then_joins() {
        let mut document = page(&["- a", "    - b"]);
        for lines in [&["- a", "    b"][..], &["- a", "b"][..], &["- ab"][..]] {
            let last = document.blocks().len() - 1;
            document.delete_at_start(last);
            assert_page(&document, lines);
        }
    }

    #[test]
    fn joining_keeps_hidden_blocks_and_removes_dividers() {
        let mut document = page(&["> a", "    hidden", "b", "    c", "---", "d"]);
        document.delete_at_end(0);
        assert_page(&document, &["- ab", "    hidden", "c", "---", "d"]);
        document.delete_at_start(4);
        assert_page(&document, &["- ab", "    hidden", "c", "d"]);
    }

    #[test]
    fn typed_markdown_can_be_undone_on_its_own() {
        let mut document = page(&["# "]);
        document.turn_into(&[0], &TextKind::Paragraph, cursor(0, 0));
        let hash = vec![RichText::from("# ")];
        document.replace(&(at(0, 0)..at(0, 0)), hash, cursor(0, 0), EditKind::Typing);
        let new = NewBlock::Text(TextKind::Heading(Level::One));
        document.apply_shortcut(0, Shortcut::Block { typed: 2, new });
        assert!(matches!(
            document.blocks()[0].text_kind(),
            Some(TextKind::Heading(Level::One))
        ));
        document.undo();
        assert_eq!(document.text(0), Some(&RichText::from("# ")));

        let mut document = page(&["a **b**"]);
        let shortcut = Shortcut::Mark {
            start: 2,
            text: 4..5,
            mark: Mark::Bold,
        };
        let edit = document.apply_shortcut(0, shortcut).unwrap();
        assert_eq!(edit.selection, cursor(0, 3));
        assert_page(&document, &["a b"]);
        assert!(document.has_mark(&(at(0, 2)..at(0, 3)), Mark::Bold));
        document.undo();
        assert_page(&document, &["a **b**"]);
    }

    #[test]
    fn a_new_block_replaces_an_empty_one_or_goes_below() {
        let mut document = page(&["/todo", "text /todo"]);
        let new = || NewBlock::Text(OPEN);
        document.insert_new(&(at(0, 0)..at(0, 5)), new(), cursor(0, 5));
        document.insert_new(&(at(1, 5)..at(1, 10)), new(), cursor(1, 10));
        assert_page(&document, &["- [ ] ", "text ", "- [ ] "]);
        document.insert_new(&(at(2, 0)..at(2, 0)), NewBlock::Divider, cursor(2, 0));
        assert_page(&document, &["- [ ] ", "text ", "---", ""]);
    }

    #[test]
    fn blocks_move_with_everything_inside_them() {
        let mut document = page(&["- a", "    - b", "- c", "- d", "    - e"]);
        document.move_by_one(&[0], true, cursor(1, 1));
        assert_page(&document, &["- c", "- a", "    - b", "- d", "    - e"]);
        // The first or last one inside a block moves out of it.
        document.move_by_one(&[2], false, cursor(2, 0));
        assert_page(&document, &["- c", "- b", "- a", "- d", "    - e"]);
        // Nothing can move into itself.
        assert_eq!(document.move_blocks(&[3], 4, 0, cursor(3, 0)), None);
        document.move_blocks(&[0, 3], 3, 0, cursor(3, 1)).unwrap();
        assert_page(&document, &["- b", "- a", "- c", "- d", "    - e"]);
    }

    #[test]
    fn dropping_never_changes_the_parent_of_another_block() {
        let document = page(&["- a", "    - b", "        - c", "    - d", "# e", "f"]);
        assert_eq!(document.depths_at(0, None, &[]), 0..=0);
        assert_eq!(document.depths_at(1, None, &[]), 1..=1);
        assert_eq!(document.depths_at(3, None, &[]), 1..=3);
        assert_eq!(document.depths_at(5, None, &[]), 0..=0);
        // The moving block itself does not count.
        assert_eq!(
            document.depths_at(4, None, &document.whole_blocks(&[3])),
            0..=3
        );
    }

    #[test]
    fn indenting_goes_into_the_block_above() {
        let mut document = page(&["# a", "b", "c", "d"]);
        assert_eq!(document.indent(&[1], cursor(1, 0)), None);
        document.indent(&[2, 3], cursor(2, 0));
        assert_page(&document, &["# a", "b", "    c", "    d"]);
        document.outdent(&[2], cursor(2, 0));
        assert_page(&document, &["# a", "b", "c", "    d"]);
    }

    #[test]
    fn copies_get_their_own_ids_and_deleting_all_leaves_an_empty_line() {
        let mut document = page(&["- a", "    - b", "c"]);
        let (_, ids) = document.duplicate(&[0, 1], cursor(0, 0)).unwrap();
        assert_page(&document, &["- a", "    - b", "- a", "    - b", "c"]);
        assert_eq!(document.index_of(ids[0]), Some(2));
        document.delete_blocks(&[0, 2, 4], cursor(0, 0));
        assert!(document.is_blank());
        document.undo();
        assert_eq!(document.blocks().len(), 5);
    }

    #[test]
    fn ticked_items_can_move_below_the_others() {
        let mut document = page(&["- [ ] a", "    - x", "- [ ] b", "- [x] c", "text"]);
        document.set_checked(&[0], true, true, cursor(0, 1));
        assert_page(
            &document,
            &["- [ ] b", "- [x] a", "    - x", "- [x] c", "text"],
        );
        document.set_checked(&[3], false, true, cursor(3, 1));
        assert_page(
            &document,
            &["- [ ] b", "- [ ] c", "- [x] a", "    - x", "text"],
        );
        document.set_checked(&[0], true, false, cursor(0, 1));
        assert_page(
            &document,
            &["- [x] b", "- [ ] c", "- [x] a", "    - x", "text"],
        );
    }

    #[test]
    fn pasted_blocks_fit_around_the_text() {
        let copied = page(&["- a", "    - b"]).blocks().to_vec();
        let paste = |lines: &[&str], block, offset| {
            let mut document = page(lines);
            let place = at(block, offset)..at(block, offset);
            document.paste(
                &place,
                Fragment::Blocks(copied.clone()),
                cursor(block, offset),
            );
            document
        };
        assert_page(&paste(&["", "z"], 0, 0), &["- a", "    - b", "z"]);
        assert_page(&paste(&["xy"], 0, 1), &["x", "- a", "    - b", "y"]);

        let plain = page(&["1", "2"]).blocks().to_vec();
        let mut document = page(&["- xy"]);
        document.paste(&(at(0, 1)..at(0, 1)), Fragment::Blocks(plain), cursor(0, 1));
        assert_page(&document, &["- x1", "2y"]);
    }

    #[test]
    fn blocks_are_added_near_another_one_without_moving_the_cursor() {
        let new = page(&["- n", "    - m"]).blocks().to_vec();
        let near = |block, above, is_edge| {
            let mut document = page(&["a", "- b", "    - c", "d"]);
            let edit = document.insert_near(block, above, is_edge, new.clone(), cursor(3, 1));
            (document, edit.unwrap().selection)
        };
        let (document, after) = near(1, true, false);
        assert_page(&document, &["a", "- n", "    - m", "- b", "    - c", "d"]);
        assert_eq!(after, cursor(5, 1));
        let (mut document, _) = near(1, false, false);
        assert_page(&document, &["a", "- b", "    - c", "- n", "    - m", "d"]);
        document.undo().unwrap();
        assert_page(&document, &["a", "- b", "    - c", "d"]);
        let (document, _) = near(0, true, true);
        assert_page(&document, &["- n", "    - m", "a", "- b", "    - c", "d"]);
        let (document, after) = near(3, false, true);
        assert_page(&document, &["a", "- b", "    - c", "d", "- n", "    - m"]);
        assert_eq!(after, cursor(3, 1));
    }

    #[test]
    fn a_caption_is_made_once_and_only_where_it_fits() {
        let mut document = Document::new(vec![
            Block::text_block(TextKind::code(), "let a;"),
            Block::paragraph("end"),
        ]);
        let nowhere = Selection::default();
        assert!(document.add_caption(1, nowhere).is_none());
        let edit = document.add_caption(0, nowhere).unwrap();
        assert_eq!(edit.selection, Selection::cursor(Position::new(1, 0)));
        assert_eq!(document.caption(0), Some(1));
        assert_eq!(document.caption(1), None);
        document.add_caption(0, nowhere);
        assert_eq!(document.blocks().len(), 3);
        document.undo().unwrap();
        assert_eq!(document.caption(0), None);
    }
}
