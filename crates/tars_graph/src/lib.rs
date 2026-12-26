//! The graph of notes.
//!
//! It draws pages as dots and their links as lines, and lets the user move
//! around in them. Its owner decides which pages there are, sets the colours and
//! listens for [`GraphEvent`]. This crate knows nothing about saving or themes.
//!
//! `data`, `layout`, `quadtree`, `camera` and `settings` don't use GPUI, so they
//! run on any thread and are tested without a window.

mod camera;
mod data;
mod layout;
mod paint;
mod quadtree;
mod settings;
mod view;

use gpui::App;

pub use data::{Graph, GraphPage, GraphSource, GraphTarget, Line, Node, NodeKey};
pub use paint::GraphStyle;
pub use settings::{Around, GraphSettings, Group};
pub use view::{GraphEvent, GraphView};

/// Sets up the keys that move the graph. Call once.
pub fn init(cx: &mut App) {
    view::bind_keys(cx);
}
