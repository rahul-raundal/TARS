use serde::{Deserialize, Serialize};
use tars_core::{Level, NoteSort, PageId, TextKind};
use tars_data::CalendarSpan;
use tars_graph::GraphSettings;

use crate::shortcuts::ChosenKeys;

/// Where the settings are kept in the database.
pub(crate) const KEY: &str = "app";

pub(crate) const TEXT_SIZES: [u16; 7] = [12, 14, 15, 16, 18, 20, 24];
const ZOOM_LEVELS: [u16; 9] = [70, 80, 90, 100, 110, 125, 150, 175, 200];
const DEFAULT_ZOOM: u16 = 100;

/// Everything the user can change that is not part of a note.
///
/// Missing fields use their default, so older settings still load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub theme: ThemeChoice,
    pub look: Look,
    /// What is behind the window in the glass look.
    pub backdrop: BackdropChoice,
    pub frost: Frost,
    pub sort: NoteSort,
    pub group_by_date: bool,
    pub show_counts: bool,
    pub note_date: NoteDate,
    pub new_note_style: NewNoteStyle,
    /// Move ticked to-dos below the others.
    pub sort_checked: bool,
    /// Size of note text in pixels, before zoom.
    pub text_size: u16,
    /// Size of the whole window, in percent.
    pub zoom: u16,
    pub notes_view: NotesView,
    /// The headings of a note at its right edge.
    pub show_outline: bool,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub list_width: f32,
    /// The graph of all notes.
    pub graph: GraphSettings,
    /// The graph around the open note.
    pub local_graph: GraphSettings,
    pub local_graph_open: bool,
    pub local_graph_width: f32,
    /// Locked notes close after this long without anyone using Tars. 0 is never.
    pub lock_after_minutes: u16,
    /// Whether Tars goes on beside the clock when its last window closes.
    pub stay_in_tray: bool,
    pub told_about_tray: bool,
    /// The keys that open a quick note from any app.
    pub quick_note_keys: Option<String>,
    /// Whether they always start a new note.
    pub quick_note_is_new: bool,
    pub last_quick_note: Option<PageId>,
    pub check_spelling: bool,
    /// Whether the calendar shows months or weeks.
    pub calendar_span: CalendarSpan,
    /// The buttons at the top of the window.
    pub toolbar: Vec<ToolbarButton>,
    pub shortcuts: ChosenKeys,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            look: Look::default(),
            backdrop: BackdropChoice::default(),
            frost: Frost::default(),
            sort: NoteSort::default(),
            group_by_date: true,
            show_counts: true,
            note_date: NoteDate::default(),
            new_note_style: NewNoteStyle::default(),
            sort_checked: false,
            text_size: 15,
            zoom: DEFAULT_ZOOM,
            notes_view: NotesView::default(),
            show_outline: true,
            sidebar_open: true,
            sidebar_width: 220.,
            list_width: 280.,
            graph: GraphSettings::default(),
            local_graph: GraphSettings::default(),
            local_graph_open: false,
            local_graph_width: 300.,
            lock_after_minutes: 15,
            stay_in_tray: true,
            told_about_tray: false,
            quick_note_keys: Some("win-shift-n".into()),
            quick_note_is_new: false,
            last_quick_note: None,
            check_spelling: true,
            calendar_span: CalendarSpan::default(),
            toolbar: ToolbarButton::USUAL.into(),
            shortcuts: ChosenKeys::new(),
        }
    }
}

impl Settings {
    pub(crate) fn zoom_in(&mut self) {
        if let Some(next) = ZOOM_LEVELS.into_iter().find(|level| *level > self.zoom) {
            self.zoom = next;
        }
    }

    pub(crate) fn zoom_out(&mut self) {
        if let Some(next) = ZOOM_LEVELS.into_iter().rfind(|level| *level < self.zoom) {
            self.zoom = next;
        }
    }

    pub(crate) fn reset_zoom(&mut self) {
        self.zoom = DEFAULT_ZOOM;
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ThemeChoice {
    /// Follow Windows.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    pub(crate) const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// The colours that a look can have.
    pub(crate) fn of(look: Look) -> &'static [Self] {
        match look {
            Look::Classic | Look::Dots | Look::Glass => &Self::ALL,
            Look::Blueprint => &[Self::System, Self::Light],
        }
    }

    pub(crate) fn label(self, look: Look) -> &'static str {
        match (look, self) {
            (Look::Classic | Look::Dots, Self::System) => "Same as Windows",
            (Look::Glass, Self::System) => "Same as the picture",
            (Look::Classic | Look::Dots | Look::Glass, Self::Light) => "Light",
            (Look::Classic | Look::Dots | Look::Glass, Self::Dark) => "Dark",
            (Look::Blueprint, Self::System | Self::Dark) => "Blue paper",
            (Look::Blueprint, Self::Light) => "White paper",
        }
    }
}

/// How the whole app is drawn. Each look has its own light and dark colours.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Look {
    #[default]
    Classic,
    /// Black, white and red, with headings made of dots.
    Dots,
    /// Frosted panes in front of a picture.
    Glass,
    /// White lines on blue paper.
    Blueprint,
}

