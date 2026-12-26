//! The `/` menu, the action menu, the emoji picker and the floating toolbar.

use std::{ops::Range, sync::Arc};

use emojis::{Emoji, EmojiVersion};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, MouseMoveEvent, ScrollHandle,
    ScrollStrategy, SharedString, Stateful, UniformListScrollHandle, Window, div, prelude::*, px,
    rems, uniform_list,
};
use tars_core::{
    BlockId, Color, EditKind, Level, MENTION, Mark, Mention, NewBlock, PageId, PageLink, PageRole,
    Position, Tag, TextKind, Tint, date_label, suggest_dates,
};

use super::{Editor, pages::is_in_word, view::Popup};
use crate::{actions::*, movement};

/// Longer text after `/` or `:` is not a search.
const LONGEST_QUERY: usize = 30;
/// Longer text is not the title of a page.
const LONGEST_TITLE: usize = 100;
/// The symbol of a page.
const PAGE: &str = "📄";
const EMOJI_COLUMNS: usize = 9;
/// Size of one emoji in the grid, in rems.
const EMOJI_CELL: f32 = 2.1;

/// What a menu is drawn beside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuPlace {
    Text(Position),
    Selection,
    Row(BlockId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuKind {
    /// Opened by `/` at this place. What follows is the search.
    Commands(Position),
    /// Opened by `:` at this place.
    Emoji {
        at: Position,
        /// Opened from another menu, so it shows even without a search.
        asked_for: bool,
    },
    /// Opened by `[[` or `>>` at this place.
    Pages {
        at: Position,
        trigger: &'static str,
    },
    /// Opened by `@` at this place.
    Mentions(Position),
    /// Opened by `#` at this place.
    Tags(Position),
    /// Picks a page for a block that links to it.
    PageBlock,
    /// Picks the page to move blocks to.
    MoveTo,
    /// Picks the icon of a callout.
    Icon(BlockId),
    Actions,
    Colors,
}

impl MenuKind {
    /// Where a menu that was opened by typing starts, and with what.
    const fn typed(self) -> Option<(Position, &'static str)> {
        match self {
            Self::Commands(at) => Some((at, "/")),
            Self::Emoji { at, .. } => Some((at, ":")),
            Self::Pages { at, trigger } => Some((at, trigger)),
            Self::Mentions(at) => Some((at, "@")),
            Self::Tags(at) => Some((at, "#")),
            Self::PageBlock | Self::MoveTo | Self::Icon(_) | Self::Actions | Self::Colors => None,
        }
    }

    /// Whether this text can be a search in the menu.
    fn accepts(self, query: &str) -> bool {
        if query.contains(['\n', MENTION]) {
            return false;
        }
        match self {
            Self::Pages { .. } => query.len() <= LONGEST_TITLE,
            // `@ home` is not a mention.
            Self::Mentions(_) => query.len() <= LONGEST_TITLE && !query.starts_with(' '),
            Self::Tags(_) => query.chars().all(Tag::allows),
            Self::Commands(_)
            | Self::Emoji { .. }
            | Self::PageBlock
            | Self::MoveTo
            | Self::Icon(_)
            | Self::Actions
            | Self::Colors => query.len() <= LONGEST_QUERY,
        }
    }
}

pub(super) struct Menu {
    kind: MenuKind,
    place: MenuPlace,
    query: String,
    items: Items,
    highlighted: usize,
    scroll: ScrollHandle,
    grid_scroll: UniformListScrollHandle,
}

enum Items {
    Commands(Vec<Item>),
    Emojis(Vec<&'static Emoji>),
}

impl Items {
    const fn len(&self) -> usize {
        match self {
            Self::Commands(items) => items.len(),
            Self::Emojis(items) => items.len(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Insert(NewBlock),
    TurnInto(TextKind),
    Tint(Option<Tint>),
    PickEmoji,
    ChangeIcon,
    Duplicate,
    Delete,
    MoveUp,
    MoveDown,
    Copy,
    Link,
    Mention(Mention),
    /// Makes a page with this title and mentions it.
    MentionNewPage(Arc<str>),
    NewPage,
    TurnIntoPage,
    PickPage,
    PickMoveTo,
    MoveTo(PageId),
    CopyBlockLink,
    /// Types something that opens a menu.
    Type(&'static str),
}

#[derive(Debug, Clone)]
struct Item {
    group: &'static str,
    label: String,
    /// Other words that find it.
    words: &'static str,
    symbol: &'static str,
    /// A shortcut, or where a page is.
    keys: SharedString,
    command: Command,
}

/// Every kind of block with its name, other names, symbol and shortcut.
fn kinds() -> [(
    TextKind,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
); 13] {
    let toggle_heading = |level| TextKind::ToggleHeading { level, open: true };
    let to_do = TextKind::ToDo { checked: false };
    let toggle = TextKind::Toggle { open: true };
    [
        (
            TextKind::Paragraph,
            "Text",
            "plain paragraph",
            "T",
            "Ctrl+Shift+0",
        ),
        (
            TextKind::Heading(Level::One),
            "Heading 1",
            "h1 title #",
            "H1",
            "Ctrl+Shift+1",
        ),
        (
            TextKind::Heading(Level::Two),
            "Heading 2",
            "h2 ##",
            "H2",
            "Ctrl+Shift+2",
        ),
        (
            TextKind::Heading(Level::Three),
            "Heading 3",
            "h3 ###",
            "H3",
            "Ctrl+Shift+3",
        ),
        (
            TextKind::Bullet,
            "Bulleted list",
            "ul point unordered -",
            "•",
            "Ctrl+Shift+5",
        ),
        (
            TextKind::Number,
            "Numbered list",
            "ol ordered 1.",
            "1.",
            "Ctrl+Shift+6",
        ),
        (
            to_do,
            "To-do list",
            "todo task checkbox checklist []",
            "☐",
            "Ctrl+Shift+4",
        ),
        (
            toggle,
            "Toggle list",
            "fold collapse >",
            "▸",
            "Ctrl+Shift+7",
        ),
        (TextKind::Quote, "Quote", "citation blockquote", "❝", ""),
        (TextKind::callout(), "Callout", "note box info tip", "ⓘ", ""),
        (
            toggle_heading(Level::One),
            "Toggle heading 1",
            "h1 fold",
            "▸1",
            "",
        ),
        (
            toggle_heading(Level::Two),
            "Toggle heading 2",
            "h2 fold",
            "▸2",
            "",
        ),
        (
            toggle_heading(Level::Three),
            "Toggle heading 3",
            "h3 fold",
            "▸3",
            "",
        ),
    ]
}

fn turn_into_items() -> impl Iterator<Item = Item> {
    kinds()
        .into_iter()
        .map(|(kind, label, words, symbol, keys)| Item {
            group: "Turn into",
            label: label.into(),
            words,
            symbol,
            keys: keys.into(),
            command: Command::TurnInto(kind),
        })
}

fn color_items() -> impl Iterator<Item = Item> {
    let item = |group, label: String, tint| Item {
        group,
        label,
        words: "color colour highlight",
        symbol: "A",
        keys: SharedString::default(),
        command: Command::Tint(tint),
    };
    let named = |color: Color| {
        let name = color.name();
        name[..1].to_uppercase() + &name[1..]
    };
    let text = Color::ALL
        .into_iter()
        .map(move |color| item("Colour", named(color), Some(Tint::Text(color))));
    let background = Color::ALL.into_iter().map(move |color| {
        let label = format!("{} background", named(color));
        item("Background", label, Some(Tint::Background(color)))
    });
    std::iter::once(item("Colour", "Default colour".into(), None))
        .chain(text)
        .chain(background)
}

fn action(
    label: &str,
    words: &'static str,
    symbol: &'static str,
    keys: &'static str,
    command: Command,
) -> Item {
    Item {
        group: "Actions",
        label: label.into(),
        words,
        symbol,
        keys: keys.into(),
        command,
    }
}

fn action_items() -> [Item; 5] {
    [
        action("Duplicate", "copy", "⧉", "Ctrl+D", Command::Duplicate),
        action("Copy", "clipboard", "⎘", "Ctrl+C", Command::Copy),
        action("Move up", "", "↑", "Ctrl+Shift+Up", Command::MoveUp),
        action("Move down", "", "↓", "Ctrl+Shift+Down", Command::MoveDown),
        action("Delete", "remove", "✕", "Delete", Command::Delete),
    ]
}

fn insert_items() -> impl Iterator<Item = Item> {
    let divider = Item {
        group: "Basic blocks",
        label: "Divider".into(),
        words: "line rule separator ---",
        symbol: "—",
        keys: SharedString::default(),
        command: Command::Insert(NewBlock::Divider),
    };
    let emoji = Item {
        group: "Inline",
        label: "Emoji".into(),
        words: "smiley icon :",
        symbol: "☺",
        keys: SharedString::default(),
        command: Command::PickEmoji,
    };
    kinds()
        .into_iter()
        .map(|(kind, label, words, symbol, keys)| Item {
            group: "Basic blocks",
            label: label.into(),
            words,
            symbol,
            keys: keys.into(),
            command: Command::Insert(NewBlock::Text(kind)),
        })
        .chain([divider, emoji])
}

/// Items about other pages, for the `/` menu.
fn page_items() -> [Item; 4] {
    let item = |group, label: &str, words, symbol, command| Item {
        group,
        label: label.into(),
        words,
        symbol,
        keys: SharedString::default(),
        command,
    };
    let blocks = "Basic blocks";
    [
        item(blocks, "Page", "note subpage new", PAGE, Command::NewPage),
        item(blocks, "Link to page", "note", "↗", Command::PickPage),
        item(
            "Inline",
            "Mention a page or date",
            "today tomorrow link @",
            "@",
            Command::Type("@"),
        ),
        item("Inline", "Tag", "label #", "#", Command::Type("#")),
    ]
}

fn turn_into_page() -> Item {
    Item {
        group: "Turn into",
        ..action(
            "Page",
            "note subpage",
            PAGE,
            "Ctrl+Shift+9",
            Command::TurnIntoPage,
        )
    }
}

fn page_actions() -> [Item; 2] {
    [
        action("Move to", "another page note", "→", "", Command::PickMoveTo),
        action(
            "Copy link to block",
            "anchor url",
            "#",
            "",
            Command::CopyBlockLink,
        ),
    ]
}

/// How well an item fits a search. Lower is better.
fn rank(item: &Item, query: &str) -> Option<usize> {
    let label = item.label.to_lowercase();
    let group = item.group.to_lowercase();
    if label.starts_with(query) {
        Some(0)
    } else if label.split([' ', '-']).any(|word| word.starts_with(query)) {
        Some(1)
    } else if item.words.split(' ').any(|word| word.starts_with(query)) {
        Some(2)
    } else {
        // "turn into quote", "turn quote" and "background red" work too.
        let full = format!("{group} {label}");
        let mut words = full.split([' ', '-']);
        query
            .split(' ')
            .all(|part| words.any(|word| word.starts_with(part)))
            .then_some(3)
    }
}

/// The items that fit a search, with the best group first.
fn search(items: Vec<Item>, query: &str) -> Vec<Item> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return items;
    }
    let mut found: Vec<_> = items
        .into_iter()
        .filter_map(|item| Some((rank(&item, &query)?, item)))
        .collect();
    let mut groups: Vec<(&str, usize)> = Vec::new();
    for (rank, item) in &found {
        match groups.iter_mut().find(|(group, _)| *group == item.group) {
            Some((_, best)) => *best = (*best).min(*rank),
            None => groups.push((item.group, *rank)),
        }
    }
    groups.sort_by_key(|(_, best)| *best);
    found.sort_by_key(|(rank, item)| {
        let group = groups.iter().position(|(group, _)| *group == item.group);
        (group, *rank)
    });
    found.into_iter().map(|(_, item)| item).collect()
}

/// The emoji that the fonts of an up to date Windows 11 can draw.
fn known_emojis() -> impl Iterator<Item = &'static Emoji> {
    emojis::iter().filter(|emoji| emoji.emoji_version() < EmojiVersion::new(16, 0))
}

fn search_emojis(query: &str) -> Vec<&'static Emoji> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return known_emojis().collect();
    }
    let rank = |emoji: &Emoji| {
        let starts = emoji.shortcodes().any(|code| code.starts_with(&query));
        let word = |text: &str| {
            text.split([' ', '_', '-'])
                .any(|word| word.to_lowercase().starts_with(&query))
        };
        if emoji.shortcodes().any(|code| code == query) {
            Some(0)
        } else if starts {
            Some(1)
        } else if word(emoji.name()) || emoji.shortcodes().any(word) {
            Some(2)
        } else {
            None
        }
    };
    let mut found: Vec<_> = known_emojis()
        .filter_map(|emoji| Some((rank(emoji)?, emoji)))
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, emoji)| emoji).collect()
}

