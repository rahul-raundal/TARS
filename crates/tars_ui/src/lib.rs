//! Tars windows, theme and shared widgets.
//!
//! Other crates use `gpui-component` through this one, so replacing a widget
//! touches one place.

mod actions;
mod ask_prompt;
mod attachments;
mod button_form;
mod button_run;
mod database;
mod dates;
mod drag;
mod find_bar;
mod gallery;
mod graph_panel;
mod history;
mod icons;
mod library;
mod link_prompt;
mod main_window;
mod note_pane;
mod note_window;
mod notes_list;
mod outline;
mod page_head;
mod page_host;
mod page_options;
mod page_picker;
mod picture_view;
mod search_box;
mod settings;
mod sidebar;
mod smart_folder_form;
mod startup_error;
mod theme;
mod value_box;
mod web_view;

use gpui::App;

pub use library::Library;
pub use main_window::{MainWindow, open_main_window};
pub use startup_error::open_startup_error;
pub use tars_editor::set_html_reader;

/// Sets up widgets, theme and shortcuts. Call once, before opening any window.
pub fn init(cx: &mut App) {
    gpui_component::init(cx);
    theme::init(cx);
    tars_editor::init(cx);
    tars_graph::init(cx);
    actions::init(cx);
}
