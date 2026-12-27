//! The shortcuts that the user can change.

use std::collections::{BTreeMap, HashMap};

use gpui::{App, Entity, Global, KeyBinding, Keystroke, SharedString};

use crate::library::Library;

/// The keys that the user chose, by the name of an action. `None` for one that
/// should have no keys.
pub(crate) type ChosenKeys = BTreeMap<String, Option<String>>;

/// An action whose keys can be changed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Command {
    /// The name that GPUI has for the action.
    pub name: &'static str,
    pub label: &'static str,
}

/// A heading in the list of shortcuts, and what is below it.
pub(crate) const GROUPS: [(&str, &[Command]); 4] = [
    (
        "Notes and windows",
        &[
            command("tars::NewNote", "New note"),
            command("tars::OpenSearch", "Search all notes"),
            command("tars::FindInPage", "Find in this note"),
            command("tars::OpenTab", "New tab"),
            command("tars::CloseTab", "Close the tab"),
            command("tars::ReopenTab", "Reopen a closed tab"),
            command("tars::NextTab", "Next tab"),
            command("tars::PreviousTab", "Previous tab"),
            command("tars::NewWindow", "New window"),
            command("tars::GoBack", "Back"),
            command("tars::GoForward", "Forward"),
            command("tars::GoUp", "Go to the page around this one"),
            command("tars::CopyPageLink", "Copy the link to this note"),
            command("tars::OpenPageOptions", "Page options"),
            command("tars::NextPane", "Go to the sidebar, the list or the note"),
            command("tars::PreviousPane", "Go the other way round"),
        ],
    ),
    (
        "What is shown",
        &[
            command("tars::ToggleSidebar", "Sidebar"),
            command("tars::OpenGraph", "Graph"),
            command("tars::ToggleLocalGraph", "Graph around this note"),
            command("tars::ToggleAttachments", "Attachments"),
            command("tars::OpenCalendar", "Calendar"),
            command("tars::ToggleTheme", "Light or dark"),
            command("tars::ZoomIn", "Larger"),
            command("tars::ZoomOut", "Smaller"),
            command("tars::ResetZoom", "Normal size"),
            command("tars::OpenSettings", "Settings"),
        ],
    ),
    (
        "Text",
        &[
            command("editor::ToggleBold", "Bold"),
            command("editor::ToggleItalic", "Italic"),
            command("editor::ToggleUnderline", "Underline"),
            command("editor::ToggleStrikethrough", "Strikethrough"),
            command("editor::ToggleCode", "Code"),
            command("editor::EditLink", "Link"),
            command("editor::AddEquation", "Equation"),
            command("editor::AddComment", "Comment"),
            command("editor::RepeatColor", "Last used colour"),
            command("editor::PastePlain", "Paste without formatting"),
        ],
    ),
    (
        "Blocks",
        &[
            command("editor::OpenActions", "Menu of the block"),
            command("editor::Duplicate", "Duplicate"),
            command("editor::MoveBlockUp", "Move up"),
            command("editor::MoveBlockDown", "Move down"),
            command("editor::ToggleAll", "Open or close all toggles"),
            command("editor::TurnIntoText", "Turn into text"),
            command("editor::TurnIntoHeading1", "Turn into heading 1"),
            command("editor::TurnIntoHeading2", "Turn into heading 2"),
            command("editor::TurnIntoHeading3", "Turn into heading 3"),
            command("editor::TurnIntoToDo", "Turn into a to-do"),
            command("editor::TurnIntoBullet", "Turn into a bulleted list"),
            command("editor::TurnIntoNumber", "Turn into a numbered list"),
            command("editor::TurnIntoToggle", "Turn into a toggle"),
            command("editor::TurnIntoPage", "Turn into a page"),
        ],
    ),
];

const fn command(name: &'static str, label: &'static str) -> Command {
    Command { name, label }
}

pub(crate) fn commands() -> impl Iterator<Item = &'static Command> {
    GROUPS.iter().flat_map(|(_, commands)| *commands)
}