impl Menu {
    fn new(kind: MenuKind, place: MenuPlace) -> Self {
        Self {
            kind,
            place,
            query: String::new(),
            items: Items::Commands(Vec::new()),
            highlighted: 0,
            scroll: ScrollHandle::new(),
            grid_scroll: UniformListScrollHandle::new(),
        }
    }

    /// Whether typing goes to the menu instead of the page.
    const fn takes_typing(&self) -> bool {
        match self.kind {
            MenuKind::PageBlock
            | MenuKind::MoveTo
            | MenuKind::Icon(_)
            | MenuKind::Actions
            | MenuKind::Colors => true,
            MenuKind::Commands(_)
            | MenuKind::Emoji { .. }
            | MenuKind::Pages { .. }
            | MenuKind::Mentions(_)
            | MenuKind::Tags(_) => false,
        }
    }

    /// A menu opened by typing goes away while nothing fits the text.
    const fn is_visible(&self) -> bool {
        self.takes_typing() || self.items.len() > 0
    }

    const fn is_grid(&self) -> bool {
        matches!(self.items, Items::Emojis(_))
    }

    fn scroll_to_highlighted(&self) {
        match &self.items {
            Items::Commands(items) => {
                // Group names are rows too.
                let names = items[..items.len().min(self.highlighted + 1)]
                    .chunk_by(|a, b| a.group == b.group)
                    .count();
                let at = if self.highlighted == 0 {
                    0
                } else {
                    self.highlighted + names
                };
                self.scroll.scroll_to_item(at);
            }
            Items::Emojis(_) => self
                .grid_scroll
                .scroll_to_item(self.highlighted / EMOJI_COLUMNS, ScrollStrategy::Nearest),
        }
    }
}

