use std::collections::HashMap;

use gpui::{App, Global, KeyBinding, SharedString, actions};

pub(crate) const EDITOR: &str = "Editor";
/// Added while a menu is open.
pub(crate) const MENU: &str = "EditorMenu";
/// Added while a picture is selected.
pub(crate) const PICTURE: &str = "EditorPicture";
/// Added while that menu is a grid.
pub(crate) const GRID: &str = "EditorGrid";

actions!(
    editor,
    [
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        MoveWordLeft,
        MoveWordRight,
        MoveToRowStart,
        MoveToRowEnd,
        MoveToPageStart,
        MoveToPageEnd,
        MovePageUp,
        MovePageDown,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectToRowStart,
        SelectToRowEnd,
        SelectToPageStart,
        SelectToPageEnd,
        SelectPageUp,
        SelectPageDown,
        SelectAll,
        DeleteBack,
        DeleteForward,
        DeleteWordBack,
        DeleteWordForward,
        NewBlock,
        NewLine,
        Copy,
        Cut,
        Paste,
        PastePlain,
        Undo,
        Redo,
        ToggleBold,
        ToggleItalic,
        ToggleUnderline,
        ToggleStrikethrough,
        ToggleCode,
        EditLink,
        AddEquation,
        AddComment,
        ShowPicture,
        Escape,
        Indent,
        Outdent,
        Activate,
        Duplicate,
        MoveBlockUp,
        MoveBlockDown,
        ToggleAll,
        RepeatColor,
        OpenActions,
        TurnIntoText,
        TurnIntoHeading1,
        TurnIntoHeading2,
        TurnIntoHeading3,
        TurnIntoToDo,
        TurnIntoBullet,
        TurnIntoNumber,
        TurnIntoToggle,
        TurnIntoPage,
        MenuUp,
        MenuDown,
        MenuLeft,
        MenuRight,
        MenuPick,
        MenuClose
    ]
);

/// What menus show for shortcuts that the user changed, by what they show
/// otherwise. Nothing is shown for one without keys.
#[derive(Default)]
struct ChangedKeys(HashMap<String, Option<SharedString>>);

impl Global for ChangedKeys {}

/// Call when the user changes shortcuts, with names such as "Ctrl+B".
pub fn set_changed_keys(changed: HashMap<String, Option<SharedString>>, cx: &mut App) {
    cx.set_global(ChangedKeys(changed));
}

/// The keys to show for a shortcut that has `usual` keys.
pub fn shown_keys(usual: &str, cx: &App) -> Option<SharedString> {
    cx.try_global::<ChangedKeys>()
        .and_then(|changed| changed.0.get(usual).cloned())
        .unwrap_or_else(|| Some(usual.to_owned().into()))
}