/// Every shortcut as Tars comes with it.
struct UsualKeys(Vec<KeyBinding>);

impl Global for UsualKeys {}

/// Remembers the shortcuts that are set now. Call after they are all added.
pub(crate) fn init(cx: &mut App) {
    let keymap = cx.key_bindings();
    let usual = keymap.borrow().bindings().cloned().collect();
    cx.set_global(UsualKeys(usual));
}

fn name_of(binding: &KeyBinding) -> &'static str {
    binding.action().name()
}

/// The keys of a shortcut, such as `ctrl-shift-l`.
fn keys_of(binding: &KeyBinding, cx: &App) -> String {
    let os = cx.platform_info().os;
    let keys = binding.keystrokes().iter().map(|keys| keys.unparse(os));
    keys.collect::<Vec<_>>().join(" ")
}

/// Such as `Ctrl+Shift+L` for `ctrl-shift-l`.
pub(crate) fn label(keys: &str) -> String {
    // The last part can be a minus itself.
    let (before, last) = match keys.strip_suffix("--") {
        Some(before) => (before, "-"),
        None => keys.rsplit_once('-').unwrap_or(("", keys)),
    };
    let modifiers = before.split('-').filter(|part| !part.is_empty());
    let name = |part: &str| match part {
        "win" | "cmd" | "super" => "Win".to_owned(),
        "pageup" => "Page Up".to_owned(),
        "pagedown" => "Page Down".to_owned(),
        part => {
            let mut letters = part.chars();
            let first = letters.next().into_iter().flat_map(char::to_uppercase);
            first.chain(letters).collect()
        }
    };
    modifiers
        .chain([last])
        .map(name)
        .collect::<Vec<_>>()
        .join("+")
}

/// The keys that an action has without the user's changes.
pub(crate) fn usual_keys(name: &str, cx: &App) -> Option<String> {
    let usual = &cx.try_global::<UsualKeys>()?.0;
    let first = usual.iter().find(|binding| name_of(binding) == name)?;
    Some(keys_of(first, cx))
}

/// The keys that an action has now.
pub(crate) fn keys_now(name: &str, chosen: &ChosenKeys, cx: &App) -> Option<String> {
    match chosen.get(name) {
        Some(keys) => keys.clone(),
        None => usual_keys(name, cx),
    }
}

/// A tooltip with the keys that an action has now, such as `Search (Ctrl+P)`.
/// `usual` are those that it comes with.
pub(crate) fn tip(text: &str, usual: &str, cx: &App) -> SharedString {
    match tars_editor::shown_keys(usual, cx) {
        Some(keys) => format!("{text} ({keys})").into(),
        None => text.to_owned().into(),
    }
}

/// Makes the user's shortcuts work, in place of all that are set now.
pub(crate) fn apply(chosen: &ChosenKeys, cx: &mut App) {
    let Some(usual) = cx.try_global::<UsualKeys>().map(|usual| usual.0.clone()) else {
        return;
    };
    let mut bindings = Vec::with_capacity(usual.len());
    let mut changed = HashMap::new();
    for binding in &usual {
        let Some(keys) = chosen.get(name_of(binding)) else {
            bindings.push(binding.clone());
            continue;
        };
        // A shortcut can have several usual keys, but menus show the first.
        let shown = label(&usual_keys(name_of(binding), cx).unwrap_or_default());
        let now = keys.as_deref().map(|keys| label(keys).into());
        changed.insert(shown, now);
        let Some(keys) = keys else {
            continue;
        };
        let action = binding.action().boxed_clone();
        match KeyBinding::load(keys, action, binding.predicate(), false, None, cx) {
            Ok(binding) => bindings.push(binding),
            Err(error) => tracing::warn!("a shortcut has keys that don't exist: {error}"),
        }
    }
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
    tars_editor::set_changed_keys(changed, cx);
}