fn mention_page(page: PageId, title: Arc<str>) -> Command {
    let link = PageLink::page(page);
    Command::Mention(Mention::Page { link, title })
}

impl Editor {
    fn open_menu(&mut self, kind: MenuKind, place: MenuPlace, cx: &mut Context<Self>) {
        self.menu = Some(Menu::new(kind, place));
        self.search_menu(cx);
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    pub(super) fn open_actions(&mut self, cx: &mut Context<Self>) {
        self.open_menu_for_targets(MenuKind::Actions, cx);
    }

    fn open_menu_for_targets(&mut self, kind: MenuKind, cx: &mut Context<Self>) {
        if !self.can_edit() || self.marked.is_some() {
            return;
        }
        let place = if self.chosen.is_none() && !self.selection.is_cursor() {
            MenuPlace::Selection
        } else {
            // With whole blocks selected, the cursor is in the last of them.
            let id = self
                .chosen_head()
                .or_else(|| Some(self.rows[self.row_of(self.selection.head.block)?].id));
            let Some(id) = id else {
                return;
            };
            MenuPlace::Row(id)
        };
        self.open_menu(kind, place, cx);
    }

    pub(super) fn open_icons(&mut self, block: BlockId, cx: &mut Context<Self>) {
        if self.can_edit() {
            self.open_menu(MenuKind::Icon(block), MenuPlace::Row(block), cx);
        }
    }

    /// Opens a menu if what was just typed starts one, such as `/` or `[[`.
    pub(super) fn open_typed_menu(&mut self, typed: &str, cx: &mut Context<Self>) {
        let head = self.selection.head;
        let text = super::typed_text(&self.document, head);
        let Some(before) = text[..head.offset].strip_suffix(typed) else {
            return;
        };
        let trigger = match typed {
            "[" => Some("[["),
            ">" => Some(">>"),
            _ => None,
        };
        if let Some(trigger) = trigger {
            if let Some(before) = before.strip_suffix(typed)
                && self.host.is_some()
            {
                let at = Position::new(head.block, before.len());
                self.open_menu(MenuKind::Pages { at, trigger }, MenuPlace::Text(at), cx);
            }
            return;
        }
        // Not in `and/or`, `note:` or a web address.
        if before.ends_with(is_in_word) {
            return;
        }
        let at = Position::new(head.block, before.len());
        let kind = match typed {
            "@" if self.host.is_some() => MenuKind::Mentions(at),
            "#" if self.host.is_some() => MenuKind::Tags(at),
            "/" => MenuKind::Commands(at),
            ":" => MenuKind::Emoji {
                at,
                asked_for: false,
            },
            _ => return,
        };
        self.open_menu(kind, MenuPlace::Text(at), cx);
    }

    /// Call after an edit or when the cursor moves.
    pub(super) fn update_menu(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = &self.menu else {
            return;
        };
        let kind = menu.kind;
        let Some((at, trigger)) = kind.typed() else {
            self.menu = None;
            return;
        };
        let head = self.selection.head;
        let query = (self.selection.is_cursor() && head.block == at.block)
            .then(|| super::typed_text(&self.document, head).get(at.offset..head.offset))
            .flatten()
            .and_then(|typed| typed.strip_prefix(trigger))
            .filter(|query| kind.accepts(query));
        match query {
            Some(query) if query != menu.query => {
                let query = query.to_owned();
                if let Some(menu) = &mut self.menu {
                    menu.query = query;
                }
                self.search_menu(cx);
            }
            Some(_) => {}
            None => self.menu = None,
        }
    }

    /// Pages that fit a search, and one to make a new page with that title.
    fn found_pages(
        &self,
        query: &str,
        command: impl Fn(PageId, Arc<str>) -> Command,
        new: Option<fn(Arc<str>) -> Command>,
        cx: &Context<Self>,
    ) -> Vec<Item> {
        let Some(host) = &self.host else {
            return Vec::new();
        };
        let title = query.trim();
        let found = host.find_pages(title, cx);
        let is_new = !title.is_empty()
            && !found
                .iter()
                .any(|found| found.title.to_lowercase() == title.to_lowercase());
        let item = |label: String, symbol, keys, command| Item {
            group: "Pages",
            label,
            words: "",
            symbol,
            keys,
            command,
        };
        let new = new.filter(|_| is_new).map(|new| {
            let label = format!("New page “{title}”");
            item(label, "+", SharedString::default(), new(title.into()))
        });
        found
            .into_iter()
            .map(|found| {
                let command = command(found.page, found.title.clone());
                item(found.title.to_string(), PAGE, found.place, command)
            })
            .chain(new)
            .collect()
    }

    fn mention_items(&self, query: &str, cx: &Context<Self>) -> Vec<Item> {
        let Some(today) = self.host.as_ref().map(|host| host.today()) else {
            return Vec::new();
        };
        let dates = suggest_dates(query, today)
            .into_iter()
            .map(|(label, date)| Item {
                group: "Dates",
                label,
                words: "",
                symbol: "@",
                keys: date.strftime("%a %-d %b %Y").to_string().into(),
                command: Command::Mention(Mention::Date {
                    date,
                    label: date_label(date, today).into(),
                }),
            });
        let mut items: Vec<_> = dates.collect();
        let is_date = !query.is_empty() && !items.is_empty();
        items.extend(self.found_pages(query, mention_page, Some(Command::MentionNewPage), cx));
        // A sentence that nothing fits is just text with an `@` in it.
        let is_text = query.contains(' ')
            && !is_date
            && matches!(&items[..], [only] if matches!(only.command, Command::MentionNewPage(_)));
        if is_text { Vec::new() } else { items }
    }

    fn tag_items(&self, query: &str, cx: &Context<Self>) -> Vec<Item> {
        let Some(host) = &self.host else {
            return Vec::new();
        };
        let mut tags = host.find_tags(query, cx);
        let typed = query.parse::<Tag>().ok();
        let new = typed.filter(|typed| !tags.iter().any(|tag| tag.is_same(typed)));
        // Whoever typed all of a new tag means that one.
        let at = if tags.iter().any(|tag| tag.as_str().len() == query.len()) {
            tags.len()
        } else {
            0
        };
        tags.splice(at..at, new);
        tags.into_iter()
            .map(|tag| Item {
                group: "Tags",
                label: tag.as_str().to_owned(),
                words: "",
                symbol: "#",
                keys: SharedString::default(),
                command: Command::Mention(Mention::Tag(tag)),
            })
            .collect()
    }

    fn search_menu(&mut self, cx: &Context<Self>) {
        let Some(menu) = &self.menu else {
            return;
        };
        let query = &menu.query;
        let about_pages = match menu.kind {
            MenuKind::Pages { .. } => {
                Some(self.found_pages(query, mention_page, Some(Command::MentionNewPage), cx))
            }
            MenuKind::Mentions(_) => Some(self.mention_items(query, cx)),
            MenuKind::Tags(_) => Some(self.tag_items(query, cx)),
            MenuKind::PageBlock => {
                let insert = |page, title| {
                    Command::Insert(NewBlock::Page {
                        page,
                        title,
                        role: PageRole::Link,
                    })
                };
                Some(self.found_pages(query, insert, None, cx))
            }
            MenuKind::MoveTo => {
                Some(self.found_pages(query, |page, _| Command::MoveTo(page), None, cx))
            }
            MenuKind::Commands(_)
            | MenuKind::Emoji { .. }
            | MenuKind::Icon(_)
            | MenuKind::Actions
            | MenuKind::Colors => None,
        };
        let has_pages = self.host.is_some();
        let has_text = self.chosen.is_none() && !self.selection.is_cursor();
        let callout = self.targets().into_iter().any(|block| {
            matches!(
                self.document.blocks()[block].text_kind(),
                Some(TextKind::Callout { .. })
            )
        });
        let Some(menu) = &mut self.menu else {
            return;
        };
        let query = &menu.query;
        menu.items = match menu.kind {
            MenuKind::Pages { .. }
            | MenuKind::Mentions(_)
            | MenuKind::Tags(_)
            | MenuKind::PageBlock
            | MenuKind::MoveTo => Items::Commands(about_pages.unwrap_or_default()),
            MenuKind::Commands(_) => {
                let items = insert_items()
                    .chain(page_items().into_iter().filter(|_| has_pages))
                    .chain(turn_into_items())
                    .chain(has_pages.then(turn_into_page))
                    .chain(action_items())
                    .chain(page_actions().into_iter().filter(|_| has_pages))
                    .chain(color_items());
                Items::Commands(search(items.collect(), query))
            }
            MenuKind::Actions => {
                let icon = action("Change icon", "emoji", "☺", "", Command::ChangeIcon);
                let link = action("Link", "address url", "↗", "Ctrl+K", Command::Link);
                let items = turn_into_items()
                    .chain(has_pages.then(turn_into_page))
                    .chain(callout.then_some(icon))
                    .chain(has_text.then_some(link))
                    .chain(action_items())
                    .chain(page_actions().into_iter().filter(|_| has_pages))
                    .chain(color_items());
                Items::Commands(search(items.collect(), query))
            }
            MenuKind::Colors => Items::Commands(search(color_items().collect(), query)),
            MenuKind::Emoji { asked_for, .. } => {
                // `:` is common in normal text, so a search must begin first.
                let is_search =
                    query.starts_with(|char: char| char.is_alphabetic()) && !query.contains(' ');
                if asked_for && query.is_empty() || is_search {
                    Items::Emojis(search_emojis(query))
                } else {
                    Items::Emojis(Vec::new())
                }
            }
            MenuKind::Icon(_) => Items::Emojis(search_emojis(query)),
        };
        menu.highlighted = 0;
        menu.scroll_to_highlighted();
    }

    pub(super) fn key_context(&self) -> &'static str {
        match self.menu.as_ref().filter(|menu| menu.is_visible()) {
            Some(menu) if menu.is_grid() => "Editor EditorMenu EditorGrid",
            Some(_) => "Editor EditorMenu",
            None => EDITOR,
        }
    }

