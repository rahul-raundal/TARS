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
mod host;
mod input;
mod layout;
mod movement;
#[cfg(test)]
mod page_tests;
mod style;
#[cfg(test)]
mod tests;

pub use actions::init;
pub use clipboard::set_html_reader;
pub use editor::{Editor, EditorEvent, LinkRequest};
pub use host::{FoundPage, PageHost};
pub use style::EditorStyle;