/// Registers the editor's shortcuts. Call once, before opening any window.
pub fn init(cx: &mut App) {
    let editor = Some(EDITOR);
    let menu = Some(MENU);
    cx.bind_keys([
        KeyBinding::new("left", MoveLeft, editor),
        KeyBinding::new("right", MoveRight, editor),
        KeyBinding::new("up", MoveUp, editor),
        KeyBinding::new("down", MoveDown, editor),
        KeyBinding::new("ctrl-left", MoveWordLeft, editor),
        KeyBinding::new("ctrl-right", MoveWordRight, editor),
        KeyBinding::new("home", MoveToRowStart, editor),
        KeyBinding::new("end", MoveToRowEnd, editor),
        KeyBinding::new("ctrl-home", MoveToPageStart, editor),
        KeyBinding::new("ctrl-end", MoveToPageEnd, editor),
        KeyBinding::new("pageup", MovePageUp, editor),
        KeyBinding::new("pagedown", MovePageDown, editor),
        KeyBinding::new("shift-left", SelectLeft, editor),
        KeyBinding::new("shift-right", SelectRight, editor),
        KeyBinding::new("shift-up", SelectUp, editor),
        KeyBinding::new("shift-down", SelectDown, editor),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, editor),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, editor),
        KeyBinding::new("shift-home", SelectToRowStart, editor),
        KeyBinding::new("shift-end", SelectToRowEnd, editor),
        KeyBinding::new("ctrl-shift-home", SelectToPageStart, editor),
        KeyBinding::new("ctrl-shift-end", SelectToPageEnd, editor),
        KeyBinding::new("shift-pageup", SelectPageUp, editor),
        KeyBinding::new("shift-pagedown", SelectPageDown, editor),
        KeyBinding::new("ctrl-a", SelectAll, editor),
        KeyBinding::new("backspace", DeleteBack, editor),
        KeyBinding::new("shift-backspace", DeleteBack, editor),
        KeyBinding::new("delete", DeleteForward, editor),
        KeyBinding::new("ctrl-backspace", DeleteWordBack, editor),
        KeyBinding::new("ctrl-delete", DeleteWordForward, editor),
        KeyBinding::new("enter", NewBlock, editor),
        KeyBinding::new("shift-enter", NewLine, editor),
        KeyBinding::new("ctrl-c", Copy, editor),
        KeyBinding::new("ctrl-insert", Copy, editor),
        KeyBinding::new("ctrl-x", Cut, editor),
        KeyBinding::new("shift-delete", Cut, editor),
        KeyBinding::new("ctrl-v", Paste, editor),
        KeyBinding::new("shift-insert", Paste, editor),
        KeyBinding::new("ctrl-shift-v", PastePlain, editor),
        KeyBinding::new("ctrl-z", Undo, editor),
        KeyBinding::new("ctrl-y", Redo, editor),
        KeyBinding::new("ctrl-shift-z", Redo, editor),
        KeyBinding::new("ctrl-b", ToggleBold, editor),
        KeyBinding::new("ctrl-i", ToggleItalic, editor),
        KeyBinding::new("ctrl-u", ToggleUnderline, editor),
        KeyBinding::new("ctrl-shift-s", ToggleStrikethrough, editor),
        KeyBinding::new("ctrl-e", ToggleCode, editor),
        KeyBinding::new("ctrl-k", EditLink, editor),
        KeyBinding::new("ctrl-shift-e", AddEquation, editor),
        KeyBinding::new("ctrl-shift-m", AddComment, editor),
        KeyBinding::new("space", ShowPicture, Some(PICTURE)),
        KeyBinding::new("escape", Escape, editor),
        KeyBinding::new("tab", Indent, editor),
        KeyBinding::new("shift-tab", Outdent, editor),
        KeyBinding::new("ctrl-enter", Activate, editor),
        KeyBinding::new("ctrl-d", Duplicate, editor),
        KeyBinding::new("ctrl-shift-up", MoveBlockUp, editor),
        KeyBinding::new("ctrl-shift-down", MoveBlockDown, editor),
        KeyBinding::new("ctrl-alt-t", ToggleAll, editor),
        KeyBinding::new("ctrl-shift-h", RepeatColor, editor),
        KeyBinding::new("ctrl-/", OpenActions, editor),
        KeyBinding::new("ctrl-shift-0", TurnIntoText, editor),
        KeyBinding::new("ctrl-shift-1", TurnIntoHeading1, editor),
        KeyBinding::new("ctrl-shift-2", TurnIntoHeading2, editor),
        KeyBinding::new("ctrl-shift-3", TurnIntoHeading3, editor),
        KeyBinding::new("ctrl-shift-4", TurnIntoToDo, editor),
        KeyBinding::new("ctrl-shift-5", TurnIntoBullet, editor),
        KeyBinding::new("ctrl-shift-6", TurnIntoNumber, editor),
        KeyBinding::new("ctrl-shift-7", TurnIntoToggle, editor),
        KeyBinding::new("ctrl-shift-9", TurnIntoPage, editor),
        // Later bindings win, so a menu gets these keys before the text does.
        KeyBinding::new("up", MenuUp, menu),
        KeyBinding::new("down", MenuDown, menu),
        KeyBinding::new("enter", MenuPick, menu),
        KeyBinding::new("tab", MenuPick, menu),
        KeyBinding::new("escape", MenuClose, menu),
        KeyBinding::new("left", MenuLeft, Some(GRID)),
        KeyBinding::new("right", MenuRight, Some(GRID)),
    ]);
}
