//! The state of an open page, its cursor and its selection.

mod blocks;
mod menu;
mod mouse;
mod pages;
mod view;

use std::{collections::BTreeMap, ops::Range, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    App, Bounds, Context, EventEmitter, FocusHandle, Focusable, ListAlignment, ListState, Pixels,
    Point, SharedString, Subscription, Task, Window, px,
};
use tars_core::{
    Block, Change, Document, Edit, EditKind, Mark, Mention, PageLink, Position, RichText, Row,
    Selection, Shortcut, Style, Tag, TextKind, Tint, is_safe_link, normalize_link,
};

use self::{
    blocks::Chosen,
    menu::Menu,
    mouse::Drag,
    pages::{Find, Target},
    view::Sizes,
};
use crate::{
    actions::*,
    host::PageHost,
    layout::{BlockLayout, Look, Source, Spot},
    movement,
    style::EditorStyle,
};

const BLINK: Duration = Duration::from_millis(530);
/// Blocks just outside the window are drawn too, so scrolling looks smooth.
const OVERDRAW: Pixels = px(300.);
/// The user asked to add or change a link. Answer with [`Editor::set_link`].
#[derive(Debug, Clone, PartialEq)]
pub struct LinkRequest {
    /// The text that will be the link.
    pub range: Range<Position>,
    pub current: Option<Arc<str>>,
    /// Where that text is in the window.
    pub bounds: Bounds<Pixels>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EditorEvent {
    Edited,
    /// Toggles were opened or closed. This is saved, but it is not an edit.
    Folded,
    EditLink(LinkRequest),
    /// The user followed a link to a page.
    OpenPage(PageLink),
    /// The user clicked a tag.
    OpenTag(Tag),
    /// The cursor moved up from the first line.
    LeftTop,
}

/// Text an input method has not finished yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Marked {
    pub(crate) block: usize,
    pub(crate) range: Range<usize>,
}

struct PaintedBlock {
    bounds: Bounds<Pixels>,
    layout: Rc<BlockLayout>,
}

/// An editable page.
pub struct Editor {
    document: Document,
    /// The blocks in `list`: every one that no closed toggle hides.
    rows: Vec<Row>,
    selection: Selection,
    /// Whole blocks that are selected, instead of text.
    chosen: Option<Chosen>,
    /// Which row the cursor is on when it is where a long line wraps.
    at_row_end: bool,
    /// Where Up and Down aim, so passing a short line does not lose the column.
    goal_x: Option<Pixels>,
    /// Set by a shortcut with nothing selected, for the next typed text.
    typing_style: Option<Style>,
    marked: Option<Marked>,
    read_only: bool,
    style: EditorStyle,
    placeholder: SharedString,
    focus: FocusHandle,
    list: ListState,
    /// Known after the first frame.
    sizes: Option<Sizes>,
    /// The width that `list` last had its height estimates set for.
    estimated_width: Pixels,
    /// The page's area in the window.
    viewport: Bounds<Pixels>,
    /// Text drawn in the last frame, by block.
    painted: BTreeMap<usize, PaintedBlock>,
    /// Everything drawn in the last frame, by row.
    painted_rows: BTreeMap<usize, Bounds<Pixels>>,
    /// Scroll to the cursor in the next frame.
    reveal: bool,
    drag: Option<Drag>,
    pointer_on_link: bool,
    /// The row under the pointer, which shows buttons beside it.
    hovered: Option<usize>,
    menu: Option<Menu>,
    host: Option<Rc<dyn PageHost>>,
    find: Option<Find>,
    last_tint: Option<Tint>,
    sort_checked: bool,
    cursor_visible: bool,
    blink: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Editor {
    pub fn new(
        style: EditorStyle,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let subscriptions = [
            cx.on_focus(&focus, window, |this, _, cx| this.restart_blink(cx)),
            cx.on_blur(&focus, window, |this, window, cx| {
                this.blink = None;
                this.menu = None;
                this.finish_composition(cx);
                if this.chosen.is_none() {
                    this.finish_tag(this.selection.head, window, cx);
                }
            }),
        ];
        let document = Document::new(Vec::new());
        let rows = document.rows();
        Self {
            list: ListState::new(rows.len(), ListAlignment::Top, OVERDRAW),
            document,
            rows,
            selection: Selection::default(),
            chosen: None,
            at_row_end: false,
            goal_x: None,
            typing_style: None,
            marked: None,
            read_only: false,
            style,
            placeholder: placeholder.into(),
            focus,
            sizes: None,
            estimated_width: px(0.),
            viewport: Bounds::default(),
            painted: BTreeMap::new(),
            painted_rows: BTreeMap::new(),
            reveal: false,
            drag: None,
            pointer_on_link: false,
            hovered: None,
            menu: None,
            host: None,
            find: None,
            last_tint: None,
            sort_checked: false,
            cursor_visible: false,
            blink: None,
            _subscriptions: subscriptions,
        }
    }

    /// Shows another page and returns the old one with its undo history.
    pub fn open(&mut self, document: Document, cx: &mut Context<Self>) -> Document {
        let mut old = std::mem::replace(&mut self.document, document);
        self.rows = self.document.rows();
        self.selection = Selection::cursor(self.page_start());
        self.chosen = None;
        self.at_row_end = false;
        self.goal_x = None;
        self.typing_style = None;
        self.marked = None;
        self.drag = None;
        self.hovered = None;
        self.menu = None;
        self.reveal = false;
        self.find = None;
        self.forget_places();
        self.list.reset(self.rows.len());
        self.estimate_heights();
        cx.notify();
        old.end_step();
        old
    }

    pub const fn document(&self) -> &Document {
        &self.document
    }

    pub const fn selection(&self) -> Selection {
        self.selection
    }

    pub fn blocks(&self) -> &[Block] {
        self.document.blocks()
    }

    /// For drawing a scrollbar.
    pub const fn list_state(&self) -> &ListState {
        &self.list
    }

    pub(crate) const fn style(&self) -> &EditorStyle {
        &self.style
    }

    pub fn set_style(&mut self, style: EditorStyle, cx: &mut Context<Self>) {
        if style != self.style {
            self.style = style;
            cx.notify();
        }
    }

    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        if read_only != self.read_only {
            self.read_only = read_only;
            cx.notify();
        }
    }

