//! Mentions, tags, pages inside the page, and finding text.

use std::ops::Range;

use gpui::{ClipboardItem, Context, Modifiers, Window};
use tars_core::{
    Block, BlockId, BlockKind, EditKind, MENTION, Mention, PageId, PageLink, PageRole, Place,
    Position, RichText, Selection, Tag, find_all,
};

use super::{Editor, EditorEvent, typed_text};
use crate::{NewDatabase, actions::*, movement};

/// What is under the pointer, for a click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Target {
    Web(std::sync::Arc<str>),
    Page(PageLink),
    /// A title without a page, and where it is.
    NoPage(Position, std::sync::Arc<str>),
    Tag(Tag),
    /// An equation and where it is.
    Equation(Position, std::sync::Arc<str>),
    Date(Position),
}

/// Text that the user is looking for on this page.
#[derive(Debug, Default)]
pub(super) struct Find {
    query: String,
    /// In the order they are on the page.
    matches: Vec<(usize, Range<usize>)>,
    current: usize,
}

/// Characters that a tag or menu can't start right after, such as in `a#b`.
pub(super) fn is_in_word(char: char) -> bool {
    char.is_alphanumeric() || "/:.-_\\#&".contains(char)
}

impl Editor {
    // Mentions

    /// Replaces a range with a mention and a space after it.
    pub(super) fn insert_mention(
        &mut self,
        range: Range<Position>,
        mention: Mention,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let style = self.typing_style(&(range.start..range.start));
        let mut text = RichText::mention(mention, &style);
        let after = typed_text(&self.document, range.end).get(range.end.offset..);
        if !after.is_some_and(|after| after.starts_with(char::is_whitespace)) {
            text.push(" ", &style);
        }
        self.replace(range, vec![text], EditKind::Other, window, cx);
    }

    /// Turns `[[A title]]` into a mention, now that `]]` was typed.
    pub(super) fn finish_brackets(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let head = self.selection.head;
        let text = &typed_text(&self.document, head)[..head.offset];
        let Some(inside) = text.strip_suffix("]]") else {
            return false;
        };
        let Some((before, title)) = inside.rsplit_once("[[") else {
            return false;
        };
        let title = title.trim();
        if title.is_empty() || title.contains(['\n', MENTION]) {
            return false;
        }
        let Some(host) = self.host.clone() else {
            return false;
        };
        let mention = match host.page_titled(title, cx) {
            Some(found) => Mention::Page {
                link: PageLink::page(found.page),
                title: found.title,
            },
            None => Mention::NoPage {
                title: title.into(),
            },
        };
        let start = Position::new(head.block, before.len());
        self.menu = None;
        // No space after it, as whoever types the brackets goes on typing.
        let text = RichText::mention(mention, &self.typing_style(&(start..start)));
        self.replace(start..head, vec![text], EditKind::Other, window, cx);
        true
    }

    /// Turns `#word` before `at` into a tag. The cursor stays where it is in
    /// the text.
    pub(super) fn finish_tag(
        &mut self,
        at: Position,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.host.is_none() || !self.can_edit() || !self.selection.is_cursor() {
            return false;
        }
        let Some(text) = typed_text(&self.document, at).get(..at.offset) else {
            return false;
        };
        let before = text.trim_end_matches(Tag::allows);
        let Some(outside) = before.strip_suffix('#') else {
            return false;
        };
        if outside.ends_with(is_in_word) {
            return false;
        }
        let Ok(tag) = text[before.len()..].parse::<Tag>() else {
            return false;
        };
        let start = Position::new(at.block, outside.len());
        let style = self.typing_style(&(at..at));
        if style.marks.has(tars_core::Mark::Code) || style.link.is_some() {
            return false;
        }
        let mention = Mention::Tag(self.known_spelling(tag, cx));
        let tail = self.selection.head.offset.saturating_sub(at.offset);
        self.menu = None;
        let text = RichText::mention(mention, &style);
        self.edit(window, cx, |document, selection| {
            let mut edit =
                document.replace(&(start..at), vec![text], selection, EditKind::Other)?;
            // Keeps what was typed after the tag before the cursor.
            let after = Position::new(at.block, edit.selection.head.offset + tail);
            edit.selection = Selection::cursor(document.clamp(after));
            Some(edit)
        });
        true
    }

