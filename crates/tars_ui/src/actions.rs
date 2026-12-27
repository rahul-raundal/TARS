use gpui::{App, KeyBinding, actions};

pub(crate) const MAIN_WINDOW: &str = "MainWindow";
pub(crate) const NOTES_LIST: &str = "NotesList";
pub(crate) const SIDEBAR: &str = "Sidebar";
pub(crate) const FOLDER_NAME: &str = "FolderName";
pub(crate) const LINK_PROMPT: &str = "LinkPrompt";
pub(crate) const ASK_PROMPT: &str = "AskPrompt";
pub(crate) const PAGE_PICKER: &str = "PagePicker";
pub(crate) const PICTURE_VIEW: &str = "PictureView";
pub(crate) const FIND_BAR: &str = "FindBar";
pub(crate) const SEARCH_BOX: &str = "SearchBox";
pub(crate) const DATABASE: &str = "Database";
pub(crate) const CELL_EDITOR: &str = "CellEditor";
/// A cell editor with a list of options.
pub(crate) const CELL_OPTIONS: &str = "CellEditor CellOptions";
pub(crate) const PEEK: &str = "Peek";
pub(crate) const COMMENTS: &str = "Comments";
pub(crate) const DATE_BOX: &str = "DateBox";
pub(crate) const VERSIONS: &str = "Versions";
pub(crate) const CALENDAR: &str = "Calendar";

actions!(
    tars,
    [
        NewNote,
        ToggleSidebar,
        ToggleTheme,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        OpenPageOptions,
        OpenSearch,
        FindInPage,
        NewWindow,
        GoBack,
        GoForward,
        GoUp,
        CopyPageLink,
        OpenGraph,
        ToggleLocalGraph,
        OpenCalendar,
        ToggleAttachments,
        OpenTab,
        CloseTab,
        ReopenTab,
        NextTab,
        PreviousTab,
        OpenSettings,
        NextPane,
        PreviousPane
    ]
);
actions!(notes_list, [NextNote, PreviousNote, OpenNote, DeleteNote]);
actions!(
    sidebar,
    [
        CancelRename,
        NextPlace,
        PreviousPlace,
        OpenFolder,
        CloseFolder,
        RenameFolder,
        DeleteFolder
    ]
);
actions!(link_prompt, [CancelLink]);
actions!(ask_prompt, [CancelAsk]);
actions!(page_picker, [ClosePicker]);
actions!(picture_view, [ClosePicture]);
actions!(find_bar, [CloseFind]);
actions!(search_box, [NextResult, PreviousResult, CloseSearch]);
actions!(
    database,
    [
        SelectUp,
        SelectDown,
        SelectLeft,
        SelectRight,
        SelectNext,
        SelectPrevious,
        EditCell,
        ClearCell,
        CopyCell,
        PasteCells,
        FillDown,
        FillRight,
        ExtendUp,
        ExtendDown,
        ExtendLeft,
        ExtendRight,
        Unselect,
        UndoEdit,
        RedoEdit,
        ClosePopup,
        CellClose,
        CellNextField,
        CellPreviousField,
        CellUp,
        CellDown
    ]
);
actions!(peek, [ClosePeek, NextRow, PreviousRow]);
actions!(comments, [CloseComments]);
actions!(date_box, [CloseDateBox]);
actions!(versions, [CloseVersions]);
actions!(
    calendar,
    [
        PreviousDates,
        NextDates,
        GoToToday,
        ShowMonth,
        ShowWeek,
        CloseEvent
    ]
);