    /// Sets where to ask about other pages. Without it, there are no links
    /// between pages.
    pub fn set_host(&mut self, host: Rc<dyn PageHost>) {
        self.host = Some(host);
    }

    /// Whether ticked to-dos move below the others.
    pub const fn set_sort_checked(&mut self, sort: bool) {
        self.sort_checked = sort;
    }

    pub(crate) fn can_edit(&self) -> bool {
        !self.read_only && self.document.is_editable()
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// Puts the cursor at the start of the page.
    pub fn focus_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        self.move_to((self.page_start(), false), false, window, cx);
    }

    fn page_start(&self) -> Position {
        self.document.nearest_text(Position::default())
    }

    fn page_end(&self) -> Position {
        self.document.end()
    }

    fn row_of(&self, block: usize) -> Option<usize> {
        self.rows.binary_search_by_key(&block, |row| row.block).ok()
    }

    // Editing

    /// Applies an edit and updates everything that depends on the text.
    fn edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Document, Selection) -> Option<Edit>,
    ) {
        if !self.can_edit() {
            return;
        }
        let Some(edit) = change(&mut self.document, self.selection) else {
            return;
        };
        self.update_list(edit.change);
        self.selection = edit.selection;
        self.forget_missing_blocks();
        self.at_row_end = false;
        self.typing_style = None;
        self.marked = None;
        if self.chosen.is_none() {
            self.cursor_moved(cx);
        }
        cx.notify();
        self.update_menu(cx);
        self.update_find();
        window.notify_text_input_changed(&self.focus);
        cx.emit(EditorEvent::Edited);
    }

    pub(crate) fn replace(
        &mut self,
        range: Range<Position>,
        lines: Vec<RichText>,
        kind: EditKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(window, cx, |document, selection| {
            document.replace(&range, lines, selection, kind)
        });
    }

    /// The style for text that replaces `range`.
    pub(crate) fn typing_style(&self, range: &Range<Position>) -> Style {
        if let Some(style) = &self.typing_style {
            return style.clone();
        }
        let Some(text) = self.document.text(range.start.block) else {
            return Style::default();
        };
        // Replacing text continues the style of its first character.
        let offset = if range.start == range.end {
            range.start.offset
        } else {
            movement::next_grapheme(text.as_str(), range.start.offset)
        };
        text.style_for_typing(offset)
    }

    fn delete(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        forward: bool,
        target: fn(&Document, Position) -> Position,
    ) {
        if self.delete_in_menu(cx) {
            return;
        }
        if self.chosen.is_some() {
            return self.delete_blocks(window, cx);
        }
        let head = self.selection.head;
        let range = if self.selection.is_cursor() {
            let to = target(&self.document, head);
            // What happens between two blocks depends on what they are.
            if !forward && head.offset == 0 {
                return self.edit(window, cx, |document, _| {
                    document.delete_at_start(head.block)
                });
            }
            if forward && head.offset == self.document.len_of(head.block) {
                return self.edit(window, cx, |document, _| document.delete_at_end(head.block));
            }
            Selection {
                anchor: head,
                head: to,
            }
            .range()
        } else {
            self.selection.range()
        };
        self.replace(range, Vec::new(), EditKind::Deleting, window, cx);
    }

    /// Keeps the list in step with the blocks, without losing its scroll place.
    fn update_list(&mut self, change: Change) {
        self.update_rows();
        let changed = change.start..change.start + change.inserted;
        let row_at = |block| self.rows.partition_point(|row| row.block < block);
        self.list
            .remeasure_items(row_at(changed.start)..row_at(changed.end));
        self.forget_places();
    }

    fn update_rows(&mut self) {
        let old = std::mem::replace(&mut self.rows, self.document.rows());
        let is_same = |(old, new): &(&Row, &Row)| old.id == new.id;
        let start = old.iter().zip(&self.rows).take_while(is_same).count();
        let end = old[start..]
            .iter()
            .rev()
            .zip(self.rows[start..].iter().rev())
            .take_while(is_same)
            .count();
        let (removed, inserted) = (old.len() - end - start, self.rows.len() - end - start);
        if removed + inserted > 0 {
            self.list.splice(start..start + removed, inserted);
            self.estimate_heights();
        }
    }

    /// Call when what was drawn no longer matches the page.
    fn forget_places(&mut self) {
        self.painted.clear();
        self.painted_rows.clear();
    }

    /// Guesses the height of blocks that were never drawn, for the scrollbar.
    fn estimate_heights(&self) {
        if let Some(sizes) = &self.sizes {
            // Copies share one state, so this changes `self.list` too.
            let _shared = self
                .list
                .clone()
                .with_uniform_item_height(sizes.text.line_height * 1.15);
        }
    }

    fn toggle(&mut self, mark: Mark, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit() || self.marked.is_some() {
            return;
        }
        if self.chosen.is_some() {
            let blocks = self.targets();
            let on = !self.document.blocks_have_mark(&blocks, mark);
            self.edit(window, cx, |document, selection| {
                document.restyle_blocks(&blocks, selection, |style| style.marks.set(mark, on))
            });
            return;
        }
        let range = self.selection.range();
        if self.selection.is_cursor() {
            let mut style = self.typing_style(&range);
            style.marks.set(mark, !style.marks.has(mark));
            self.typing_style = Some(style);
            cx.notify();
            return;
        }
        let on = !self.document.has_mark(&range, mark);
        self.edit(window, cx, |document, selection| {
            document.restyle(&range, selection, |style| style.marks.set(mark, on))
        });
    }

    /// Links a range, or removes its link. An address that is not a web or
    /// email address is ignored. Returns whether it was accepted.
    pub fn set_link(
        &mut self,
        range: &Range<Position>,
        link: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let link: Option<Arc<str>> = match link.map(normalize_link) {
            Some(Some(link)) => Some(link.into()),
            Some(None) => return false,
            None => None,
        };
        self.edit(window, cx, |document, selection| {
            document.restyle(range, selection, |style| style.link.clone_from(&link))
        });
        true
    }

    /// Turns Markdown into formatting, and opens a menu for `/` and `:`.
    pub(crate) fn text_typed(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.hovered = None;
        let head = self.selection.head;
        if text.is_empty() || !self.can_edit() || !self.selection.is_cursor() {
            return;
        }
        let Some(typed) = self.document.text(head.block) else {
            return;
        };
        let style = typed.style_for_typing(head.offset);
        if style.marks.has(Mark::Code) {
            return;
        }
        if text.ends_with(']') && self.finish_brackets(window, cx) {
            return;
        }
        if !text.ends_with(Tag::allows)
            && let Some(offset) = head.offset.checked_sub(text.len())
            && self.finish_tag(Position::new(head.block, offset), window, cx)
        {
            return;
        }
        self.open_typed_menu(text, cx);
        let shortcut = self.document.blocks()[head.block]
            .text_kind()
            .and_then(|kind| Shortcut::find(typed_text(&self.document, head), head.offset, kind));
        if let Some(shortcut) = shortcut {
            let is_mark = matches!(shortcut, Shortcut::Mark { .. });
            self.edit(window, cx, |document, _| {
                document.apply_shortcut(head.block, shortcut)
            });
            if is_mark {
                // The next text should not have the mark that just ended.
                self.typing_style = Some(style);
            }
        }
    }

    // Input methods

    pub(crate) const fn marked(&self) -> Option<&Marked> {
        self.marked.as_ref()
    }

    pub(crate) fn start_composition(&mut self) {
        self.document.end_step();
    }

    pub(crate) fn set_marked(
        &mut self,
        marked: Marked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = Some(marked);
        window.invalidate_character_coordinates();
        cx.notify();
    }

    pub(crate) const fn select_in_composition(&mut self, selection: Selection) {
        self.selection = selection;
    }

    pub(crate) fn finish_composition(&mut self, cx: &mut Context<Self>) {
        self.marked = None;
        self.document.forget_empty_composition();
        cx.notify();
    }

    // Moving the cursor

    /// Call after anything that changes where the cursor is.
    fn cursor_moved(&mut self, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.reveal = true;
        // A block that is not drawn can't ask to be scrolled to.
        let head = self.selection.head.block;
        if let Some(row) = self.row_of(head)
            && !self.painted.contains_key(&head)
            && self.list.bounds_for_item(row).is_none()
        {
            self.list.scroll_to_reveal_item(row);
        }
        self.restart_blink(cx);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn choose_text(
        &mut self,
        selection: Selection,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.select(selection, window, cx);
    }

    fn select(&mut self, selection: Selection, window: &Window, cx: &mut Context<Self>) {
        self.selection = selection;
        self.chosen = None;
        self.at_row_end = false;
        self.typing_style = None;
        self.document.end_step();
        self.cursor_moved(cx);
        self.update_menu(cx);
        window.notify_text_selection_changed(&self.focus);
        window.invalidate_character_coordinates();
    }

    fn move_to(
        &mut self,
        (head, at_row_end): (Position, bool),
        extend: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = if extend { self.selection.anchor } else { head };
        self.select(Selection { anchor, head }, window, cx);
        self.at_row_end = at_row_end;
    }

    fn step(
        &mut self,
        extend: bool,
        window: &Window,
        cx: &mut Context<Self>,
        target: fn(&Document, Position) -> Position,
    ) {
        let head = target(&self.document, self.selection.head);
        self.move_to((head, false), extend, window, cx);
    }

    const fn head_spot(&self) -> Spot {
        Spot {
            offset: self.selection.head.offset,
            at_row_end: self.at_row_end,
        }
    }

    fn move_to_row_edge(
        &mut self,
        end: bool,
        extend: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let block = self.selection.head.block;
        let Some(layout) = self.shape(block, window) else {
            return;
        };
        let row = layout.row_range(layout.row_of(self.head_spot()));
        let offset = if end { row.end } else { row.start };
        self.move_to((Position::new(block, offset), end), extend, window, cx);
    }

    /// Moves by rows on screen. Negative is up.
    fn move_rows(&mut self, rows: isize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        let mut block = self.selection.head.block;
        let Some(mut layout) = self.shape(block, window) else {
            return;
        };
        let spot = self.head_spot();
        let x = self.goal_x.unwrap_or_else(|| layout.point_of(spot).x);
        let mut row = layout.row_of(spot);
        let mut left = rows.unsigned_abs();
        while left > 0 {
            let next = if rows < 0 {
                if row > 0 {
                    row -= 1;
                    left -= 1;
                    continue;
                }
                self.document.previous_text(block)
            } else {
                if row + 1 < layout.row_count() {
                    row += 1;
                    if !layout.is_inside_mention(row) {
                        left -= 1;
                    }
                    continue;
                }
                self.document.next_text(block)
            };
            let Some((next, shaped)) =
                next.and_then(|next| Some((next, self.shape(next, window)?)))
            else {
                // Already on the first or last row, so go to its edge.
                let edge = if rows < 0 {
                    self.page_start()
                } else {
                    self.page_end()
                };
                if rows == -1 && !extend && self.selection.is_cursor() {
                    cx.emit(EditorEvent::LeftTop);
                }
                self.move_to((edge, false), extend, window, cx);
                self.goal_x = Some(x);
                return;
            };
            block = next;
            layout = shaped;
            row = if rows < 0 { layout.row_count() - 1 } else { 0 };
            left -= 1;
        }
        let spot = layout.spot_in_row(row, x);
        let head = Position::new(block, spot.offset);
        self.move_to((head, spot.at_row_end), extend, window, cx);
        self.goal_x = Some(x);
    }

    fn move_pages(&mut self, pages: isize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(sizes) = &self.sizes else {
            return;
        };
        let rows = (self.viewport.size.height / sizes.text.line_height) as isize - 1;
        self.move_rows(pages * rows.max(1), extend, window, cx);
    }

    // Where things are on screen

    /// What to draw for a block's text. `None` if it has none.
    fn source(&self, block: usize) -> Option<Source> {
        let kind = self.document.blocks().get(block)?.text_kind()?;
        let metrics = self.sizes.as_ref()?.of(kind);
        let marked = self
            .marked
            .as_ref()
            .filter(|marked| marked.block == block)
            .map(|marked| marked.range.clone());
        let done = *kind == TextKind::ToDo { checked: true };
        let color = match self.document.blocks()[block].tint {
            _ if done => self.style.muted,
            Some(Tint::Text(color)) => self.style.text_tint(color),
            Some(Tint::Background(_)) | None => self.style.text,
        };
        let look = Look {
            color,
            struck: done,
        };
        let text = self.document.text(block)?;
        Some(Source::new(text, marked, look, &self.style, metrics))
    }

    /// Lays out a block that may not be on screen.
    pub(crate) fn shape(&self, block: usize, window: &Window) -> Option<BlockLayout> {
        let width = self.content_width(self.row_of(block)?, window);
        Some(self.source(block)?.shape(Some(width), window))
    }

    /// Remembers where a block's text is.
    pub(crate) fn place(&mut self, block: usize, bounds: Bounds<Pixels>, layout: Rc<BlockLayout>) {
        self.painted.insert(block, PaintedBlock { bounds, layout });
    }

    pub(crate) fn painted(
        &mut self,
        block: usize,
        bounds: Bounds<Pixels>,
        layout: Rc<BlockLayout>,
    ) {
        self.place(block, bounds, layout);
        if block == self.selection.head.block {
            self.reveal = false;
        }
    }

    pub(crate) fn painted_origin(&self, block: usize) -> Option<Point<Pixels>> {
        Some(self.painted.get(&block)?.bounds.origin)
    }

    #[cfg(test)]
    pub(crate) fn painted_layout(&self, block: usize) -> Option<&BlockLayout> {
        Some(&self.painted.get(&block)?.layout)
    }

    #[cfg(test)]
    pub(crate) fn row_bounds(&self, row: usize) -> Option<Bounds<Pixels>> {
        self.painted_rows.get(&row).copied()
    }

    #[cfg(test)]
    pub(crate) fn chosen_rows(&self) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|row| self.is_chosen(*row))
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn painted_blocks(&self) -> Range<usize> {
        let first = self.painted.keys().next().copied().unwrap_or_default();
        first..self.painted.keys().next_back().map_or(0, |last| last + 1)
    }

    pub(crate) fn spot_to_reveal(&self, block: usize) -> Option<Spot> {
        (self.reveal && block == self.selection.head.block).then(|| self.head_spot())
    }

    pub(crate) fn cursor_in(&self, block: usize, window: &Window) -> Option<Spot> {
        let shown = self.cursor_visible
            && self.chosen.is_none()
            && self.can_edit()
            && self.selection.head == self.selection.anchor
            && self.selection.head.block == block
            && window.is_window_active()
            && self.focus.is_focused(window);
        shown.then(|| self.head_spot())
    }

    /// The selected part of a block, and whether the selection goes on after it.
    pub(crate) fn selection_in(&self, block: usize) -> Option<(Range<usize>, bool)> {
        let range = self.selection.range();
        let inside = self.chosen.is_none()
            && range.start < range.end
            && (range.start.block..=range.end.block).contains(&block);
        inside.then(|| {
            (
                self.document.part_of(&range, block),
                block < range.end.block,
            )
        })
    }

    /// The place in the text nearest to a point in the window.
    pub(crate) fn position_at(&self, point: Point<Pixels>) -> Option<(Position, bool)> {
        let (block, painted) = self
            .painted
            .iter()
            .find(|(_, painted)| point.y < painted.bounds.bottom())
            .or_else(|| self.painted.last_key_value())?;
        let end = self.page_end();
        if point.y >= painted.bounds.bottom() && *block == end.block {
            // Clicking the empty space under the text goes to its end.
            return Some((end, false));
        }
        let spot = painted.layout.spot_at(point - painted.bounds.origin);
        let position = self.document.clamp(Position::new(*block, spot.offset));
        Some((position, spot.at_row_end))
    }

    /// What a click at a point would open.
    fn target_at(&self, point: Point<Pixels>) -> Option<Target> {
        let (block, painted) = self
            .painted
            .iter()
            .find(|(_, painted)| painted.bounds.contains(&point))?;
        let offset = painted.layout.character_at(point - painted.bounds.origin)?;
        let text = self.document.text(*block)?;
        match text.mention_at(offset) {
            Some(Mention::Page { link, .. }) => return Some(Target::Page(*link)),
            Some(Mention::NoPage { title }) => {
                return Some(Target::NoPage(Position::new(*block, offset), title.clone()));
            }
            Some(Mention::Tag(tag)) => return Some(Target::Tag(tag.clone())),
            Some(Mention::Date { .. }) | None => {}
        }
        let (_, link) = text.link_at(offset)?;
        match link.parse() {
            Ok(link) => Some(Target::Page(link)),
            Err(_) => is_safe_link(&link).then_some(Target::Web(link)),
        }
    }

    /// Where a range is in the window, or as much of it as is drawn.
    fn bounds_of(&self, range: &Range<Position>) -> Bounds<Pixels> {
        self.painted
            .range(range.start.block..=range.end.block)
            .flat_map(|(block, painted)| {
                let part = self.document.part_of(range, *block);
                let origin = painted.bounds.origin;
                painted
                    .layout
                    .rectangles(&part, false)
                    .into_iter()
                    .map(move |(at, size)| Bounds::new(origin + at, size))
            })
            .reduce(|all, next| all.union(&next))
            .unwrap_or(self.viewport)
    }

    // Commands

    fn new_block(&mut self, _: &NewBlock, window: &mut Window, cx: &mut Context<Self>) {
        if self.chosen.is_some() {
            return self.edit_chosen_text(window, cx);
        }
        if self.selection.is_cursor() {
            self.finish_tag(self.selection.head, window, cx);
        }
        self.edit(window, cx, Document::split);
    }

    fn new_line(&mut self, _: &NewLine, window: &mut Window, cx: &mut Context<Self>) {
        if self.chosen.is_some() {
            return;
        }
        let range = self.selection.range();
        let line = RichText::styled("\n", &self.typing_style(&range));
        self.replace(range, vec![line], EditKind::Other, window, cx);
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = None;
        self.edit(window, cx, |document, _| document.undo());
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = None;
        self.edit(window, cx, |document, _| document.redo());
    }

    fn edit_link(&mut self, _: &EditLink, _: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit() || self.chosen.is_some() {
            return;
        }
        let head = self.selection.head;
        let link_at = |position: Position| {
            let (range, link) = self
                .document
                .text(position.block)?
                .link_at(position.offset)?;
            let start = Position::new(position.block, range.start);
            Some((start..Position::new(position.block, range.end), link))
        };
        let request = if self.selection.is_cursor() {
            // Also finds a link that ends at the cursor.
            let before = movement::left(&self.document, head);
            link_at(head).or_else(|| (before.block == head.block).then(|| link_at(before))?)
        } else {
            let range = self.selection.range();
            let link = link_at(range.start).map(|(_, link)| link);
            cx.emit(EditorEvent::EditLink(LinkRequest {
                bounds: self.bounds_of(&range),
                current: link,
                range,
            }));
            return;
        };
        match request {
            Some((range, link)) => cx.emit(EditorEvent::EditLink(LinkRequest {
                bounds: self.bounds_of(&range),
                current: Some(link),
                range,
            })),
            // Search will use this shortcut when nothing is selected.
            None => cx.propagate(),
        }
    }

    /// Shows the cursor now and blinks it from here.
    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let shown = this.update(cx, |this, cx| {
                    this.cursor_visible = !this.cursor_visible;
                    cx.notify();
                });
                // An error here only means the editor is gone.
                if shown.is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }
}

fn typed_text(document: &Document, at: Position) -> &str {
    document.text(at.block).map_or("", RichText::as_str)
}