    /// `#Work` and `#work` are one tag, with the spelling that came first.
    pub(super) fn known_spelling(&self, tag: Tag, cx: &Context<Self>) -> Tag {
        self.host
            .as_ref()
            .and_then(|host| {
                host.find_tags(tag.as_str(), cx)
                    .into_iter()
                    .find(|known| known.is_same(&tag))
            })
            .unwrap_or(tag)
    }

    /// Brings titles and dates up to date. Call when a page was renamed.
    pub fn relabel(&mut self, cx: &mut Context<Self>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let today = host.today();
        let mut changed = self.document.relabel(today, |page| host.title(page, cx));
        let moved = self
            .document
            .link_moved_pages(|page| host.lives_here(page, cx));
        changed.extend(moved);
        for block in &changed {
            if let Some(row) = self.row_of(*block) {
                let item = self.item_of(row);
                self.list.remeasure_items(item..item + 1);
            }
        }
        if !changed.is_empty() {
            self.forget_places();
            cx.notify();
        }
    }

    // Opening pages

    /// Opens a page that was clicked.
    pub(super) fn follow(link: PageLink, held: Modifiers, cx: &mut Context<Self>) {
        cx.emit(if held.secondary(cx) {
            EditorEvent::OpenPageInTab(link)
        } else {
            EditorEvent::OpenPage(link)
        });
    }

