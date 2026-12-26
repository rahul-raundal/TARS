//! The Tars document model.
//!
//! This crate must not depend on GPUI, SQLite or any other Tars crate, so it can
//! be tested without a window or a database.

mod block;
mod color;
mod commands;
mod date_group;
mod date_words;
mod document;
mod facts;
mod find;
mod html;
mod id;
mod link;
mod markdown;
mod mention;
mod note;
mod outline;
mod shortcut;
mod smart;
mod stored;
mod text;

pub use block::{
    Block, BlockKind, DEFAULT_ICON, Level, PageRole, TextCount, TextKind, count_text, plain_text,
    preview, text_for_other_apps,
};
pub use color::{Color, Tint, UnknownColor};
pub use commands::{Fragment, NewBlock};
pub use date_group::DateGroup;
pub use date_words::{date_label, parse_date, suggest_dates};
pub use document::{Change, Document, Edit, EditKind, Position, Selection};
pub use facts::{
    Checklist, LinkKind, OutgoingLink, PageFacts, find_missing_page, is_same_title, relabel,
    replace_tag,
};
pub use find::find_all;
pub use html::from_html;
pub use id::{BlockId, FolderId, PageId, ParseIdError};
pub use link::{is_safe_link, normalize_link};
pub use markdown::{from_markdown, looks_like_markdown};
pub use mention::{InvalidPageLink, InvalidTag, MENTION, Mention, PageLink, Tag};
pub use note::{Folder, NoteSort, NoteSummary, PageFont, PageLook, is_inside, now};
pub use outline::{Row, number_label};
pub use shortcut::Shortcut;
pub use smart::{ChecklistRule, DateRange, Matching, NoteDays, SmartRule, SmartRules, TagFilter};
pub use stored::StoredBlock;
pub use text::{InvalidFormat, Mark, Marks, RichText, Style};
