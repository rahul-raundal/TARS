use gpui::{App, KeyBinding, actions};

pub(crate) const MAIN_WINDOW: &str = "MainWindow";
pub(crate) const NOTES_LIST: &str = "NotesList";
pub(crate) const FOLDER_NAME: &str = "FolderName";
pub(crate) const LINK_PROMPT: &str = "LinkPrompt";
pub(crate) const ASK_PROMPT: &str = "AskPrompt";
pub(crate) const PAGE_PICKER: &str = "PagePicker";
pub(crate) const PICTURE_VIEW: &str = "PictureView";
pub(crate) const FIND_BAR: &str = "FindBar";
pub(crate) const SEARCH_BOX: &str = "SearchBox";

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
        ToggleAttachments
    ]
);
actions!(notes_list, [NextNote, PreviousNote, DeleteNote]);
actions!(sidebar, [CancelRename]);
actions!(link_prompt, [CancelLink]);
actions!(ask_prompt, [CancelAsk]);
actions!(page_picker, [ClosePicker]);
actions!(picture_view, [ClosePicture]);
actions!(find_bar, [CloseFind]);
actions!(search_box, [NextResult, PreviousResult, CloseSearch]);

pub(crate) fn init(cx: &mut App) {
    let window = Some(MAIN_WINDOW);
    let list = Some(NOTES_LIST);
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
    ]);
}