    // Typing in a menu

    pub(crate) fn menu_takes_typing(&self) -> bool {
        self.menu.as_ref().is_some_and(Menu::takes_typing)
    }

    /// Whether typed text must not go into the page.
    pub(crate) fn ignores_typing(&self) -> bool {
        self.menu_takes_typing() || self.chosen.is_some()
    }

    /// Returns whether the text went to a menu, or nowhere.
    pub(crate) fn type_in_menu(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if let Some(menu) = self.menu.as_mut().filter(|menu| menu.takes_typing()) {
            let line = text.lines().next().unwrap_or_default();
            menu.query
                .extend(line.chars().filter(|char| !char.is_control()));
            self.search_menu(cx);
            cx.notify();
            return true;
        }
        self.ignores_typing()
    }

    /// Backspace while typing goes to a menu.
    pub(super) fn delete_in_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.menu.as_mut().filter(|menu| menu.takes_typing()) else {
            return false;
        };
        let end = menu.query.len();
        menu.query
            .truncate(movement::previous_grapheme(&menu.query, end));
        self.search_menu(cx);
        cx.notify();
        true
    }

    // Choosing from a menu

    pub(super) fn move_in_menu(&mut self, columns: isize, rows: isize, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        let count = menu.items.len();
        if count == 0 {
            return;
        }
        let step = if menu.is_grid() {
            rows * EMOJI_COLUMNS as isize + columns
        } else {
            rows
        };
        let next = menu.highlighted.checked_add_signed(step);
        menu.highlighted = match next {
            Some(next) if next < count => next,
            // A list goes round. A grid stops at its edges.
            _ if menu.is_grid() && step > 0 => count - 1,
            _ if menu.is_grid() => 0,
            Some(_) => 0,
            None => count - 1,
        };
        menu.scroll_to_highlighted();
        cx.notify();
    }

    fn highlight(&mut self, item: usize, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.menu
            && menu.highlighted != item
        {
            menu.highlighted = item;
            cx.notify();
        }
    }

    pub(super) fn pick_in_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        cx.notify();
        // The text that was typed to find this item, which goes away.
        let head = self.selection.head;
        let typed = menu.kind.typed().map_or(head, |(at, _)| at)..head;
        match menu.items {
            Items::Emojis(emojis) => {
                let Some(emoji) = emojis.get(menu.highlighted) else {
                    return;
                };
                let icon: Arc<str> = emoji.as_str().into();
                if let MenuKind::Icon(block) = menu.kind {
                    self.set_icon(block, &icon, window, cx);
                } else {
                    let style = self.typing_style(&(typed.start..typed.start));
                    let text = tars_core::RichText::styled(&icon, &style);
                    self.replace(typed, vec![text], EditKind::Other, window, cx);
                }
            }
            Items::Commands(items) => {
                if let Some(item) = items.get(menu.highlighted) {
                    self.run(item.command.clone(), typed, window, cx);
                }
            }
        }
    }

    fn run(
        &mut self,
        command: Command,
        typed: Range<Position>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Command::Insert(new) = command {
            return self.edit(window, cx, |document, selection| {
                document.insert_new(&typed, new, selection)
            });
        }
        match command {
            Command::Mention(mention) => {
                return self.insert_mention(typed, mention, window, cx);
            }
            Command::MentionNewPage(title) => {
                let Some(host) = self.host.clone() else {
                    return;
                };
                let page = PageId::new();
                host.create_page(page, &title, Vec::new(), false, cx);
                let link = PageLink::page(page);
                return self.insert_mention(typed, Mention::Page { link, title }, window, cx);
            }
            Command::NewPage => return self.add_page(&typed, window, cx),
            _ => {}
        }
        if typed.start < typed.end {
            self.replace(typed, Vec::new(), EditKind::Other, window, cx);
        }
        match command {
            Command::Insert(_)
            | Command::Mention(_)
            | Command::MentionNewPage(_)
            | Command::NewPage => {}
            Command::TurnIntoPage => self.turn_into_page(&TurnIntoPage, window, cx),
            Command::PickPage => {
                let at = MenuPlace::Text(self.selection.head);
                self.open_menu(MenuKind::PageBlock, at, cx);
            }
            Command::PickMoveTo => self.open_menu_for_targets(MenuKind::MoveTo, cx),
            Command::MoveTo(page) => self.move_to_page(page, window, cx),
            Command::CopyBlockLink => self.copy_link_to_block(cx),
            Command::Type(trigger) => {
                let at = self.selection.head;
                self.replace(at..at, vec![trigger.into()], EditKind::Other, window, cx);
                self.open_typed_menu(trigger, cx);
            }
            Command::TurnInto(kind) => self.turn_into(&kind, window, cx),
            Command::Tint(tint) => self.set_tint(tint, window, cx),
            Command::Duplicate => self.duplicate(&Duplicate, window, cx),
            Command::Delete => self.delete_blocks(window, cx),
            Command::MoveUp => self.move_blocks_by_one(false, window, cx),
            Command::MoveDown => self.move_blocks_by_one(true, window, cx),
            Command::Link => self.edit_link(&EditLink, window, cx),
            Command::Copy => {
                if self.chosen.is_none() && self.selection.is_cursor() {
                    self.choose_blocks(&self.targets(), cx);
                }
                self.copy(&Copy, window, cx);
            }
            Command::ChangeIcon => {
                let callout = self.targets().into_iter().find_map(|block| {
                    let block = &self.document.blocks()[block];
                    matches!(block.text_kind(), Some(TextKind::Callout { .. })).then_some(block.id)
                });
                if let Some(block) = callout {
                    self.open_icons(block, cx);
                }
            }
            Command::PickEmoji => {
                let at = self.selection.head;
                self.replace(at..at, vec![":".into()], EditKind::Other, window, cx);
                let kind = MenuKind::Emoji {
                    at,
                    asked_for: true,
                };
                self.open_menu(kind, MenuPlace::Text(at), cx);
            }
        }
    }

    // Drawing

    /// A box over the page. Clicks inside it don't reach the page.
    fn popup_box(&self) -> Div {
        div()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .bg(self.style.popover)
            .text_color(self.style.text)
            .border_1()
            .border_color(self.style.border)
            .rounded(px(6.))
            .shadow_lg()
            .text_size(rems(0.875))
            .line_height(rems(1.25))
            .cursor_default()
    }

    pub(super) fn render_menu(&self, cx: &Context<Self>) -> Option<Popup> {
        let menu = self.menu.as_ref().filter(|menu| menu.is_visible())?;
        let search = menu.takes_typing().then(|| {
            let (text, color) = if menu.query.is_empty() {
                ("Type to search".into(), self.style.muted)
            } else {
                (menu.query.clone(), self.style.text)
            };
            div()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(self.style.border)
                .text_color(color)
                .child(text)
        });
        let nothing = (menu.items.len() == 0)
            .then(|| div().p_3().text_color(self.style.muted).child("No results"));
        let items = match &menu.items {
            _ if nothing.is_some() => None,
            Items::Commands(items) => Some(self.render_items(menu, items, cx)),
            Items::Emojis(emojis) => Some(Self::render_emojis(menu, emojis.len(), cx)),
        };
        let content = self
            .popup_box()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_menu(cx)))
            .w(rems(20.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .children(search)
            .children(nothing)
            .children(items);
        Some(Popup::new(cx.entity(), menu.place, false, content))
    }

    fn render_items(&self, menu: &Menu, items: &[Item], cx: &Context<Self>) -> AnyElement {
        let mut rows = Vec::new();
        let mut group = "";
        for (index, item) in items.iter().enumerate() {
            if item.group != group {
                group = item.group;
                rows.push(
                    div()
                        .flex_none()
                        .px_2()
                        .pt_2()
                        .pb_1()
                        .text_size(rems(0.75))
                        .text_color(self.style.muted)
                        .child(group)
                        .into_any_element(),
                );
            }
            let row = self
                .menu_row(index, index == menu.highlighted, cx)
                .px_2()
                .py(px(5.))
                .gap_2()
                .child(self.render_symbol(item))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(item.label.clone()),
                )
                .child(
                    div()
                        .max_w(rems(8.))
                        .truncate()
                        .text_size(rems(0.75))
                        .text_color(self.style.muted)
                        .child(item.keys.clone()),
                );
            rows.push(row.into_any_element());
        }
        div()
            .id("menu-items")
            .flex()
            .flex_col()
            .p_1()
            .max_h(rems(22.))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .children(rows)
            .into_any_element()
    }

    /// Something in a menu that can be highlighted and clicked.
    fn menu_row(&self, index: usize, is_highlighted: bool, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id(("menu-item", index))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(4.))
            .cursor_pointer()
            .when(is_highlighted, |row| row.bg(self.style.hover))
            .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                this.highlight(index, cx);
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.highlight(index, cx);
                this.pick_in_menu(window, cx);
            }))
    }

    fn render_symbol(&self, item: &Item) -> Div {
        let symbol = div()
            .size(rems(1.5))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .border_1()
            .border_color(self.style.border)
            .text_size(rems(0.8));
        let symbol = match item.command {
            Command::Tint(Some(Tint::Text(color))) => {
                symbol.text_color(self.style.text_tint(color))
            }
            Command::Tint(Some(Tint::Background(color))) => {
                symbol.bg(self.style.background_tint(color))
            }
            _ => symbol,
        };
        symbol.child(item.symbol)
    }

    fn render_emojis(menu: &Menu, count: usize, cx: &Context<Self>) -> AnyElement {
        let rows = count.div_ceil(EMOJI_COLUMNS);
        let shown = rows.min(7) as f32;
        uniform_list(
            "emojis",
            rows,
            cx.processor(|this, rows: Range<usize>, _, cx| {
                rows.map(|row| this.render_emoji_row(row, cx)).collect()
            }),
        )
        .track_scroll(&menu.grid_scroll)
        .h(rems(EMOJI_CELL * shown))
        .m_1()
        .into_any_element()
    }

    fn render_emoji_row(&self, row: usize, cx: &Context<Self>) -> Div {
        let line = div().flex().h(rems(EMOJI_CELL));
        let Some(menu) = &self.menu else {
            return line;
        };
        let Items::Emojis(emojis) = &menu.items else {
            return line;
        };
        let start = row * EMOJI_COLUMNS;
        let cells = emojis.iter().enumerate().skip(start).take(EMOJI_COLUMNS);
        line.children(cells.map(|(index, emoji)| {
            self.menu_row(index, index == menu.highlighted, cx)
                .size(rems(EMOJI_CELL))
                .justify_center()
                .text_size(rems(1.25))
                .child(emoji.as_str())
        }))
    }

    /// Buttons over the selected text.
    pub(super) fn render_toolbar(&self, window: &Window, cx: &Context<Self>) -> Option<Popup> {
        let is_shown = self.can_edit()
            && self.chosen.is_none()
            && !self.selection.is_cursor()
            && self.marked.is_none()
            && self.menu.is_none()
            && !self.is_dragging()
            && self.focus.is_focused(window);
        if !is_shown {
            return None;
        }
        let range = self.selection.range();
        let button = |id: &'static str| {
            div()
                .id(id)
                .min_w(rems(1.75))
                .h(rems(1.75))
                .px_1()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|button| button.bg(self.style.hover))
        };
        let mark = |id: &'static str, label: &'static str, mark: Mark| {
            let is_on = self.document.has_mark(&range, mark);
            button(id)
                .when(is_on, |button| button.text_color(self.style.accent))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| this.toggle(mark, window, cx)))
        };
        let line = || div().w(px(1.)).h(rems(1.25)).mx_1().bg(self.style.border);
        let kind = self.document.blocks()[range.start.block].text_kind()?;
        let name = kinds()
            .into_iter()
            .find(|(other, ..)| other.is_same_type(kind))
            .map_or("Text", |(_, name, ..)| name);
        let content =
            self.popup_box()
                .flex()
                .items_center()
                .p_1()
                .whitespace_nowrap()
                .child(
                    button("toolbar-kind")
                        .px_2()
                        .child(SharedString::from(format!("{name} ▾")))
                        .on_click(cx.listener(|this, _, _, cx| this.open_actions(cx))),
                )
                .child(line())
                .child(mark("toolbar-bold", "B", Mark::Bold).font_weight(FontWeight::BOLD))
                .child(mark("toolbar-italic", "I", Mark::Italic).italic())
                .child(mark("toolbar-underline", "U", Mark::Underline).underline())
                .child(mark("toolbar-strikethrough", "S", Mark::Strikethrough).line_through())
                .child(mark("toolbar-code", "<>", Mark::Code))
                .child(line())
                .child(button("toolbar-link").px_2().child("Link").on_click(
                    cx.listener(|this, _, window, cx| this.edit_link(&EditLink, window, cx)),
                ))
                .child(
                    button("toolbar-color")
                        .px_2()
                        .child("A ▾")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_menu_for_targets(MenuKind::Colors, cx);
                        })),
                );
        Some(Popup::new(cx.entity(), MenuPlace::Selection, true, content))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_without_a_picture_are_left_out() {
        let all = search_emojis("");
        assert!(all.len() > 1_500);
        assert!(!all.iter().any(|emoji| emoji.as_str() == "\u{1fae9}"));
    }

    fn labels(query: &str) -> Vec<String> {
        let items = insert_items()
            .chain(turn_into_items())
            .chain(action_items())
            .chain(color_items());
        search(items.collect(), query)
            .into_iter()
            .map(|item| format!("{}: {}", item.group, item.label))
            .collect()
    }

    #[test]
    fn menu_search_puts_the_obvious_item_first() {
        for (query, first) in [
            ("h1", "Basic blocks: Heading 1"),
            ("todo", "Basic blocks: To-do list"),
            ("to-do", "Basic blocks: To-do list"),
            ("bul", "Basic blocks: Bulleted list"),
            ("red", "Colour: Red"),
            ("red back", "Background: Red background"),
            ("turn into quote", "Turn into: Quote"),
            ("dup", "Actions: Duplicate"),
            ("emoji", "Inline: Emoji"),
        ] {
            assert_eq!(
                labels(query).first().map(String::as_str),
                Some(first),
                "{query}"
            );
        }
        assert_eq!(labels("zzz"), Vec::<String>::new());
    }

    #[test]
    fn emoji_search_knows_common_names() {
        assert_eq!(search_emojis("tada")[0].as_str(), "🎉");
        assert_eq!(search_emojis("rocket")[0].as_str(), "🚀");
        assert!(search_emojis("qqqq").is_empty());
        assert!(search_emojis("").len() > 1_000);
    }
}
