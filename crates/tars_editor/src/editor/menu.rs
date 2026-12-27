//! The `/` menu, the action menu, the emoji picker and the floating toolbar.

use std::{ops::Range, sync::Arc};

use emojis::Emoji;
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, MouseMoveEvent, Role, ScrollHandle,
    ScrollStrategy, SharedString, Stateful, UniformListScrollHandle, Window, div, img, prelude::*,
    px, rems, uniform_list,
};
use jiff::civil::{Date, DateTime, Time};
use tars_core::{
    Align, Block, BlockId, BlockKind, Bookmark, CodeView, Color, EditKind, Embed, FileHash, Level,
    Line, MENTION, Mark, Media, MediaKind, Mention, NewBlock, PageId, PageLink, PageRole, Place,
    Position, Remind, RichText, Shape, SyncRole, Table, TableSize, Tag, TextKind, Tint,
    moment_label, parse_moment, suggest_dates,
};
use tars_data::Layout;

use super::{
    Ask, Editor,
    media::MediaCommand,
    pages::is_in_word,
    tables::{TableCommand, TablePart},
    view::Popup,
};
use crate::{EditorEvent, NewDatabase, actions::*, emoji::find_emojis, movement};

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
    /// The first line of a block.
    Row(BlockId),
    /// A cell, or a block that is not text.
    Block(BlockId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuKind {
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
    /// Picks the database to show here too.
    LinkDatabase,
    /// Picks the icon of a callout.
    Icon(BlockId),
    /// What can be done with a part of a table.
    Table(BlockId, TablePart),
    /// What can be done with a picture or file.
    Media(BlockId),
    /// What can be done with a bookmark or web page.
    Web(BlockId),
    /// What can be done with synced blocks.
    Synced(BlockId),
    /// Picks the language of some code.
    Language(BlockId),
    /// What a pasted web address, which ends at the cursor, can be.
    Pasted(Position),
    /// Other spellings of the word between these places.
    Spelling(Position, Position),
    /// Picks an emoji to react with.
    Reaction,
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
            Self::PageBlock
            | Self::MoveTo
            | Self::LinkDatabase
            | Self::Icon(_)
            | Self::Table(..)
            | Self::Media(_)
            | Self::Web(_)
            | Self::Synced(_)
            | Self::Language(_)
            | Self::Pasted(_)
            | Self::Spelling(..)
            | Self::Reaction
            | Self::Actions
            | Self::Colors => None,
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
            | Self::LinkDatabase
            | Self::Icon(_)
            | Self::Table(..)
            | Self::Media(_)
            | Self::Web(_)
            | Self::Synced(_)
            | Self::Language(_)
            | Self::Pasted(_)
            | Self::Spelling(..)
            | Self::Reaction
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
    Emojis(Vec<Choice>),
}

/// An emoji to pick.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    Known(&'static Emoji),
    Custom { name: Arc<str>, hash: FileHash },
}

