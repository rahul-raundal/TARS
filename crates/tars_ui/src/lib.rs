//! Tars windows, theme and shared widgets.
//!
//! Other crates use `gpui-component` through this one, so replacing a widget
//! touches one place.

mod access;
mod actions;
mod ask_prompt;
mod attachments;
mod automation_form;
mod button_form;
mod button_run;
#[cfg(test)]
mod calendar_tests;
mod calendar_view;
mod comments_panel;
mod database;
mod date_box;
mod dates;
mod desktop;
mod drag;
mod draw_window;
mod find_bar;
mod gallery;
mod graph_panel;
mod history;
mod icons;
mod library;
mod link_prompt;
mod locks;
mod main_window;
mod note_pane;
#[cfg(test)]
mod note_tests;
mod note_window;
mod notes_folder;
mod notes_list;
mod outline;
mod page_head;
mod page_host;
mod page_options;
mod page_picker;
mod picture_view;
mod print_window;
mod search_box;
mod settings;
#[cfg(test)]
mod settings_tests;
mod settings_view;
mod shortcuts;
mod sidebar;
mod smart_folder_form;
mod startup_error;
mod theme;
mod transfer_view;
mod value_box;
mod versions_view;
mod web_view;

use gpui::App;

pub use desktop::{
    Desktop, DesktopEvent, DesktopOptions, Notice, handle_desktop_event, set_desktop,
};
pub use library::Library;
pub use main_window::{MainWindow, open_main_window};
pub use notes_folder::{
    FolderChoice, NotesFolder, OpenFolder, OpenWindow, WhyAsk, open_folder_window,
    open_moving_window, set_notes_folder, tell_move_failed,
};
pub use startup_error::open_startup_error;
pub use tars_editor::set_html_reader;

/// Sets up widgets, theme and shortcuts. Call once, before opening any window.
pub fn init(cx: &mut App) {
    gpui_component::init(cx);
    theme::init(cx);
    tars_editor::init(cx);
    tars_graph::init(cx);
    actions::init(cx);
    shortcuts::init(cx);
}
