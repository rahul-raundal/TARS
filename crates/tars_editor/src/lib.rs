//! The block editor.
//!
//! It draws a [`tars_core::Document`] and turns typing, mouse and clipboard
//! input into edits. The document does the editing and the undo history. This
//! crate knows nothing about notes, saving or themes: its owner sets the
//! colours and listens for [`EditorEvent`].

mod actions;
mod clipboard;
mod editor;
mod element;
mod emoji;
mod host;
mod icon;
mod input;
mod layout;
mod movement;
#[cfg(test)]
mod note_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod rich_tests;
mod style;
#[cfg(test)]
mod tests;

pub use actions::{init, set_changed_keys, shown_keys};
pub use clipboard::set_html_reader;
pub use editor::{
    Ask, BlockComments, CommentMarks, DateRequest, DrawnPicture, Editor, EditorEvent, Heading,
    LinkRequest, Question, equation_preview, size_label, to_image,
};
pub use emoji::search_emojis;
pub use host::{Failure, FoundPage, NewDatabase, NewFile, PageHost, Show, WebPage};
pub use icon::{SYMBOLS, render_page_icon};
pub use style::{CodeColors, EditorStyle};