/// Makes the shortcuts in the settings work, now and whenever they change.
pub(crate) fn follow(library: &Entity<Library>, cx: &mut App) {
    let mut applied = ChosenKeys::new();
    let mut update = move |library: Entity<Library>, cx: &mut App| {
        let chosen = &library.read(cx).settings().shortcuts;
        if *chosen != applied {
            applied = chosen.clone();
            apply(&applied, cx);
        }
    };
    update(library.clone(), cx);
    cx.observe(library, update).detach();
}

/// What pressed keys would mean as a shortcut for an action.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    Free(String),
    /// Another command has them, and can give them up.
    Taken(String, &'static Command),
    Refused(&'static str),
}

pub(crate) fn fit(pressed: &Keystroke, name: &str, chosen: &ChosenKeys, cx: &App) -> Fit {
    let held = pressed.modifiers;
    let is_function_key = pressed
        .key
        .strip_prefix('f')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    if !(held.control || held.alt || is_function_key) {
        return Fit::Refused("Hold Ctrl or Alt too, or use a key such as F6.");
    }
    if held.platform {
        return Fit::Refused("Windows keeps these keys for itself.");
    }
    let keys = pressed.unparse(cx.platform_info().os);
    if matches!(
        &*keys,
        "alt-f4" | "alt-tab" | "alt-escape" | "ctrl-escape" | "ctrl-shift-escape" | "alt-space"
    ) {
        return Fit::Refused("Windows keeps these keys for itself.");
    }
    let mut others = commands().filter(|other| other.name != name);
    let other = others.find(|other| keys_now(other.name, chosen, cx).as_deref() == Some(&*keys));
    if let Some(other) = other {
        return Fit::Taken(keys, other);
    }
    // Copying, moving the cursor and so on can't be changed.
    let is_fixed = cx.try_global::<UsualKeys>().is_some_and(|usual| {
        usual.0.iter().any(|binding| {
            keys_of(binding, cx) == keys
                && !commands().any(|command| command.name == name_of(binding))
        })
    });
    if is_fixed {
        return Fit::Refused("Tars needs these keys for something that can't be changed.");
    }
    Fit::Free(keys)
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    fn pressed(keys: &'static str) -> Keystroke {
        Keystroke::parse(keys).unwrap()
    }

    #[gpui::test]
    fn every_command_has_an_action_and_keys_of_its_own(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            let mut seen = HashMap::new();
            for command in commands() {
                let keys = usual_keys(command.name, cx)
                    .unwrap_or_else(|| panic!("{} has no keys", command.name));
                if let Some(other) = seen.insert(keys, command.name) {
                    panic!("{other} and {} have the same keys", command.name);
                }
            }
        });
    }

    #[gpui::test]
    fn keys_are_checked_before_they_are_used(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            let mut chosen = ChosenKeys::new();
            let new_note = "tars::NewNote";
            let fits = |keys, chosen: &ChosenKeys| fit(&pressed(keys), new_note, chosen, cx);
            assert_eq!(fits("ctrl-alt-n", &chosen), Fit::Free("ctrl-alt-n".into()));
            assert_eq!(fits("ctrl-n", &chosen), Fit::Free("ctrl-n".into()));
            assert_eq!(fits("f9", &chosen), Fit::Free("f9".into()));
            for wrong in ["n", "shift-n", "alt-f4", "ctrl-c"] {
                assert!(matches!(fits(wrong, &chosen), Fit::Refused(_)), "{wrong}");
            }
            let Fit::Taken(_, other) = fits("ctrl-b", &chosen) else {
                panic!("bold has these keys");
            };
            assert_eq!(other.label, "Bold");
            chosen.insert(other.name.into(), None);
            assert_eq!(fits("ctrl-b", &chosen), Fit::Free("ctrl-b".into()));
        });
    }

    #[test]
    fn keys_have_names_that_people_know() {
        for (keys, name) in [
            ("ctrl-shift-l", "Ctrl+Shift+L"),
            ("ctrl--", "Ctrl+-"),
            ("ctrl-[", "Ctrl+["),
            ("win-shift-n", "Win+Shift+N"),
            ("ctrl-pageup", "Ctrl+Page Up"),
            ("f6", "F6"),
        ] {
            assert_eq!(label(keys), name);
        }
    }
}
