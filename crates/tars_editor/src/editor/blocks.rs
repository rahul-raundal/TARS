//! Selecting whole blocks, commands that change them, and the clipboard.

use std::{collections::HashSet, sync::Arc};

use gpui::{ClipboardEntry, ClipboardItem, Context, ImageFormat, Window};
use tars_core::{
    Block, BlockId, Document, Edit, EditKind, Fragment, PageLink, Place, Position, Selection,
    SyncRole, TextKind, Tint, is_safe_link,
};

use super::{Editor, EditorEvent, mouse::DropPlace};
use crate::{
    actions::*,
    clipboard::{self, Pasted},
    host::NewFile,
};

const fn extension(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Webp => "webp",
        ImageFormat::Gif => "gif",
        ImageFormat::Svg => "svg",
        ImageFormat::Bmp => "bmp",
        ImageFormat::Tiff => "tiff",
        ImageFormat::Ico => "ico",
        ImageFormat::Pnm => "pnm",
    }
}

/// Whole blocks that are selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chosen {
    blocks: HashSet<BlockId>,
    /// Where selecting started, and where it is now.
    anchor: BlockId,
    head: BlockId,
}

impl Editor {
    pub(crate) const fn chosen(&self) -> Option<&Chosen> {
        self.chosen.as_ref()
    }

    /// Whether a row is selected, or is inside a block that is.
    pub(super) fn is_chosen(&self, row: usize) -> bool {
        let Some(chosen) = &self.chosen else {
            return false;
        };
        std::iter::successors(Some(row), |row| self.rows[*row].parent)
            .any(|row| chosen.blocks.contains(&self.rows[row].id))
    }

