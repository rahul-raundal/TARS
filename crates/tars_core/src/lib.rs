//! The Tars document model.
//!
//! This crate must not depend on GPUI, SQLite or any other Tars crate, so it can
//! be tested without a window or a database.

mod block;
mod color;
mod columns;
mod commands;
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
pub use date_group::DateGroup;
pub use date_words::{date_label, parse_date, suggest_dates};
pub use document::{Change, Document, Edit, EditKind, Position, Selection};
pub use export::text_for_other_apps;
pub use facts::{
    Checklist, LinkKind, OutgoingLink, PageFacts, PageFile, PageFileKind, find_missing_page,
    is_same_title, relabel, replace_tag,
};
pub use find::find_all;
pub use html::from_html;
pub use id::{BlockId, FolderId, OptionId, PageId, ParseIdError, PropertyId, SyncId, ViewId};
pub use link::{is_safe_link, normalize_link};
pub use markdown::{from_markdown, looks_like_markdown};
pub use media::{
    Align, Bookmark, Crop, Embed, FileHash, InvalidFileHash, Media, MediaKind, Shape, StoredFile,
};
pub use mention::{InvalidPageLink, InvalidTag, MENTION, Mention, PageLink, Tag};
pub use note::{
    Cover, CoverPicture, Folder, NoteSort, NoteSummary, PageFont, PageIcon, PageLook, is_inside,
    now,
};
pub use outline::{Row, number_label};
pub use shortcut::Shortcut;
pub use smart::{ChecklistRule, DateRange, Matching, NoteDays, SmartRule, SmartRules, TagFilter};
pub use stored::StoredBlock;
pub use tables::{Cells, Line, Place, TableSize};
pub use text::{InvalidFormat, Mark, Marks, RichText, Style};
pub use web::{WebPageInfo, is_program, name_from_address, safe_file_name, web_page_info};