fn known(query: &str) -> impl Iterator<Item = Choice> {
    find_emojis(query).into_iter().map(Choice::Known)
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
    /// A database shown whole, or as a line that opens it.
    NewDatabase(NewDatabase, PageRole),
    /// Shows a database that lives here whole, or as a line that opens it.
    ShowDatabase(BlockId, PageRole),
    TableToDatabase(BlockId),
    TurnIntoPage,
    PickPage,
    PickDatabase,
    PickMoveTo,
    MoveTo(PageId),
    CopyBlockLink,
    /// Types something that opens a menu.
    Type(&'static str),
    /// Adds a block and asks what it should show.
    InsertAndAsk(BlockKind),
    /// Adds a drawing and opens it.
    Draw,
    InlineEquation,
    Sync,
    Table(BlockId, TableCommand),
    Media(BlockId, MediaCommand),
    Language(BlockId, SharedString),
    Caption(BlockId),
    WebAddress(BlockId),
    /// Shows a web page live, or as a card.
    WebAs(BlockId, WebAs),
    CopySynced(BlockId),
    Unsync(BlockId),
    /// Leaves a pasted address as it is.
    KeepAddress,
    PastedAs(Position, PastedAs),
    /// Puts a word between these places.
    Correct(Position, Position, String),
    /// Accepts the word there, for good or only for now.
    Learn(Position, Position, bool),
    MoreActions,
    Comment,
    PickReaction,
}

impl Command {
    /// Whether it is also for pages that can only hold text.
    const fn is_text(&self) -> bool {
        !matches!(
            self,
            Self::NewPage
                | Self::NewDatabase(..)
                | Self::TurnIntoPage
                | Self::TableToDatabase(_)
                | Self::PickDatabase
                | Self::Sync
                | Self::Draw
                | Self::InsertAndAsk(BlockKind::Media(_))
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WebAs {
    Bookmark,
    Embed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PastedAs {
    Mention,
    Web(WebAs),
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
); 14] {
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
        (TextKind::code(), "Code", "program source ```", "{}", ""),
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

/// Blocks that are more than text, for the `/` menu.
fn rich_items() -> Vec<Item> {
    let item = |group, label: String, words, symbol, command| Item {
        group,
        label,
        words,
        symbol,
        keys: SharedString::default(),
        command,
    };
    let block = |kind| Command::Insert(NewBlock::of(kind));
    let media = |label: &str, words, symbol, kind| {
        let command = Command::InsertAndAsk(BlockKind::Media(Box::new(Media::empty(kind))));
        item("Media", label.into(), words, symbol, command)
    };
    let more = "Advanced";
    let mermaid = TextKind::Code {
        language: "mermaid".into(),
        wrap: false,
        view: CodeView::Split,
    };
    let columns = (2..=5).map(|count| {
        let command = Command::Insert(NewBlock::columns(count));
        item(
            "Layout",
            format!("{count} columns"),
            "side by side",
            "▥",
            command,
        )
    });
    let mut items = vec![
        item(
            "Basic blocks",
            "Table".into(),
            "grid rows cells simple",
            "▦",
            Command::Insert(NewBlock::table()),
        ),
        media("Image", "picture photo upload", "▣", MediaKind::Image),
        item(
            "Media",
            "Drawing".into(),
            "draw sketch whiteboard canvas shapes arrows flowchart diagram pen excalidraw draw.io",
            "✎",
            Command::Draw,
        ),
        media("Video", "film movie mp4", "▶", MediaKind::Video),
        media("Audio", "sound music mp3", "♪", MediaKind::Audio),
        media("File", "attachment upload document", "⎙", MediaKind::File),
        media("PDF", "document pages", "▤", MediaKind::Pdf),
        item(
            "Media",
            "Web bookmark".into(),
            "link url card site",
            "⚑",
            Command::InsertAndAsk(BlockKind::Bookmark(Box::default())),
        ),
        item(
            "Media",
            "Embed".into(),
            "web page url live youtube figma maps",
            "⌗",
            Command::InsertAndAsk(BlockKind::Embed(Box::new(Embed::new("".into())))),
        ),
        item(
            more,
            "Block equation".into(),
            "math latex formula tex",
            "∑",
            Command::InsertAndAsk(BlockKind::Equation("".into())),
        ),
        item(
            more,
            "Button".into(),
            "steps insert add edit open",
            "◉",
            Command::InsertAndAsk(BlockKind::Button("{}".into())),
        ),
        item(
            more,
            "Table of contents".into(),
            "outline toc headings",
            "≡",
            block(BlockKind::Contents),
        ),
        item(
            more,
            "Breadcrumb".into(),
            "path parents",
            "»",
            block(BlockKind::Breadcrumb),
        ),
        item(
            more,
            "Synced block".into(),
            "copy mirror same",
            "⟳",
            Command::Sync,
        ),
        item(
            more,
            "Mermaid diagram".into(),
            "code flowchart chart graph",
            "◇",
            Command::Insert(NewBlock::Text(mermaid)),
        ),
    ];
    items.extend(columns);
    items.push(Item {
        keys: "Ctrl+Shift+E".into(),
        ..item(
            "Inline",
            "Inline equation".into(),
            "math latex formula tex $$",
            "√",
            Command::InlineEquation,
        )
    });
    items
}

fn sync_item() -> Item {
    Item {
        group: "Turn into",
        ..action("Synced block", "copy mirror", "⟳", "", Command::Sync)
    }
}

/// The colours, for whatever `command` changes.
fn colors_for(command: impl Fn(Option<Tint>) -> Command) -> impl Iterator<Item = Item> {
    color_items().map(move |item| {
        let Command::Tint(tint) = item.command else {
            return item;
        };
        Item {
            command: command(tint),
            ..item
        }
    })
}

/// What the menu of a part of a table offers.
fn table_items(
    id: BlockId,
    size: TableSize,
    table: &Table,
    part: TablePart,
    merged: bool,
) -> Vec<Item> {
    let run = |label: &str, words, symbol, command| {
        action(label, words, symbol, "", Command::Table(id, command))
    };
    let on = |is_on: bool| if is_on { "✓" } else { "" };
    let settings = [
        Item {
            group: "Table",
            ..run(
                "Header row",
                "title",
                on(table.header_row),
                TableCommand::HeaderRow,
            )
        },
        Item {
            group: "Table",
            ..run(
                "Header column",
                "title",
                on(table.header_column),
                TableCommand::HeaderColumn,
            )
        },
        Item {
            group: "Table",
            ..run(
                "Fit to page width",
                "wide",
                on(table.fit_width),
                TableCommand::FitWidth,
            )
        },
    ];
    let end = Place {
        row: size.rows - 1,
        column: size.columns - 1,
    };
    let (from, to, mut items) = match part {
        TablePart::Line(line, at) => {
            let (from, to, before, after) = match line {
                Line::Row => (
                    Place { row: at, column: 0 },
                    Place { row: at, ..end },
                    "Insert above",
                    "Insert below",
                ),
                Line::Column => (
                    Place { row: 0, column: at },
                    Place { column: at, ..end },
                    "Insert left",
                    "Insert right",
                ),
            };
            let items = vec![
                run(before, "add", "+", TableCommand::Insert(line, at)),
                run(after, "add", "+", TableCommand::Insert(line, at + 1)),
                run("Duplicate", "copy", "⧉", TableCommand::Duplicate(line, at)),
                run(
                    "Clear contents",
                    "empty",
                    "⌫",
                    TableCommand::Clear(from, to),
                ),
                run("Delete", "remove", "✕", TableCommand::Remove(line, at)),
            ];
            (from, to, items)
        }
        TablePart::Cells(from, to) => {
            let mut items = Vec::new();
            if from != to {
                items.push(run(
                    "Merge cells",
                    "join",
                    "⊞",
                    TableCommand::Merge(from, to),
                ));
            }
            if merged {
                items.push(run(
                    "Unmerge cells",
                    "split",
                    "⊟",
                    TableCommand::Unmerge(from),
                ));
            }
            items.push(run(
                "Clear contents",
                "empty",
                "⌫",
                TableCommand::Clear(from, to),
            ));
            (from, to, items)
        }
    };
    items.extend(settings);
    items.extend(colors_for(move |tint| {
        Command::Table(id, TableCommand::Tint(from, to, tint))
    }));
    items
}

/// What the menu of a picture or file offers.
fn media_items(id: BlockId, media: &Media) -> Vec<Item> {
    let run = |label: &str, words, symbol, command| {
        action(label, words, symbol, "", Command::Media(id, command))
    };
    let on = |is_on: bool| if is_on { "✓" } else { "" };
    let mut items = Vec::new();
    let has_size = matches!(media.kind, MediaKind::Image | MediaKind::Video);
    if media.file.is_some() {
        items.push(run("Open", "original app", "↗", MediaCommand::Open));
        items.push(run("Download", "save copy", "↓", MediaCommand::Download));
        items.push(run("Caption", "text below", "T", MediaCommand::Caption));
    }
    if media.is_drawing() {
        items.push(run(
            "Edit drawing",
            "draw change sketch",
            "✎",
            MediaCommand::Draw,
        ));
    }
    if media.kind == MediaKind::Image && media.file.is_some() {
        items.extend([
            run(
                "Full screen",
                "large zoom space",
                "⛶",
                MediaCommand::FullScreen,
            ),
            run("Copy picture", "clipboard", "⎘", MediaCommand::CopyPicture),
            run("Crop", "cut trim", "▣", MediaCommand::Crop),
            run(
                "Alt text",
                "description accessibility",
                "A",
                MediaCommand::Alt,
            ),
            run("Link", "address url", "↗", MediaCommand::Link),
        ]);
        if media.crop.is_some() {
            items.push(run(
                "Show whole picture",
                "uncrop",
                "▢",
                MediaCommand::Uncrop,
            ));
        }
    }
    items.push(run("Replace", "change file", "⇄", MediaCommand::Pick));
    items.push(run(
        "Replace from link",
        "change url",
        "⇄",
        MediaCommand::FromLink,
    ));
    if has_size {
        for align in Align::ALL {
            let label = match align {
                Align::Left => "Left",
                Align::Center => "Centre",
                Align::Right => "Right",
            };
            let symbol = on(media.align == align);
            items.push(Item {
                group: "Position",
                ..run(label, "align", symbol, MediaCommand::Align(align))
            });
        }
        if media.width.is_some() {
            items.push(Item {
                group: "Position",
                ..run("Original size", "reset width", "", MediaCommand::OwnSize)
            });
        }
    }
    if media.kind == MediaKind::Image {
        for shape in Shape::ALL {
            let label = match shape {
                Shape::Rectangle => "Rectangle",
                Shape::Rounded => "Rounded",
                Shape::Circle => "Circle",
            };
            let symbol = on(media.shape == shape);
            items.push(Item {
                group: "Shape",
                ..run(label, "mask", symbol, MediaCommand::Shape(shape))
            });
        }
    }
    items
}

fn web_items(id: BlockId, embeds: bool) -> Vec<Item> {
    let mut items = vec![if embeds {
        let command = Command::WebAs(id, WebAs::Bookmark);
        action("Turn into bookmark", "card", "⚑", "", command)
    } else {
        let command = Command::WebAs(id, WebAs::Embed);
        action("Turn into embed", "live page", "⌗", "", command)
    }];
    if embeds {
        items.push(action(
            "Caption",
            "text below",
            "T",
            "",
            Command::Caption(id),
        ));
    }
    items.push(action(
        "Change address",
        "url link",
        "↗",
        "",
        Command::WebAddress(id),
    ));
    items
}

fn pasted_items(at: Position) -> Vec<Item> {
    let item = |label: &str, words, symbol, command| Item {
        group: "Paste as",
        ..action(label, words, symbol, "", command)
    };
    let web = |web| Command::PastedAs(at, PastedAs::Web(web));
    vec![
        item("Web address", "url link", "↗", Command::KeepAddress),
        item(
            "Mention",
            "title name",
            "@",
            Command::PastedAs(at, PastedAs::Mention),
        ),
        item("Bookmark", "card", "⚑", web(WebAs::Bookmark)),
        item("Embed", "live page", "⌗", web(WebAs::Embed)),
    ]
}

fn database_items() -> impl Iterator<Item = Item> {
    let views = Layout::ALL.map(|layout| {
        let (words, symbol) = match layout {
            Layout::Table => ("database inline grid spreadsheet", "▦"),
            Layout::Board => ("database inline kanban", "▥"),
            Layout::List => ("database inline", "☰"),
            Layout::Gallery => ("database inline cards", "▣"),
            Layout::Calendar => ("database inline month date", "▦"),
            Layout::Timeline => ("database inline gantt date", "▤"),
            Layout::Chart => ("database inline graph bar line donut", "◔"),
            Layout::Form => ("database inline questions survey", "☑"),
        };
        Item {
            group: "Databases",
            ..action(
                &format!("{} view", layout.label()),
                words,
                symbol,
                "",
                Command::NewDatabase(NewDatabase::Blank(layout), PageRole::Inline),
            )
        }
    });
    let page = Item {
        group: "Databases",
        ..action(
            "Database",
            "full page table",
            "▤",
            "",
            Command::NewDatabase(NewDatabase::Blank(Layout::Table), PageRole::SubPage),
        )
    };
    let linked = Item {
        group: "Databases",
        ..action(
            "Linked view of database",
            "existing source inline",
            "↗",
            "",
            Command::PickDatabase,
        )
    };
    views.into_iter().chain([page, linked])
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

fn page_actions() -> [Item; 4] {
    [
        action(
            "Comment",
            "note discuss",
            "💬",
            "Ctrl+Shift+M",
            Command::Comment,
        ),
        action("React", "emoji thumbs", "☺", "", Command::PickReaction),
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

fn date_item(
    group: &'static str,
    date: Date,
    time: Option<Time>,
    remind: Option<Remind>,
    today: Date,
) -> Item {
    let label = moment_label(date, time, today);
    Item {
        group,
        label: label.clone(),
        words: "",
        symbol: if remind.is_some() { "⏰" } else { "@" },
        keys: date.strftime("%a %-d %b %Y").to_string().into(),
        command: Command::Mention(Mention::Date {
            date,
            label: label.into(),
            time,
            remind,
        }),
    }
}

/// Reminders for `@remind` and `@remind tomorrow 9am`. Empty for other text.
fn reminder_items(query: &str, now: DateTime) -> Vec<Item> {
    let lower = query.to_lowercase();
    let (word, rest) = lower.split_once(' ').unwrap_or((&lower, ""));
    if word.len() < 3 || !"remind".starts_with(word) && word != "reminder" {
        return Vec::new();
    }
    let rest = rest.trim();
    let today = now.date();
    let typed = parse_moment(rest, now);
    let moments: Vec<(Date, Option<Time>)> = match typed {
        Some(moment) => vec![moment],
        None => suggest_dates(rest, today)
            .into_iter()
            .map(|(_, date)| (date, None))
            // Its time, 9 in the morning, may be over.
            .filter(|(date, _)| Remind(0).at(*date, None).is_some_and(|at| at > now))
            .collect(),
    };
    moments
        .into_iter()
        .map(|(date, time)| date_item("Remind me", date, time, Some(Remind(0)), today))
        .collect()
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
            | MenuKind::LinkDatabase
            | MenuKind::Icon(_)
            | MenuKind::Table(..)
            | MenuKind::Media(_)
            | MenuKind::Web(_)
            | MenuKind::Synced(_)
            | MenuKind::Language(_)
            | MenuKind::Spelling(..)
            | MenuKind::Reaction
            | MenuKind::Actions
            | MenuKind::Colors => true,
            MenuKind::Commands(_)
            | MenuKind::Emoji { .. }
            | MenuKind::Pages { .. }
            | MenuKind::Mentions(_)
            | MenuKind::Pasted(_)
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
    pub(super) fn open_menu(&mut self, kind: MenuKind, place: MenuPlace, cx: &mut Context<Self>) {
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
        let Some(now) = self.host.as_ref().map(|host| host.now()) else {
            return Vec::new();
        };
        let today = now.date();
        let reminders = reminder_items(query, now);
        if !reminders.is_empty() {
            return reminders;
        }
        let with_time = parse_moment(query, now)
            .and_then(|(date, time)| Some(date_item("Dates", date, Some(time?), None, today)));
        let dates = suggest_dates(query, today)
            .into_iter()
            .map(|(label, date)| Item {
                label,
                ..date_item("Dates", date, None, None, today)
            });
        let mut items: Vec<_> = dates.chain(with_time).collect();
        let is_date = !query.is_empty() && !items.is_empty();
        items.extend(self.found_pages(query, mention_page, Some(Command::MentionNewPage), cx));
        // A sentence that nothing fits is just text with an `@` in it.
        let is_text = query.contains(' ')
            && !is_date
            && matches!(&items[..], [only] if matches!(only.command, Command::MentionNewPage(_)));
        if is_text { Vec::new() } else { items }
    }

    /// Custom emoji that fit what was typed.
    fn found_emoji(&self, cx: &Context<Self>) -> Vec<Choice> {
        let (Some(menu), Some(host)) = (&self.menu, &self.host) else {
            return Vec::new();
        };
        if !matches!(menu.kind, MenuKind::Emoji { .. }) {
            return Vec::new();
        }
        host.find_emoji(&menu.query, cx)
            .into_iter()
            .map(|(name, hash)| Choice::Custom { name, hash })
            .collect()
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
            MenuKind::LinkDatabase => {
                let found = self
                    .host
                    .as_ref()
                    .map(|host| host.find_databases(query, cx));
                let items = found.into_iter().flatten().map(|found| Item {
                    group: "Databases",
                    label: found.title.to_string(),
                    words: "",
                    symbol: "▤",
                    keys: found.place,
                    command: Command::NewDatabase(
                        NewDatabase::Linked(found.page),
                        PageRole::Inline,
                    ),
                });
                Some(items.collect())
            }
            MenuKind::Commands(_)
            | MenuKind::Emoji { .. }
            | MenuKind::Icon(_)
            | MenuKind::Table(..)
            | MenuKind::Media(_)
            | MenuKind::Web(_)
            | MenuKind::Synced(_)
            | MenuKind::Language(_)
            | MenuKind::Pasted(_)
            | MenuKind::Spelling(..)
            | MenuKind::Reaction
            | MenuKind::Actions
            | MenuKind::Colors => None,
        };
        let custom = self.found_emoji(cx);
        let about_block = self.items_for_block(menu.kind);
        let has_pages = self.host.is_some();
        let only_text = self
            .host
            .as_ref()
            .is_some_and(|host| host.holds_only_text(cx));
        let fits = |item: &Item| !only_text || item.command.is_text();
        let database = self.chosen_database(cx);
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
            | MenuKind::MoveTo
            | MenuKind::LinkDatabase => Items::Commands(about_pages.unwrap_or_default()),
            MenuKind::Table(..)
            | MenuKind::Media(_)
            | MenuKind::Web(_)
            | MenuKind::Synced(_)
            | MenuKind::Language(_)
            | MenuKind::Spelling(..)
            | MenuKind::Pasted(_) => Items::Commands(search(about_block, query)),
            MenuKind::Commands(_) => {
                let items = insert_items()
                    .chain(rich_items().into_iter().filter(|item| {
                        let is_button =
                            matches!(item.command, Command::InsertAndAsk(BlockKind::Button(_)));
                        has_pages || !is_button
                    }))
                    .chain(page_items().into_iter().filter(|_| has_pages))
                    .chain(database_items().filter(|_| has_pages))
                    .chain(turn_into_items())
                    .chain([sync_item()])
                    .chain(has_pages.then(turn_into_page))
                    .chain(action_items())
                    .chain(page_actions().into_iter().filter(|_| has_pages))
                    .chain(color_items());
                Items::Commands(search(items.filter(fits).collect(), query))
            }
            MenuKind::Actions => {
                let shown = database.map(|(block, role)| match role {
                    PageRole::Inline => action(
                        "Turn into page",
                        "database full line",
                        PAGE,
                        "",
                        Command::ShowDatabase(block, PageRole::SubPage),
                    ),
                    PageRole::SubPage | PageRole::Link => action(
                        "Turn into inline",
                        "database whole view",
                        "▦",
                        "",
                        Command::ShowDatabase(block, PageRole::Inline),
                    ),
                });
                let icon = action("Change icon", "emoji", "☺", "", Command::ChangeIcon);
                let link = action("Link", "address url", "↗", "Ctrl+K", Command::Link);
                let items = turn_into_items()
                    .chain([sync_item()])
                    .chain(has_pages.then(turn_into_page))
                    .chain(callout.then_some(icon))
                    .chain(shown)
                    .chain(has_text.then_some(link))
                    .chain(action_items())
                    .chain(page_actions().into_iter().filter(|_| has_pages))
                    .chain(color_items());
                Items::Commands(search(items.filter(fits).collect(), query))
            }
            MenuKind::Colors => Items::Commands(search(color_items().collect(), query)),
            MenuKind::Emoji { asked_for, .. } => {
                // `:` is common in normal text, so a search must begin first.
                let is_search =
                    query.starts_with(|char: char| char.is_alphabetic()) && !query.contains(' ');
                if asked_for && query.is_empty() || is_search {
                    Items::Emojis(custom.into_iter().chain(known(query)).collect())
                } else {
                    Items::Emojis(Vec::new())
                }
            }
            MenuKind::Icon(_) | MenuKind::Reaction => Items::Emojis(known(query).collect()),
        };
        menu.highlighted = 0;
        menu.scroll_to_highlighted();
    }

    /// What the menu of one block offers.
    fn items_for_block(&self, kind: MenuKind) -> Vec<Item> {
        let block_of = |id| {
            let index = self.document.index_of(id)?;
            Some((index, &self.document.blocks()[index]))
        };
        let items = match kind {
            MenuKind::Table(id, part) => block_of(id).and_then(|(index, _)| {
                let size = self.document.table_at(index)?;
                let merged = match part {
                    TablePart::Cells(from, _) => {
                        let span = self.document.blocks()[size.cell(from)].span();
                        (span.rows, span.columns) != (1, 1)
                    }
                    TablePart::Line(..) => false,
                };
                let mut items = table_items(id, size, self.document.table(index)?, part, merged);
                // Before the colours, which are many.
                let end = items.iter().position(|item| item.group.contains("olor"));
                if self.host.is_some() {
                    let item = Item {
                        group: "Table",
                        ..action(
                            "Turn into database",
                            "convert",
                            "▤",
                            "",
                            Command::TableToDatabase(id),
                        )
                    };
                    items.insert(end.unwrap_or(items.len()), item);
                }
                Some(items)
            }),
            MenuKind::Media(id) => block_of(id).and_then(|(_, block)| match &block.kind {
                BlockKind::Media(media) => Some(media_items(id, media)),
                _ => None,
            }),
            MenuKind::Web(id) => block_of(id)
                .map(|(_, block)| web_items(id, matches!(block.kind, BlockKind::Embed(_)))),
            MenuKind::Synced(id) => block_of(id).and_then(|(_, block)| {
                let (_, role) = block.synced()?;
                let label = match role {
                    SyncRole::Original => "Unsync all",
                    SyncRole::Copy => "Unsync",
                };
                Some(vec![
                    action("Copy and sync", "again", "⎘", "", Command::CopySynced(id)),
                    action(label, "ordinary", "⊘", "", Command::Unsync(id)),
                ])
            }),
            MenuKind::Language(id) => {
                let names = tars_media::languages();
                let item = |name: &'static str| Item {
                    group: "Language",
                    ..action(name, "", "", "", Command::Language(id, name.into()))
                };
                Some(
                    ["Plain text", "Mermaid"]
                        .into_iter()
                        .chain(names)
                        .map(item)
                        .collect(),
                )
            }
            MenuKind::Pasted(at) => Some(pasted_items(at)),
            MenuKind::Spelling(from, to) => {
                let words = self.suggestions.iter().map(|word| Item {
                    group: "Spelling",
                    ..action(word, "", "✓", "", Command::Correct(from, to, word.clone()))
                });
                let learn = |label, words, symbol, for_good| {
                    action(label, words, symbol, "", Command::Learn(from, to, for_good))
                };
                let more = [
                    learn("Add to dictionary", "learn", "+", true),
                    learn("Ignore", "skip", "⊘", false),
                    action("More actions", "block", "⋯", "", Command::MoreActions),
                ];
                Some(words.chain(more).collect())
            }
            MenuKind::Commands(_)
            | MenuKind::Emoji { .. }
            | MenuKind::Pages { .. }
            | MenuKind::Mentions(_)
            | MenuKind::Tags(_)
            | MenuKind::PageBlock
            | MenuKind::MoveTo
            | MenuKind::LinkDatabase
            | MenuKind::Icon(_)
            | MenuKind::Reaction
            | MenuKind::Actions
            | MenuKind::Colors => None,
        };
        items.unwrap_or_default()
    }

    /// Asks what a web address that was just pasted at `from` should be.
    pub(super) fn offer_address(
        &mut self,
        from: Position,
        _address: &Arc<str>,
        cx: &mut Context<Self>,
    ) {
        self.open_menu(MenuKind::Pasted(from), MenuPlace::Text(from), cx);
    }

    /// The menu for what is under the pointer.
    pub(super) fn right_click(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.menu = None;
        if !self.can_edit() || self.marked.is_some() {
            return;
        }
        let Some(row) = self.row_at(event.position) else {
            return;
        };
        let block = self.rows[row].block;
        let id = self.rows[row].id;
        if self.cell_at(row).is_some() {
            let is_selected = self.targets().contains(&block);
            if !is_selected && let Some(at) = self.position_at(event.position) {
                self.move_to(at, false, window, cx);
            }
            self.reveal = false;
            return self.open_cell_menu(block, cx);
        }
        let kind = match &self.block_of(row).kind {
            BlockKind::Media(media) if media.file.is_some() => Some(MenuKind::Media(id)),
            BlockKind::Bookmark(bookmark) if !bookmark.url.is_empty() => Some(MenuKind::Web(id)),
            BlockKind::Embed(embed) if !embed.url.is_empty() => Some(MenuKind::Web(id)),
            _ => None,
        };
        if let Some(kind) = kind {
            return self.open_menu(kind, MenuPlace::Block(id), cx);
        }
        if self.open_spelling(event.position, cx) {
            return;
        }
        let is_selected = self.chosen.is_some() && self.is_chosen(row)
            || !self.selection.is_cursor() && self.targets().contains(&block);
        if !is_selected {
            self.choose_blocks(&[block], cx);
        }
        self.reveal = false;
        self.open_actions(cx);
    }

    pub(super) fn key_context(&self) -> &'static str {
        match self.menu.as_ref().filter(|menu| menu.is_visible()) {
            Some(menu) if menu.is_grid() => "Editor EditorMenu EditorGrid",
            Some(_) => "Editor EditorMenu",
            None if self.chosen_picture().is_some() => "Editor EditorPicture",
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
                let icon: Arc<str> = match emoji {
                    Choice::Known(emoji) => emoji.as_str().into(),
                    Choice::Custom { name, hash } => {
                        let (name, hash) = (name.clone(), hash.clone());
                        let style = self.typing_style(&(typed.start..typed.start));
                        let text = RichText::mention(Mention::Emoji { name, hash }, &style);
                        self.replace(typed, vec![text], EditKind::Other, window, cx);
                        return;
                    }
                };
                if menu.kind == MenuKind::Reaction {
                    self.comment_on(Some(icon), window, cx);
                } else if let MenuKind::Icon(block) = menu.kind {
                    self.set_icon(block, &icon, window, cx);
                } else {
                    let style = self.typing_style(&(typed.start..typed.start));
                    let text = RichText::styled(&icon, &style);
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
            Command::NewDatabase(new, role) => {
                return self.add_database(&typed, new, role, window, cx);
            }
            Command::InsertAndAsk(kind) => return self.insert_and_ask(&typed, kind, window, cx),
            Command::Draw => return self.insert_drawing(&typed, window, cx),
            _ => {}
        }
        if typed.start < typed.end {
            self.replace(typed, Vec::new(), EditKind::Other, window, cx);
        }
        match command {
            Command::Insert(_)
            | Command::Mention(_)
            | Command::MentionNewPage(_)
            | Command::InsertAndAsk(_)
            | Command::Draw
            | Command::KeepAddress
            | Command::NewDatabase(..)
            | Command::NewPage => {}
            Command::ShowDatabase(block, role) => self.show_database_as(block, role, window, cx),
            Command::TableToDatabase(table) => self.table_to_database(table, window, cx),
            Command::InlineEquation => self.ask_equation(cx),
            Command::Sync => self.sync_blocks(window, cx),
            Command::Table(id, command) => self.run_on_table(id, command, window, cx),
            Command::Media(id, command) => self.run_on_media(id, command, window, cx),
            Command::Language(id, name) => self.set_language(id, &name, window, cx),
            Command::Caption(id) => self.add_caption(id, window, cx),
            Command::WebAddress(id) => {
                let url = self.address_of(id);
                self.ask(Ask::WebAddress(id), &url, id, cx);
            }
            Command::WebAs(id, new) => {
                self.turn_web_into(id, new == WebAs::Embed, window, cx);
            }
            Command::CopySynced(id) => self.copy_synced(id, window, cx),
            Command::Unsync(id) => self.unsync(id, window, cx),
            Command::PastedAs(from, new) => self.turn_pasted_into(from, new, window, cx),
            Command::Correct(from, to, word) => self.correct(from..to, &word, window, cx),
            Command::Learn(from, to, for_good) => self.learn_word(&(from..to), for_good, cx),
            Command::MoreActions => self.open_actions(cx),
            Command::Comment => self.comment_on(None, window, cx),
            Command::PickReaction => self.open_menu_for_targets(MenuKind::Reaction, cx),
            Command::TurnIntoPage => self.turn_into_page(&TurnIntoPage, window, cx),
            Command::PickPage => {
                let at = MenuPlace::Text(self.selection.head);
                self.open_menu(MenuKind::PageBlock, at, cx);
            }
            Command::PickDatabase => {
                let at = MenuPlace::Text(self.selection.head);
                self.open_menu(MenuKind::LinkDatabase, at, cx);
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

    fn address_of(&self, id: BlockId) -> Arc<str> {
        let block = self.document.index_of(id);
        block
            .and_then(|block| match &self.document.blocks()[block].kind {
                BlockKind::Bookmark(bookmark) => Some(bookmark.url.clone()),
                BlockKind::Embed(embed) => Some(embed.url.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Adds a block that shows nothing yet, and asks what it should show.
    fn insert_and_ask(
        &mut self,
        typed: &Range<Position>,
        kind: BlockKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ask: Option<fn(BlockId) -> Ask> = match &kind {
            BlockKind::Equation(_) => Some(Ask::Equation),
            BlockKind::Bookmark(_) | BlockKind::Embed(_) => Some(Ask::WebAddress),
            _ => None,
        };
        let steps = match &kind {
            BlockKind::Button(steps) => Some(steps.clone()),
            _ => None,
        };
        let block = Block::new(kind);
        let id = block.id;
        self.edit(window, cx, |document, selection| {
            document.insert_new(typed, NewBlock::Blocks(vec![block]), selection)
        });
        if let Some(steps) = steps {
            cx.emit(EditorEvent::EditButton { block: id, steps });
        }
        if let Some(ask) = ask {
            // The block has no place until it was drawn once.
            cx.on_next_frame(window, move |this, _, cx| this.ask(ask(id), "", id, cx));
        }
    }

    /// Makes something else of a web address that was just pasted.
    fn turn_pasted_into(
        &mut self,
        from: Position,
        new: PastedAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let link = self
            .document
            .text(from.block)
            .and_then(|text| text.link_at(from.offset));
        let Some((range, url)) = link else {
            return;
        };
        let range = Position::new(from.block, from.offset.max(range.start))
            ..Position::new(from.block, range.end);
        match new {
            PastedAs::Mention => self.mention_web_page(range, &url, window, cx),
            PastedAs::Web(web) => {
                let kind = match web {
                    WebAs::Bookmark => BlockKind::Bookmark(Box::new(Bookmark {
                        url: url.clone(),
                        ..Bookmark::default()
                    })),
                    WebAs::Embed => BlockKind::Embed(Box::new(Embed::new(url.clone()))),
                };
                let block = Block::new(kind);
                let id = block.id;
                self.edit(window, cx, |document, selection| {
                    document.insert_new(&range, NewBlock::Blocks(vec![block]), selection)
                });
                if web == WebAs::Bookmark {
                    self.read_bookmark(id, &url, window, cx);
                }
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
                .menu_row(
                    index,
                    item.label.clone().into(),
                    index == menu.highlighted,
                    cx,
                )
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
                        .children(crate::shown_keys(&item.keys, cx)),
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
    fn menu_row(
        &self,
        index: usize,
        name: SharedString,
        is_highlighted: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(("menu-item", index))
            .role(Role::MenuItem)
            .aria_label(name)
            // The keys stay with the text while a menu is open.
            .when(is_highlighted, |row| row.aria_active_descendant())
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
            let name = match emoji {
                Choice::Known(emoji) => emoji.name().into(),
                Choice::Custom { name, .. } => SharedString::from(name.clone()),
            };
            let cell = self
                .menu_row(index, name, index == menu.highlighted, cx)
                .size(rems(EMOJI_CELL))
                .justify_center()
                .text_size(rems(1.25));
            match emoji {
                Choice::Known(emoji) => cell.child(emoji.as_str()),
                Choice::Custom { hash, .. } => {
                    let path = self.host.as_ref().and_then(|host| host.file_path(hash));
                    let picture = path.map(|path| img(path).size(rems(1.25)));
                    cell.children(picture)
                }
            }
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
                .children(self.host.is_some().then(|| {
                    button("toolbar-comment").px_2().child("Comment").on_click(
                        cx.listener(|this, _, window, cx| this.comment_on(None, window, cx)),
                    )
                }))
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
        let all = find_emojis("");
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
        assert_eq!(find_emojis("tada")[0].as_str(), "🎉");
        assert_eq!(find_emojis("rocket")[0].as_str(), "🚀");
        assert!(find_emojis("qqqq").is_empty());
        assert!(find_emojis("").len() > 1_000);
    }
}