impl Look {
    pub(crate) const ALL: [Self; 4] = [Self::Classic, Self::Dots, Self::Glass, Self::Blueprint];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Dots => "Dot matrix",
            Self::Glass => "Glass",
            Self::Blueprint => "Blueprint",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BackdropChoice {
    #[default]
    Clouds,
    Aurora,
    Hills,
    Silk,
    /// The name of a picture in the backdrops folder.
    Own(String),
}

impl BackdropChoice {
    pub(crate) const SCENES: [Self; 4] = [Self::Clouds, Self::Aurora, Self::Hills, Self::Silk];

    pub(crate) fn label(&self) -> &str {
        match self {
            Self::Clouds => "Evening clouds",
            Self::Aurora => "Northern lights",
            Self::Hills => "Misty hills",
            Self::Silk => "Silk",
            Self::Own(name) => name.rsplit_once('.').map_or(name, |(name, _)| name),
        }
    }
}

/// How much of the picture can be seen through the glass. Text stays readable
/// with any of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Frost {
    Clear,
    #[default]
    Balanced,
    Frosted,
}

impl Frost {
    pub(crate) const ALL: [Self; 3] = [Self::Clear, Self::Balanced, Self::Frosted];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Clear => "Clear",
            Self::Balanced => "Balanced",
            Self::Frosted => "Frosted",
        }
    }
}

/// A button that the user can put at the top of the window. They are shown in
/// this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ToolbarButton {
    NotesView,
    Attachments,
    LocalGraph,
    Theme,
    Print,
    NewTab,
    Search,
    NewNote,
    Templates,
}

impl ToolbarButton {
    pub(crate) const ALL: [Self; 9] = [
        Self::NotesView,
        Self::Attachments,
        Self::LocalGraph,
        Self::Theme,
        Self::Print,
        Self::NewTab,
        Self::Search,
        Self::NewNote,
        Self::Templates,
    ];
    const USUAL: [Self; 6] = [
        Self::NotesView,
        Self::Attachments,
        Self::LocalGraph,
        Self::Search,
        Self::NewNote,
        Self::Templates,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::NotesView => "List or gallery",
            Self::Attachments => "Attachments",
            Self::LocalGraph => "Graph around this note",
            Self::Theme => "Light or dark",
            Self::Print => "Print",
            Self::NewTab => "New tab",
            Self::Search => "Search",
            Self::NewNote => "New note",
            Self::Templates => "New note from a template",
        }
    }
}

/// How the notes of a place are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NotesView {
    #[default]
    List,
    Gallery,
}

impl NotesView {
    pub(crate) fn other(self) -> Self {
        match self {
            Self::List => Self::Gallery,
            Self::Gallery => Self::List,
        }
    }
}

/// What the first line of a new note is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NewNoteStyle {
    #[default]
    Text,
    LargeHeading,
    MediumHeading,
    SmallHeading,
    ToDoList,
    BulletedList,
    NumberedList,
}

impl NewNoteStyle {
    pub(crate) const ALL: [Self; 7] = [
        Self::Text,
        Self::LargeHeading,
        Self::MediumHeading,
        Self::SmallHeading,
        Self::ToDoList,
        Self::BulletedList,
        Self::NumberedList,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::LargeHeading => "Heading 1",
            Self::MediumHeading => "Heading 2",
            Self::SmallHeading => "Heading 3",
            Self::ToDoList => "To-do list",
            Self::BulletedList => "Bulleted list",
            Self::NumberedList => "Numbered list",
        }
    }

    pub(crate) fn kind(self) -> TextKind {
        match self {
            Self::Text => TextKind::Paragraph,
            Self::LargeHeading => TextKind::Heading(Level::One),
            Self::MediumHeading => TextKind::Heading(Level::Two),
            Self::SmallHeading => TextKind::Heading(Level::Three),
            Self::ToDoList => TextKind::ToDo { checked: false },
            Self::BulletedList => TextKind::Bullet,
            Self::NumberedList => TextKind::Number,
        }
    }
}

/// Which date appears at the top of a note.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NoteDate {
    #[default]
    Edited,
    Created,
}

impl NoteDate {
    pub(crate) fn other(self) -> Self {
        match self {
            Self::Edited => Self::Created,
            Self::Created => Self::Edited,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_stops_at_both_ends() {
        let mut settings = Settings::default();
        for _ in 0..20 {
            settings.zoom_in();
        }
        assert_eq!(settings.zoom, 200);
        for _ in 0..20 {
            settings.zoom_out();
        }
        assert_eq!(settings.zoom, 70);
        settings.reset_zoom();
        assert_eq!(settings.zoom, 100);
    }

    #[test]
    fn settings_from_before_there_were_looks_still_open() {
        let old: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!((old.theme, old.look), (ThemeChoice::Dark, Look::Classic));
        let mut new = old;
        new.look = Look::Glass;
        new.backdrop = BackdropChoice::Own("Lake.png".into());
        let kept = serde_json::to_string(&new).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&kept).unwrap(), new);
    }
}