pub(crate) fn init(cx: &mut App) {
    let window = Some(MAIN_WINDOW);
    let list = Some(NOTES_LIST);
    let sidebar = Some(SIDEBAR);
    let database = Some(DATABASE);
    cx.bind_keys([
        KeyBinding::new("ctrl-n", NewNote, window),
        KeyBinding::new("ctrl-\\", ToggleSidebar, window),
        KeyBinding::new("ctrl-shift-l", ToggleTheme, window),
        KeyBinding::new("ctrl-=", ZoomIn, window),
        KeyBinding::new("ctrl-+", ZoomIn, window),
        KeyBinding::new("ctrl--", ZoomOut, window),
        KeyBinding::new("ctrl-0", ResetZoom, window),
        KeyBinding::new("ctrl-shift-o", OpenPageOptions, window),
        KeyBinding::new("ctrl-p", OpenSearch, window),
        // The editor uses this one while text is selected.
        KeyBinding::new("ctrl-k", OpenSearch, window),
        KeyBinding::new("ctrl-f", FindInPage, window),
        KeyBinding::new("ctrl-shift-n", NewWindow, window),
        KeyBinding::new("ctrl-[", GoBack, window),
        KeyBinding::new("ctrl-]", GoForward, window),
        KeyBinding::new("ctrl-shift-u", GoUp, window),
        KeyBinding::new("ctrl-l", CopyPageLink, window),
        KeyBinding::new("ctrl-g", OpenGraph, window),
        KeyBinding::new("ctrl-shift-g", ToggleLocalGraph, window),
        KeyBinding::new("ctrl-shift-a", ToggleAttachments, window),
        KeyBinding::new("ctrl-shift-c", OpenCalendar, window),
        KeyBinding::new("left", PreviousDates, Some(CALENDAR)),
        KeyBinding::new("right", NextDates, Some(CALENDAR)),
        KeyBinding::new("t", GoToToday, Some(CALENDAR)),
        KeyBinding::new("m", ShowMonth, Some(CALENDAR)),
        KeyBinding::new("w", ShowWeek, Some(CALENDAR)),
        KeyBinding::new("escape", CloseEvent, Some(CALENDAR)),
        KeyBinding::new("ctrl-t", OpenTab, window),
        KeyBinding::new("ctrl-w", CloseTab, window),
        KeyBinding::new("ctrl-shift-t", ReopenTab, window),
        KeyBinding::new("ctrl-tab", NextTab, window),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, window),
        KeyBinding::new("ctrl-,", OpenSettings, window),
        KeyBinding::new("f6", NextPane, window),
        KeyBinding::new("shift-f6", PreviousPane, window),
        KeyBinding::new("down", NextPlace, sidebar),
        KeyBinding::new("up", PreviousPlace, sidebar),
        KeyBinding::new("right", OpenFolder, sidebar),
        KeyBinding::new("left", CloseFolder, sidebar),
        KeyBinding::new("f2", RenameFolder, sidebar),
        KeyBinding::new("delete", DeleteFolder, sidebar),
        KeyBinding::new("enter", OpenNote, list),
        KeyBinding::new("down", NextNote, list),
        KeyBinding::new("up", PreviousNote, list),
        KeyBinding::new("delete", DeleteNote, list),
        KeyBinding::new("escape", CancelRename, Some("FolderName > Input")),
        KeyBinding::new("escape", CancelLink, Some("LinkPrompt > Input")),
        KeyBinding::new("escape", CancelAsk, Some("AskPrompt > Input")),
        KeyBinding::new("escape", ClosePicker, Some(PAGE_PICKER)),
        KeyBinding::new("escape", ClosePicker, Some("PagePicker > Input")),
        KeyBinding::new("escape", ClosePicture, Some(PICTURE_VIEW)),
        KeyBinding::new("space", ClosePicture, Some(PICTURE_VIEW)),
        KeyBinding::new("escape", CloseFind, Some("FindBar > Input")),
        KeyBinding::new("escape", CloseSearch, Some("SearchBox > Input")),
        KeyBinding::new("down", NextResult, Some("SearchBox > Input")),
        KeyBinding::new("up", PreviousResult, Some("SearchBox > Input")),
        KeyBinding::new("up", SelectUp, database),
        KeyBinding::new("down", SelectDown, database),
        KeyBinding::new("left", SelectLeft, database),
        KeyBinding::new("right", SelectRight, database),
        KeyBinding::new("tab", SelectNext, database),
        KeyBinding::new("shift-tab", SelectPrevious, database),
        KeyBinding::new("enter", EditCell, database),
        KeyBinding::new("delete", ClearCell, database),
        KeyBinding::new("backspace", ClearCell, database),
        KeyBinding::new("ctrl-c", CopyCell, database),
        KeyBinding::new("ctrl-v", PasteCells, database),
        KeyBinding::new("ctrl-d", FillDown, database),
        KeyBinding::new("ctrl-r", FillRight, database),
        KeyBinding::new("shift-up", ExtendUp, database),
        KeyBinding::new("shift-down", ExtendDown, database),
        KeyBinding::new("shift-left", ExtendLeft, database),
        KeyBinding::new("shift-right", ExtendRight, database),
        KeyBinding::new("escape", Unselect, database),
        KeyBinding::new("ctrl-z", UndoEdit, database),
        KeyBinding::new("ctrl-y", RedoEdit, database),
        KeyBinding::new("ctrl-shift-z", RedoEdit, database),
        KeyBinding::new("escape", ClosePopup, Some("DatabasePanel")),
        KeyBinding::new("escape", ClosePopup, Some("DatabasePanel > Input")),
        KeyBinding::new("escape", CellClose, Some(CELL_EDITOR)),
        KeyBinding::new("escape", CellClose, Some("CellEditor > Input")),
        KeyBinding::new("tab", CellNextField, Some("CellEditor > Input")),
        KeyBinding::new("shift-tab", CellPreviousField, Some("CellEditor > Input")),
        KeyBinding::new("up", CellUp, Some("CellOptions > Input")),
        KeyBinding::new("down", CellDown, Some("CellOptions > Input")),
        KeyBinding::new("escape", ClosePeek, Some(PEEK)),
        KeyBinding::new("escape", CloseComments, Some(COMMENTS)),
        KeyBinding::new("escape", CloseComments, Some("Comments > Input")),
        KeyBinding::new("escape", CloseVersions, Some(VERSIONS)),
        KeyBinding::new("escape", CloseDateBox, Some(DATE_BOX)),
        KeyBinding::new("escape", CloseDateBox, Some("DateBox > Input")),
        KeyBinding::new("ctrl-shift-j", NextRow, Some(PEEK)),
        KeyBinding::new("ctrl-shift-k", PreviousRow, Some(PEEK)),
    ]);
}
