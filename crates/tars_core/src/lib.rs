//! The Tars document model.
//!
//! This crate must not depend on GPUI, SQLite or any other Tars crate, so it can
//! be tested without a window or a database.

mod block;
mod color;
mod columns;
mod commands;
mod comment;
mod date_group;
mod date_words;
mod document;
mod export;
mod facts;
mod find;
mod html;
mod id;
mod link;
mod markdown;
mod media;
mod mention;
mod note;
mod outline;
mod remind;
mod resolve;
mod search_words;
mod shortcut;
mod smart;
mod stored;
mod structure;
mod synced;
mod tables;
mod text;
mod web;

pub use block::{
    Block, BlockKind, CodeView, DEFAULT_ICON, Level, PageRole, Span, SyncRole, Table, TextCount,
    TextKind, count_text, plain_text, preview,
};
pub use color::{Color, Tint, UnknownColor};
pub use commands::{Fragment, NewBlock};
pub use comment::{About, Comment, Comments, Thread, toggle_reaction};
pub use date_group::DateGroup;
pub use date_words::{date_label, moment_label, parse_date, suggest_dates};
pub use document::{Change, Document, Edit, EditKind, Position, Selection};
pub use export::text_for_other_apps;
pub use facts::{
    Checklist, LinkKind, OutgoingLink, PageFacts, PageFile, PageFileKind, Reminder,
    find_missing_page, is_same_title, relabel, replace_tag,
};
pub use find::find_all;
pub use html::{HtmlPage, from_html, read_html, read_html_page};
pub use id::{
    AutomationId, BlockId, CalendarId, CommentId, FolderId, OptionId, PageId, ParseIdError,
    PropertyId, SyncId, ViewId,
};
pub use link::{is_safe_link, normalize_link};
pub use markdown::{
    MarkdownPage, from_markdown, looks_like_markdown, read_markdown, read_markdown_line,
};
pub use media::{
    Align, Bookmark, Crop, Embed, FileHash, InvalidFileHash, Media, MediaKind, Shape, StoredFile,
};
pub use mention::{InvalidPageLink, InvalidTag, MENTION, Mention, PageLink, Tag};
pub use note::{
    Cover, CoverPicture, Folder, NoteSort, NoteSummary, PageFont, PageIcon, PageLook, is_inside,
    now,
};
pub use outline::{Row, number_label};
pub use remind::{Remind, parse_moment, parse_time};
pub use resolve::{Resolver, WebOnly};
pub use search_words::{Days, Having, SearchWords, read_search};
pub use shortcut::Shortcut;
pub use smart::{ChecklistRule, DateRange, Matching, NoteDays, SmartRule, SmartRules, TagFilter};
pub use stored::StoredBlock;
pub use structure::tidy as tidy_blocks;
pub use synced::without_sync;
pub use tables::{Cells, Line, Place, TableCell, TableSize, table_blocks};
pub use text::{InvalidFormat, Mark, Marks, RichText, Style};
pub use web::{WebPageInfo, is_program, name_from_address, safe_file_name, web_page_info};