    pub(super) fn row_of_id(&self, id: BlockId) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }

    /// The row to extend a selection from.
    pub(super) fn chosen_anchor_or_cursor(&self) -> Option<usize> {
        match &self.chosen {
            Some(chosen) => self.row_of_id(chosen.anchor),
            None => self.row_of(self.selection.anchor.block),
        }
    }

    pub(super) fn chosen_head(&self) -> Option<BlockId> {
        Some(self.chosen.as_ref()?.head)
    }

    /// Scrolls to the selected block, after it moved.
    fn reveal_chosen(&self) {
        if let Some(row) = self.chosen_head().and_then(|id| self.row_of_id(id)) {
            self.list.scroll_to_reveal_item(self.item_of(row));
        }
    }

    fn choose(&mut self, chosen: Chosen, cx: &mut Context<Self>) {
        let row = self.row_of_id(chosen.head);
        if self.chosen.as_ref() == Some(&chosen) {
            return;
        }
        self.chosen = Some(chosen);
        self.typing_style = None;
        self.goal_x = None;
        self.document.end_step();
        if let Some(row) = row {
            // The cursor comes back here.
            let start = Position::new(self.rows[row].block, usize::MAX);
            self.selection = Selection::cursor(self.document.nearest_text(start));
            if !self.is_dragging() {
                self.list.scroll_to_reveal_item(self.item_of(row));
            }
        }
        cx.notify();
    }

    pub(super) fn choose_range(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        // A cell is not a block by itself, so its table is selected.
        let (from, to) = (self.unit_row(from), self.unit_row(to));
        let blocks = self.rows[from.min(to)..=from.max(to)]
            .iter()
            .map(|row| row.id)
            .collect();
        let (anchor, head) = (self.rows[from].id, self.rows[to].id);
        let chosen = Chosen {
            blocks,
            anchor,
            head,
        };
        self.choose(chosen, cx);
    }

    pub(crate) fn choose_blocks(&mut self, blocks: &[usize], cx: &mut Context<Self>) {
        let ids: Vec<_> = blocks
            .iter()
            .filter_map(|block| Some(self.document.blocks().get(*block)?.id))
            .collect();
        self.choose_ids(&ids, cx);
    }

    fn choose_ids(&mut self, ids: &[BlockId], cx: &mut Context<Self>) {
        if let (Some(anchor), Some(head)) = (ids.first(), ids.last()) {
            let chosen = Chosen {
                blocks: ids.iter().copied().collect(),
                anchor: *anchor,
                head: *head,
            };
            self.choose(chosen, cx);
        }
    }

    pub(super) fn toggle_chosen(&mut self, row: usize, cx: &mut Context<Self>) {
        let id = self.rows[row].id;
        let Some(mut chosen) = self.chosen.clone() else {
            return self.choose_range(row, row, cx);
        };
        if !chosen.blocks.remove(&id) {
            chosen.blocks.insert(id);
            chosen.anchor = id;
            chosen.head = id;
        }
        if chosen.blocks.is_empty() {
            self.chosen = None;
            cx.notify();
        } else {
            self.choose(chosen, cx);
        }
    }

    /// Moves the selection of whole blocks up or down.
    pub(super) fn move_chosen(&mut self, rows: isize, extend: bool, cx: &mut Context<Self>) {
        let Some(chosen) = &self.chosen else {
            return;
        };
        let (Some(anchor), Some(head)) =
            (self.row_of_id(chosen.anchor), self.row_of_id(chosen.head))
        else {
            return;
        };
        if rows == 0 {
            return;
        }
        let is_unit = |row: &usize| !self.block_of(*row).is_part();
        let steps = rows.unsigned_abs() - 1;
        let to = if rows < 0 {
            let mut before = (0..head).rev().filter(is_unit);
            before.clone().nth(steps).or_else(|| before.by_ref().last())
        } else {
            let mut after = (head + 1..self.rows.len()).filter(is_unit);
            after.clone().nth(steps).or_else(|| after.by_ref().last())
        };
        let to = to.unwrap_or(head);
        self.choose_range(if extend { anchor } else { to }, to, cx);
    }

    /// Call after an edit, which can remove selected blocks.
    pub(super) fn forget_missing_blocks(&mut self) {
        let Some(chosen) = &mut self.chosen else {
            return;
        };
        let shown: HashSet<_> = self.rows.iter().map(|row| row.id).collect();
        chosen.blocks.retain(|id| shown.contains(id));
        let is_kept = |id| chosen.blocks.contains(&id);
        if !is_kept(chosen.anchor) || !is_kept(chosen.head) {
            self.chosen = None;
        }
    }

    /// The blocks that a command changes: the selected ones, or every one with
    /// selected text or the cursor.
    pub(super) fn targets(&self) -> Vec<usize> {
        if let Some((size, cells)) = self.selected_cells() {
            return cells
                .rows
                .clone()
                .flat_map(|row| {
                    let columns = cells.columns.clone();
                    columns.map(move |column| size.cell(Place { row, column }))
                })
                .filter(|cell| !self.document.is_covered(*cell))
                .collect();
        }
        let range = self.selection.range();
        self.rows
            .iter()
            .filter(|row| match &self.chosen {
                Some(chosen) => chosen.blocks.contains(&row.id),
                None => (range.start.block..=range.end.block).contains(&row.block),
            })
            .map(|row| row.block)
            .collect()
    }

    pub(super) fn escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_some() || self.cancel_cropping(window, cx) {
            return;
        }
        if self.chosen.take().is_some() {
            self.restart_blink(cx);
            return;
        }
        let blocks: Vec<_> = self
            .targets()
            .into_iter()
            .map(|block| self.document.unit(block))
            .collect();
        self.choose_blocks(&blocks, cx);
    }

    /// Selects the text of the block, then every block.
    pub(super) fn select_all(
        &mut self,
        _: &SelectAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let head = self.selection.head;
        let text = Selection {
            anchor: Position::new(head.block, 0),
            head: Position::new(head.block, self.document.len_of(head.block)),
        };
        let has_all =
            self.selection.range() == text.range() || self.selection.anchor.block != head.block;
        if self.chosen.is_none() && !has_all {
            self.select(text, window, cx);
        } else {
            // The page should not move, so it is not scrolled to the end.
            let top = self.list.logical_scroll_top();
            self.choose_range(0, self.rows.len() - 1, cx);
            self.list.scroll_to(top);
        }
        self.reveal = false;
    }

    /// Puts the cursor in the selected block.
    pub(super) fn edit_chosen_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .chosen
            .as_ref()
            .and_then(|chosen| self.row_of_id(chosen.head))
        else {
            return;
        };
        let block = self.rows[row].block;
        if let Some(link) = self.page_of(block) {
            cx.emit(EditorEvent::OpenPage(link));
        } else if let Some(size) = self.document.table_at(block) {
            let first = Position::new(size.cell(Place { row: 0, column: 0 }), 0);
            self.move_to((first, false), false, window, cx);
        } else if self.is_text_shown(row) {
            let end = Position::new(block, self.document.len_of(block));
            self.move_to((end, false), false, window, cx);
        } else {
            self.chosen = None;
            self.edit(window, cx, |document, selection| {
                document.insert_beside(block, false, selection)
            });
        }
    }

    // Commands

    /// Runs a command that makes new blocks. If blocks are selected, the new
    /// ones become selected instead.
    fn edit_with_new_blocks(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Document, Selection) -> Option<(Edit, Vec<BlockId>)>,
    ) {
        let mut ids = Vec::new();
        let was_chosen = self.chosen.is_some();
        self.edit(window, cx, |document, selection| {
            let (edit, new) = change(document, selection)?;
            ids = new;
            Some(edit)
        });
        if was_chosen {
            self.choose_ids(&ids, cx);
        }
    }

    pub(super) fn turn_into(
        &mut self,
        kind: &TextKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let blocks = self.targets();
        self.edit(window, cx, |document, selection| {
            document.turn_into(&blocks, kind, selection)
        });
    }

    /// Colours the selected text, or whole blocks if no text is selected.
    pub(super) fn set_tint(
        &mut self,
        tint: Option<Tint>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if tint.is_some() {
            self.last_tint = tint;
        }
        let has_text = self.chosen.is_none() && !self.selection.is_cursor();
        if has_text && self.selected_cells().is_none() {
            let range = self.selection.range();
            self.edit(window, cx, |document, selection| {
                document.restyle(&range, selection, |style| style.tint = tint)
            });
        } else {
            let blocks = self.targets();
            self.edit(window, cx, |document, selection| {
                document.set_tint(&blocks, tint, selection)
            });
        }
    }

    pub(super) fn repeat_color(
        &mut self,
        _: &RepeatColor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.last_tint.is_some() {
            self.set_tint(self.last_tint, window, cx);
        }
    }

    pub(super) fn duplicate(&mut self, _: &Duplicate, window: &mut Window, cx: &mut Context<Self>) {
        let blocks = self.targets();
        self.edit_with_new_blocks(window, cx, |document, selection| {
            document.duplicate(&blocks, selection)
        });
    }

    pub(super) fn delete_blocks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let blocks = self.targets();
        // Other pages would lose these blocks too, so the user decides first.
        let shared = self
            .document
            .whole_blocks(&blocks)
            .into_iter()
            .flatten()
            .filter_map(|block| {
                let block_id = self.document.blocks()[block].id;
                let (sync, role) = self.document.blocks()[block].synced()?;
                let is_original = role == SyncRole::Original;
                (is_original && self.is_synced_elsewhere(block, cx)).then_some((block_id, sync))
            })
            .next();
        if let Some((block, sync)) = shared.filter(|_| self.can_edit()) {
            cx.emit(EditorEvent::EndSync {
                block,
                sync,
                deletes: true,
            });
            return;
        }
        self.edit(window, cx, |document, selection| {
            document.delete_blocks(&blocks, selection)
        });
    }

    pub(super) fn move_blocks_by_one(
        &mut self,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let blocks = self.targets();
        self.edit(window, cx, |document, selection| {
            document.move_by_one(&blocks, down, selection)
        });
        self.reveal_chosen();
    }

    pub(super) fn drop_blocks(
        &mut self,
        blocks: &[usize],
        place: DropPlace,
        copy: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match place {
            DropPlace::Between { gap, depth } if copy => {
                self.edit_with_new_blocks(window, cx, |document, selection| {
                    document.copy_to(blocks, gap, depth, selection)
                });
            }
            DropPlace::Between { gap, depth } => {
                self.edit(window, cx, |document, selection| {
                    document.move_blocks(blocks, gap, depth, selection)
                });
            }
            DropPlace::Beside { block, right } => {
                self.edit(window, cx, |document, selection| {
                    document.move_beside(blocks, block, right, selection)
                });
            }
        }
        // The page is where the user let go, so it should not move.
        self.reveal = false;
    }

    pub(super) fn indent(&mut self, _: &Indent, window: &mut Window, cx: &mut Context<Self>) {
        if self.move_cell(false, window, cx) || self.indent_code(true, window, cx) {
            return;
        }
        let blocks = self.targets();
        self.edit(window, cx, |document, selection| {
            document.indent(&blocks, selection)
        });
    }

    /// Tab in code adds spaces at the cursor, or moves every selected line.
    /// Returns whether the cursor was in code.
    fn indent_code(&mut self, deeper: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        const TAB: &str = "    ";
        let range = self.selection.range();
        let block = range.start.block;
        let is_code = matches!(
            self.document.blocks()[block].text_kind(),
            Some(TextKind::Code { .. })
        );
        if self.chosen.is_some() || !is_code || range.end.block != block {
            return false;
        }
        let Some(text) = self
            .document
            .text(block)
            .map(|text| text.as_str().to_owned())
        else {
            return false;
        };
        let (start, end) = (range.start.offset, range.end.offset);
        if deeper && !text[start..end].contains('\n') {
            self.replace(range, vec![TAB.into()], EditKind::Other, window, cx);
            return true;
        }
        let from = text[..start].rfind('\n').map_or(0, |line| line + 1);
        let to = text[end..].find('\n').map_or(text.len(), |line| end + line);
        let (mut before_start, mut before_end) = (0_isize, 0_isize);
        let mut at = from;
        let mut lines = Vec::new();
        for line in text[from..to].split('\n') {
            let new = if deeper {
                format!("{TAB}{line}")
            } else {
                let spaces = line.len() - line.trim_start_matches(' ').len();
                let cut = if line.starts_with('\t') {
                    1
                } else {
                    spaces.min(TAB.len())
                };
                line[cut..].to_owned()
            };
            let change = new.len().cast_signed() - line.len().cast_signed();
            // The selection keeps the same characters.
            if at <= start {
                before_start = change.max(at.cast_signed() - start.cast_signed());
            }
            if at <= end {
                before_end += change;
            }
            at += line.len() + 1;
            lines.push(new);
        }
        let whole = Position::new(block, from)..Position::new(block, to);
        let new = lines.join("\n");
        if new == text[from..to] {
            return true;
        }
        self.edit(window, cx, |document, selection| {
            let mut edit = document.replace(
                &whole,
                vec![new.as_str().into()],
                selection,
                EditKind::Other,
            )?;
            let moved = |offset: usize, by| {
                document.clamp(Position::new(block, offset.saturating_add_signed(by)))
            };
            edit.selection = Selection {
                anchor: moved(start, before_start),
                head: moved(end, before_end),
            };
            Some(edit)
        });
        true
    }

    pub(super) fn outdent(&mut self, _: &Outdent, window: &mut Window, cx: &mut Context<Self>) {
        if self.move_cell(true, window, cx) || self.indent_code(false, window, cx) {
            return;
        }
        let blocks = self.targets();
        self.edit(window, cx, |document, selection| {
            document.outdent(&blocks, selection)
        });
    }

    pub(super) fn set_checked(
        &mut self,
        blocks: &[usize],
        checked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sort = self.sort_checked;
        self.edit(window, cx, |document, selection| {
            document.set_checked(blocks, checked, sort, selection)
        });
    }

    /// Ticks to-dos, and opens or closes toggles.
    pub(super) fn activate(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        let mut to_dos = Vec::new();
        let mut toggles = Vec::new();
        let mut all_checked = true;
        for block in self.targets() {
            let kind = self.document.blocks()[block].text_kind();
            if let Some(TextKind::ToDo { checked }) = kind {
                to_dos.push(block);
                all_checked &= *checked;
            } else if let Some(open) = kind.and_then(TextKind::is_open) {
                toggles.push((block, open));
            }
        }
        if !to_dos.is_empty() {
            self.set_checked(&to_dos, !all_checked, window, cx);
        }
        // Closed ones first: opening them all is the likely wish.
        let open = toggles.iter().any(|(_, open)| !open);
        for (block, _) in toggles {
            self.set_open(block, open, cx);
        }
    }

    pub(super) fn set_open(&mut self, block: usize, open: bool, cx: &mut Context<Self>) {
        if self.document.set_open(block, open) {
            self.folded(cx);
        }
    }

    pub(super) fn toggle_all(&mut self, _: &ToggleAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.document.toggle_all() {
            self.folded(cx);
        }
    }

    fn folded(&mut self, cx: &mut Context<Self>) {
        self.update_rows();
        self.list.remeasure();
        self.estimate_heights();
        self.forget_places();
        self.selection = Selection {
            anchor: self.document.nearest_text(self.selection.anchor),
            head: self.document.nearest_text(self.selection.head),
        };
        self.at_row_end = false;
        self.hovered = None;
        self.forget_missing_blocks();
        cx.emit(EditorEvent::Folded);
        cx.notify();
    }

    /// Adds an empty block and offers what it can be.
    pub(super) fn add_block(
        &mut self,
        block: usize,
        above: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus(window, cx);
        self.chosen = None;
        self.menu = None;
        let is_empty = self.document.blocks()[block].text_kind() == Some(&TextKind::Paragraph)
            && self.document.len_of(block) == 0;
        if is_empty {
            self.move_to((Position::new(block, 0), false), false, window, cx);
        } else {
            self.edit(window, cx, |document, selection| {
                document.insert_beside(block, above, selection)
            });
        }
        let at = self.selection.range();
        self.replace(at, vec!["/".into()], EditKind::Other, window, cx);
        self.open_typed_menu("/", cx);
    }

    // Clipboard

    pub(super) fn copied_blocks(&self) -> Vec<Block> {
        self.document
            .whole_blocks(&self.targets())
            .into_iter()
            .flat_map(|range| {
                let top = self.document.blocks()[range.start].depth;
                self.document.blocks()[range]
                    .iter()
                    .map(move |block| block.clone().at_depth(block.depth - top))
            })
            .collect()
    }

    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.put_on_clipboard(false, cx);
    }

    /// With `moving`, pages in the copied blocks go with them. A copy only
    /// links to them.
    fn put_on_clipboard(&self, moving: bool, cx: &mut Context<Self>) {
        let mut fragment = if self.chosen.is_some() {
            Fragment::Blocks(self.copied_blocks())
        } else if self.selection.is_cursor() {
            return;
        } else {
            let mut blocks = self.document.copy(&self.selection.range());
            match &blocks[..] {
                [only] => match only.text() {
                    Some(text) => Fragment::Text(text.clone()),
                    None => Fragment::Blocks(blocks),
                },
                _ => {
                    let top = blocks.iter().map(|block| block.depth).min().unwrap_or(0);
                    for block in &mut blocks {
                        block.depth -= top;
                    }
                    Fragment::Blocks(blocks)
                }
            }
        };
        if let Fragment::Blocks(blocks) = &mut fragment
            && !moving
        {
            for block in blocks {
                block.link_sub_page();
            }
        }
        cx.write_to_clipboard(clipboard::write(fragment));
    }

    pub(super) fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        self.put_on_clipboard(true, cx);
        if self.chosen.is_some() {
            self.delete_blocks(window, cx);
        } else {
            let range = self.selection.range();
            self.replace(range, Vec::new(), EditKind::Other, window, cx);
        }
    }

    pub(super) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            self.paste_item(&item, window, cx);
        }
    }

    pub(crate) fn paste_item(
        &mut self,
        item: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit() {
            return;
        }
        if self.menu_takes_typing() {
            self.type_in_menu(&item.text().unwrap_or_default(), cx);
            return;
        }
        let range = self.selection.range();
        // Pasting a web address over text makes that text a link.
        if self.chosen.is_none()
            && !self.selection.is_cursor()
            && let Some(address) = item
                .text()
                .filter(|text| is_safe_link(text.trim()) || text.parse::<PageLink>().is_ok())
            && self.set_link(&range, Some(&address), window, cx)
        {
            return;
        }
        if self.chosen.is_none()
            && let Some(text) = item.text()
            && self.paste_page_link(&text, window, cx)
        {
            return;
        }
        if self.paste_files(item, window, cx) || self.paste_address(item, window, cx) {
            return;
        }
        if self.selected_cells().is_some() {
            self.clear_selected_cells(window, cx);
        }
        let range = self.selection.range();
        let Some(pasted) = clipboard::read(item, cx) else {
            return;
        };
        if self.chosen.is_some() {
            return self.paste_below(pasted.into_blocks(), window, cx);
        }
        match pasted {
            Pasted::Fragment(fragment) => self.edit(window, cx, |document, selection| {
                document.paste(&range, fragment, selection)
            }),
            Pasted::Lines(lines) => self.replace(range, lines, EditKind::Other, window, cx),
        }
    }

    /// Pictures and files on the clipboard. Returns whether there were any.
    fn paste_files(
        &mut self,
        item: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Apps such as Word copy text together with a picture of it.
        if self.host.is_none() || item.text().is_some_and(|text| !text.trim().is_empty()) {
            return false;
        }
        let files: Vec<_> = item
            .entries()
            .iter()
            .flat_map(|entry| match entry {
                ClipboardEntry::String(_) => Vec::new(),
                ClipboardEntry::Image(image) => {
                    let name = format!("Pasted picture.{}", extension(image.format));
                    vec![NewFile::Bytes {
                        name: name.into(),
                        bytes: image.bytes.clone(),
                    }]
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    paths.paths().iter().cloned().map(NewFile::Path).collect()
                }
            })
            .collect();
        if files.is_empty() {
            return false;
        }
        let below = self
            .chosen
            .is_some()
            .then(|| self.targets().last().copied())
            .flatten();
        self.insert_files(files, below, window, cx);
        true
    }

    /// A web address becomes a link, with a menu of what else it can be.
    /// Returns whether that is what was on the clipboard.
    fn paste_address(
        &mut self,
        item: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(text) = item.text() else {
            return false;
        };
        let address = text.trim();
        let is_address = (address.starts_with("https://") || address.starts_with("http://"))
            && !address.contains(char::is_whitespace)
            && is_safe_link(address);
        let head = self.selection.head;
        let accepts = self.document.blocks()[head.block]
            .text_kind()
            .is_some_and(TextKind::accepts_marks);
        if !is_address || !accepts || self.chosen.is_some() || !self.selection.is_cursor() {
            return false;
        }
        let mut style = self.typing_style(&(head..head));
        if style.marks.has(tars_core::Mark::Code) {
            return false;
        }
        let link: Arc<str> = address.into();
        style.link = Some(link.clone());
        let line = tars_core::RichText::styled(address, &style);
        self.replace(head..head, vec![line], EditKind::Other, window, cx);
        // Text typed next is not a part of the link.
        style.link = None;
        self.typing_style = Some(style);
        if self.host.is_some() {
            self.offer_address(head, &link, cx);
        }
        true
    }

    fn paste_below(&mut self, blocks: Vec<Block>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(last) = self.targets().last().copied() {
            self.edit_with_new_blocks(window, cx, |document, selection| {
                document.paste_below(last, blocks, selection)
            });
        }
    }

    pub(super) fn paste_plain(
        &mut self,
        _: &PastePlain,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.selection.range();
        let style = self.typing_style(&range);
        let Some(lines) = cx
            .read_from_clipboard()
            .and_then(|item| clipboard::read_plain(&item, &style))
        else {
            return;
        };
        if self.chosen.is_some() {
            self.paste_below(Pasted::Lines(lines).into_blocks(), window, cx);
        } else {
            self.replace(range, lines, EditKind::Other, window, cx);
        }
    }

    pub(super) fn set_icon(
        &mut self,
        block: BlockId,
        icon: &Arc<str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(window, cx, |document, selection| {
            document.set_icon(document.index_of(block)?, icon, selection)
        });
    }
}