    pub(super) fn open_target(
        &mut self,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            Target::Web(link) => cx.open_url(&link),
            Target::Page(link) => cx.emit(EditorEvent::OpenPage(link)),
            Target::Tag(tag) => cx.emit(EditorEvent::OpenTag(tag)),
            Target::Equation(at, source) => self.edit_equation_at(at, &source, cx),
            Target::Date(at) => self.ask_date(at, cx),
            Target::NoPage(at, title) => {
                let Some(host) = self.host.clone() else {
                    return;
                };
                let page = match host.page_titled(&title, cx) {
                    Some(found) => found.page,
                    None if self.can_edit() => {
                        let page = PageId::new();
                        host.create_page(page, &title, Vec::new(), false, cx);
                        page
                    }
                    None => return,
                };
                let link = PageLink::page(page);
                let end = Position::new(
                    at.block,
                    movement::next_grapheme(typed_text(&self.document, at), at.offset),
                );
                let mention =
                    RichText::mention(Mention::Page { link, title }, &self.typing_style(&(at..at)));
                self.replace(at..end, vec![mention], EditKind::Other, window, cx);
                cx.emit(EditorEvent::OpenPage(link));
            }
        }
    }

    /// Selects a block and scrolls to it, such as after following a link.
    pub fn go_to_block(&mut self, id: BlockId, cx: &mut Context<Self>) {
        let Some(block) = self.document.index_of(id) else {
            return;
        };
        self.open_around(block, cx);
        self.choose_blocks(&[block], cx);
    }

    /// Opens the toggles that hide a block.
    pub(super) fn open_around(&mut self, block: usize, cx: &mut Context<Self>) {
        let around: Vec<_> = self.document.ancestors(block).collect();
        for around in around {
            self.set_open(around, true, cx);
        }
    }

    // Pages inside the page

    /// Replaces `typed` with a new page and opens it.
    pub(super) fn add_page(
        &mut self,
        typed: &Range<Position>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let page = PageId::new();
        let new = tars_core::NewBlock::Page {
            page,
            title: "New Note".into(),
            role: PageRole::SubPage,
        };
        let mut added = false;
        self.edit(window, cx, |document, selection| {
            let edit = document.insert_new(typed, new, selection)?;
            added = true;
            Some(edit)
        });
        if added {
            host.create_page(page, "", Vec::new(), true, cx);
            cx.emit(EditorEvent::OpenPage(PageLink::page(page)));
        }
    }

    // Databases inside the page

    /// Replaces `typed` with a new database.
    pub(super) fn add_database(
        &mut self,
        typed: &Range<Position>,
        new_database: NewDatabase,
        role: PageRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let page = PageId::new();
        let new = tars_core::NewBlock::Page {
            page,
            title: "New database".into(),
            role,
        };
        let mut added = false;
        // Before the block, which is drawn with it.
        host.create_database(page, new_database, cx);
        self.edit(window, cx, |document, selection| {
            let edit = document.insert_new(typed, new, selection)?;
            added = true;
            Some(edit)
        });
        if added && role == PageRole::SubPage {
            cx.emit(EditorEvent::OpenPage(PageLink::page(page)));
        }
    }

    /// The database block that a menu was opened for, if it lives here.
    pub(super) fn chosen_database(&self, cx: &Context<Self>) -> Option<(BlockId, PageRole)> {
        let host = self.host.as_ref()?;
        let [block] = self.targets()[..] else {
            return None;
        };
        let block = &self.document.blocks()[block];
        match block.kind {
            BlockKind::Page {
                page,
                role: role @ (PageRole::SubPage | PageRole::Inline),
                ..
            } if host.is_database(page, cx) => Some((block.id, role)),
            _ => None,
        }
    }

    pub(super) fn show_database_as(
        &mut self,
        block: BlockId,
        role: PageRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(window, cx, |document, selection| {
            let index = document.index_of(block)?;
            document.change_kind(index, selection, |kind| {
                if let BlockKind::Page { role: old, .. } = kind {
                    *old = role;
                }
            })
        });
    }

    /// Replaces a table with a database that has its text.
    pub(crate) fn table_to_database(
        &mut self,
        table: BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.host.clone().filter(|_| self.can_edit()) else {
            return;
        };
        let Some(index) = self.document.index_of(table) else {
            return;
        };
        let (Some(size), Some(looks)) = (self.document.table_at(index), self.document.table(index))
        else {
            return;
        };
        let line = |row: usize| -> Vec<String> {
            (0..size.columns)
                .map(|column| {
                    let cell = size.cell(Place { row, column });
                    let text = self.document.text(cell);
                    text.map(|text| text.to_text().trim().to_owned())
                        .unwrap_or_default()
                })
                .collect()
        };
        let mut lines: Vec<_> = (0..size.rows).map(line).collect();
        let names = if looks.header_row && !lines.is_empty() {
            lines.remove(0)
        } else {
            vec![String::new(); size.columns]
        };
        lines.retain(|line| line.iter().any(|text| !text.is_empty()));
        let page = PageId::new();
        host.create_database(page, NewDatabase::Filled { names, lines }, cx);
        self.edit(window, cx, |document, selection| {
            document.turn_into_database(table, page, selection)
        });
    }

    pub(super) fn turn_into_page(
        &mut self,
        _: &TurnIntoPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let blocks: Vec<_> = self
            .targets()
            .into_iter()
            .map(|block| self.document.unit(block))
            .collect();
        let mut made = Vec::new();
        self.edit(window, cx, |document, selection| {
            document.turn_into_pages(&blocks, selection, |title, inside| {
                let page = PageId::new();
                made.push((page, title.to_owned(), inside));
                Some(page)
            })
        });
        for (page, title, mut inside) in made {
            let top = inside.iter().map(|block| block.depth).min().unwrap_or(0);
            for block in &mut inside {
                block.depth -= top;
                // The old blocks may be saved with their page once more.
                block.id = BlockId::new();
            }
            host.create_page(page, &title, inside, true, cx);
        }
    }

    /// Takes the chosen blocks to the end of another page.
    pub(super) fn move_to_page(
        &mut self,
        page: PageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.host.clone().filter(|_| self.can_edit()) else {
            return;
        };
        let mut blocks = self.copied_blocks();
        for block in &mut blocks {
            block.id = BlockId::new();
        }
        if !blocks.is_empty() && host.append_blocks(page, blocks, cx) {
            self.delete_blocks(window, cx);
        }
    }

    pub(super) fn copy_link_to_block(&self, cx: &mut Context<Self>) {
        let block = self
            .targets()
            .first()
            .map(|block| self.document.blocks()[*block].id);
        let link = block.and_then(|block| self.host.as_ref()?.link_to(block));
        if let Some(link) = link {
            cx.write_to_clipboard(ClipboardItem::new_string(link.to_string()));
        }
    }

    /// Puts a copied link to a page in the text. Returns whether it was one.
    pub(super) fn paste_page_link(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Ok(link) = text.parse::<PageLink>() else {
            return false;
        };
        let title = self
            .host
            .as_ref()
            .and_then(|host| host.title(link.page, cx));
        let Some(title) = title else {
            return false;
        };
        let range = self.selection.range();
        self.insert_mention(range, Mention::Page { link, title }, window, cx);
        true
    }

    pub(super) fn page_of(&self, block: usize) -> Option<PageLink> {
        page_in(self.document.blocks().get(block)?)
    }

    // Finding text

    /// Marks every place with this text and goes to the first one after the
    /// cursor. An empty text stops finding.
    pub fn find(&mut self, query: &str, cx: &mut Context<Self>) {
        cx.notify();
        if query.is_empty() {
            self.find = None;
            return;
        }
        self.find = Some(Find {
            query: query.to_owned(),
            ..Find::default()
        });
        self.update_find();
        let from = self.selection.range().start;
        if let Some(find) = &mut self.find {
            let next = find
                .matches
                .partition_point(|(block, range)| Position::new(*block, range.start) < from);
            find.current = if next < find.matches.len() { next } else { 0 };
        }
        self.show_match(cx);
    }

    /// Goes to the next match, or the one before. It goes round at both ends.
    pub fn find_next(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.find
            && !find.matches.is_empty()
        {
            let count = find.matches.len();
            let step = if forward { 1 } else { count - 1 };
            find.current = (find.current + step) % count;
            self.show_match(cx);
        }
    }

    /// Which match is shown, counting from 1, and how many there are.
    pub fn found(&self) -> (usize, usize) {
        self.find.as_ref().map_or((0, 0), |find| {
            let count = find.matches.len();
            ((find.current + 1).min(count), count)
        })
    }

    /// Call after the text changed.
    pub(super) fn update_find(&mut self) {
        let Some(find) = &mut self.find else {
            return;
        };
        find.matches.clear();
        for (index, block) in self.document.blocks().iter().enumerate() {
            if let Some(text) = block.text() {
                let found = find_all(text.as_str(), &find.query);
                find.matches
                    .extend(found.into_iter().map(|range| (index, range)));
            }
        }
        find.current = find.current.min(find.matches.len().saturating_sub(1));
    }

    fn show_match(&mut self, cx: &mut Context<Self>) {
        let Some((block, range)) = self
            .find
            .as_ref()
            .and_then(|find| find.matches.get(find.current).cloned())
        else {
            return;
        };
        self.open_around(block, cx);
        self.chosen = None;
        self.selection = Selection {
            anchor: Position::new(block, range.start),
            head: Position::new(block, range.end),
        };
        self.document.end_step();
        self.cursor_moved(cx);
    }

    /// The matches in a block, and whether each is the one shown now.
    pub(crate) fn found_in(&self, block: usize) -> impl Iterator<Item = (Range<usize>, bool)> {
        let find = self.find.as_ref();
        let matches = find.map_or(&[][..], |find| &find.matches);
        let start = matches.partition_point(|(other, _)| *other < block);
        let current = find.map(|find| find.current);
        matches[start..]
            .iter()
            .enumerate()
            .take_while(move |(_, (other, _))| *other == block)
            .map(move |(index, (_, range))| (range.clone(), current == Some(start + index)))
    }
}

fn page_in(block: &Block) -> Option<PageLink> {
    match &block.kind {
        BlockKind::Page {
            page,
            role: PageRole::SubPage | PageRole::Link,
            ..
        } => Some(PageLink::page(*page)),
        BlockKind::Page { .. } => None,
        BlockKind::Text { .. }
        | BlockKind::Divider
        | BlockKind::Columns
        | BlockKind::Column { .. }
        | BlockKind::Table(_)
        | BlockKind::Row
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
