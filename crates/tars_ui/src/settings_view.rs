//! The window with everything that the user can set.

use std::{path::PathBuf, rc::Rc};

use gpui::{
    AnyElement, App, ClipboardItem, Context, Div, Entity, KeystrokeEvent, PathPromptOptions,
    SharedString, Subscription, Task, Window, div, img, prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    switch::Switch,
    v_flex,
};
use gpui_kit_assets::IconName;

use crate::{
    database::select,
    library::Library,
    locks,
    notes_folder::{self, NotesFolder},
    settings::{NewNoteStyle, Settings, TEXT_SIZES, ToolbarButton},
    shortcuts::{self, Command, Fit},
};

mod appearance;
mod calendars;

/// After how many minutes locked notes close. 0 is never.
const LOCK_TIMES: [u16; 6] = [1, 5, 15, 30, 60, 0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    General,
    Appearance,
    Toolbar,
    Shortcuts,
    QuickNotes,
    LockedNotes,
    Calendars,
    Emoji,
    About,
}

impl Section {
    const ALL: [Self; 9] = [
        Self::General,
        Self::Appearance,
        Self::Toolbar,
        Self::Shortcuts,
        Self::QuickNotes,
        Self::LockedNotes,
        Self::Calendars,
        Self::Emoji,
        Self::About,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Toolbar => "Toolbar",
            Self::Shortcuts => "Shortcuts",
            Self::QuickNotes => "Quick notes and tray",
            Self::LockedNotes => "Locked notes",
            Self::Calendars => "Calendars",
            Self::Emoji => "Your emoji",
            Self::About => "About Tars",
        }
    }

    const fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings,
            Self::Appearance => IconName::Palette,
            Self::Toolbar => IconName::PanelTop,
            Self::Shortcuts => IconName::Keyboard,
            Self::QuickNotes => IconName::Zap,
            Self::LockedNotes => IconName::Lock,
            Self::Calendars => IconName::Calendar,
            Self::Emoji => IconName::FaceSlightlySmiling,
            Self::About => IconName::Info,
        }
    }
}

/// What the next keys are for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeysFor {
    Command(&'static Command),
    QuickNote,
}

enum Keys {
    Ready,
    /// The next keys that are pressed are taken.
    Listening {
        what: KeysFor,
        _keys: Subscription,
    },
    /// Another command has them.
    Taken {
        command: &'static Command,
        keys: String,
        other: &'static Command,
    },
    Refused {
        what: KeysFor,
        why: &'static str,
    },
}

enum Adding {
    No,
    Busy,
    Failed(SharedString),
}

pub(crate) struct SettingsView {
    library: Entity<Library>,
    section: Section,
    keys: Keys,
    /// Which shortcuts to show.
    search: Entity<InputState>,
    emoji_name: Entity<InputState>,
    adding: Adding,
    /// The link of a new calendar.
    calendar_link: Entity<InputState>,
    adding_calendar: Adding,
    calendar_names: Vec<calendars::CalendarName>,
    /// The names of the user's pictures for the glass look.
    backdrops: Vec<String>,
    adding_backdrop: Adding,
    /// Why the notes can't move to the chosen folder.
    folder_problem: Option<SharedString>,
    listing: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

/// Keys that work in every app, so they must not be typed by accident.
fn quick_note_keys(event: &KeystrokeEvent, cx: &App) -> Option<String> {
    let keys = &event.keystroke;
    let held = keys.modifiers;
    let is_letter = keys.key.len() == 1 && keys.key.as_bytes()[0].is_ascii_alphanumeric();
    let is_function_key = keys
        .key
        .strip_prefix('f')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    let fits = (held.control || held.alt || held.platform)
        && (is_letter || is_function_key || keys.key == "space");
    fits.then(|| keys.unparse(cx.platform_info().os))
}

impl SettingsView {
    fn new(library: Entity<Library>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search shortcuts"));
        let emoji_name = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        let calendar_link =
            cx.new(|cx| InputState::new(window, cx).placeholder("Paste the link of a calendar"));
        let subscriptions = [
            cx.observe_in(&library, window, |this, _, window, cx| {
                this.follow_calendars(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(
                &calendar_link,
                window,
                |this, _, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.add_calendar(window, cx),
                    InputEvent::Change | InputEvent::Focus | InputEvent::Blur => {}
                },
            ),
            cx.subscribe(&search, |_, _, event, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } | InputEvent::Focus | InputEvent::Blur => {}
            }),
        ];
        let mut this = Self {
            library,
            section: Section::General,
            keys: Keys::Ready,
            search,
            emoji_name,
            adding: Adding::No,
            calendar_link,
            adding_calendar: Adding::No,
            calendar_names: Vec::new(),
            backdrops: Vec::new(),
            adding_backdrop: Adding::No,
            folder_problem: None,
            listing: None,
            _subscriptions: subscriptions,
        };
        this.list_backdrops(cx);
        this.follow_calendars(window, cx);
        this
    }

    fn settings<'a>(&self, cx: &'a App) -> &'a Settings {
        self.library.read(cx).settings()
    }

    fn change(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.library
            .update(cx, |library, cx| library.update_settings(cx, change));
    }

    // Keys

    fn listen(&mut self, what: KeysFor, window: &Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let here = window.window_handle();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != here {
                return;
            }
            // An error here means that the settings were closed.
            if this
                .update(cx, |this, cx| this.pressed(event, cx))
                .is_ok_and(|taken| taken)
            {
                cx.stop_propagation();
            }
        });
        self.keys = Keys::Listening { what, _keys: keys };
        cx.notify();
    }

    /// Takes the keys that were pressed. Returns whether it waited for them.
    fn pressed(&mut self, event: &KeystrokeEvent, cx: &mut Context<Self>) -> bool {
        let Keys::Listening { what, .. } = self.keys else {
            return false;
        };
        cx.notify();
        let pressed = &event.keystroke;
        if !pressed.modifiers.modified() && pressed.key == "escape" {
            self.keys = Keys::Ready;
            return true;
        }
        self.keys = match what {
            KeysFor::QuickNote => match quick_note_keys(event, cx) {
                Some(keys) => {
                    self.change(cx, |settings| settings.quick_note_keys = Some(keys));
                    Keys::Ready
                }
                None => Keys::Refused {
                    what,
                    why: "Hold Ctrl, Alt or the Windows key with a letter, a number or an F key.",
                },
            },
            KeysFor::Command(command) => {
                let chosen = &self.settings(cx).shortcuts;
                match shortcuts::fit(pressed, command.name, chosen, cx) {
                    Fit::Free(keys) => {
                        self.set_keys(command, Some(keys), cx);
                        Keys::Ready
                    }
                    Fit::Taken(keys, other) => Keys::Taken {
                        command,
                        keys,
                        other,
                    },
                    Fit::Refused(why) => Keys::Refused { what, why },
                }
            }
        };
        true
    }

    fn set_keys(&self, command: &Command, keys: Option<String>, cx: &mut Context<Self>) {
        let is_usual = keys == shortcuts::usual_keys(command.name, cx);
        self.change(cx, |settings| {
            if is_usual {
                settings.shortcuts.remove(command.name);
            } else {
                settings.shortcuts.insert(command.name.into(), keys);
            }
        });
    }

    /// Gives a command the keys that another one had.
    fn take_keys(&mut self, cx: &mut Context<Self>) {
        let Keys::Taken {
            command,
            keys,
            other,
        } = std::mem::replace(&mut self.keys, Keys::Ready)
        else {
            return;
        };
        self.set_keys(other, None, cx);
        self.set_keys(command, Some(keys), cx);
        cx.notify();
    }

    fn is_listening(&self, what: KeysFor) -> bool {
        matches!(&self.keys, Keys::Listening { what: now, .. } if *now == what)
    }

    fn keys_button(
        &self,
        id: impl Into<gpui::ElementId>,
        what: KeysFor,
        keys: Option<String>,
        cx: &Context<Self>,
    ) -> Button {
        let label = if self.is_listening(what) {
            "Press the keys…".into()
        } else {
            keys.map_or_else(|| "None".into(), |keys| shortcuts::label(&keys))
        };
        Button::new(id)
            .small()
            .label(label)
            .on_click(cx.listener(move |this, _, window, cx| this.listen(what, window, cx)))
    }

    /// What went wrong with the keys that were pressed for something.
    fn keys_problem(&self, what: KeysFor, cx: &mut Context<Self>) -> Option<Div> {
        let problem = |text: SharedString| {
            h_flex()
                .gap_2()
                .pb_1()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(div().flex_1().child(text))
        };
        match &self.keys {
            Keys::Refused { what: now, why } if *now == what => Some(problem((*why).into())),
            Keys::Taken {
                command,
                keys,
                other,
            } if KeysFor::Command(command) == what => {
                let keys = shortcuts::label(keys);
                let text = format!("{keys} is used for “{}”.", other.label);
                Some(
                    problem(text.into()).child(
                        Button::new("take-keys")
                            .xsmall()
                            .label("Use it here")
                            .debug_selector(|| "take-keys".into())
                            .on_click(cx.listener(|this, _, _, cx| this.take_keys(cx))),
                    ),
                )
            }
            Keys::Refused { .. } | Keys::Taken { .. } | Keys::Ready | Keys::Listening { .. } => {
                None
            }
        }
    }

    // Emoji

    fn choose_emoji(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use Picture".into()),
        });
        cx.spawn(async move |this, cx| {
            // An error means that the dialog went away without an answer.
            let paths = paths.await.ok().and_then(Result::ok).flatten();
            let Some(path) = paths.and_then(|paths| paths.into_iter().next()) else {
                return;
            };
            // An error here only means that the settings were closed.
            this.update(cx, |this, cx| this.add_emoji(path, cx)).ok();
        })
        .detach();
    }

    fn add_emoji(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let name = self.emoji_name.read(cx).value();
        let added = self
            .library
            .update(cx, |library, cx| library.add_emoji(&name, path, cx));
        self.adding = Adding::Busy;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let added = added.await;
            // An error here only means that the settings were closed.
            this.update(cx, |this, cx| {
                this.adding = match added {
                    Ok(()) => Adding::No,
                    Err(why) => Adding::Failed(why),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // The folder with the notes

    fn choose_folder(&mut self, window: &Window, cx: &mut Context<Self>) {
        let chosen = notes_folder::ask_for_folder(cx);
        self.folder_problem = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = chosen.await else {
                return;
            };
            // An error here only means that the settings were closed.
            this.update_in(cx, |this, window, cx| {
                let Some(folders) = notes_folder::notes_folder(cx) else {
                    return;
                };
                match folders.check_move(&chosen) {
                    Ok(folder) => Self::confirm_move(folders, folder, cx.entity(), window, cx),
                    Err(why) => this.folder_problem = Some(why),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn confirm_move(
        folders: Rc<dyn NotesFolder>,
        folder: PathBuf,
        view: Entity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let text = SharedString::from(format!(
            "They go to {}. Tars closes, moves everything and opens again. With many pictures or \
             videos this can take a few minutes.",
            folder.display()
        ));
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (folders, folder, view) = (folders.clone(), folder.clone(), view.clone());
            dialog
                .confirm()
                .title("Move your notes?")
                .description(text.clone())
                .ok_text("Move")
                .on_ok(move |_, _, cx| {
                    match folders.move_at_restart(&folder) {
                        // All windows save their notes while closing.
                        Ok(()) => cx.quit(),
                        Err(why) => view.update(cx, |this, cx| {
                            this.folder_problem = Some(why);
                            cx.notify();
                        }),
                    }
                    true
                })
        });
    }

    // Drawing

    fn line(label: impl Into<SharedString>) -> Div {
        h_flex()
            .min_h(rems(2.25))
            .gap_3()
            .child(div().flex_1().min_w_0().child(label.into()))
    }

    fn note(text: impl Into<SharedString>, cx: &App) -> Div {
        div()
            .pb_2()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(text.into())
    }

    fn switch(
        &self,
        id: &'static str,
        label: &'static str,
        is_on: bool,
        cx: &mut Context<Self>,
        set: fn(&mut Settings, bool),
    ) -> Div {
        Self::line(label).child(Switch::new(id).checked(is_on).on_click(cx.listener(
            move |this, on: &bool, _, cx| {
                let on = *on;
                this.change(cx, |settings| set(settings, on));
            },
        )))
    }

    fn general(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings(cx).clone();
        let sizes = TEXT_SIZES.map(|size| (size.to_string().into(), size));
        let styles = NewNoteStyle::ALL.map(|style| (style.label().into(), style));
        v_flex()
            .child(Self::line("Text size of notes").child(select(
                "text-size",
                &settings.text_size,
                sizes.into(),
                cx,
                |this: &mut Self, size, _, cx| {
                    this.change(cx, |settings| settings.text_size = size);
                },
            )))
            .child(Self::line("New notes start with").child(select(
                "new-note-style",
                &settings.new_note_style,
                styles.into(),
                cx,
                |this: &mut Self, style, _, cx| {
                    this.change(cx, |settings| settings.new_note_style = style);
                },
            )))
            .child(self.switch(
                "check-spelling",
                "Check spelling",
                settings.check_spelling,
                cx,
                |settings, on| settings.check_spelling = on,
            ))
            .child(Self::note(
                "Uses the languages that Windows has. More can be added in its settings.",
                cx,
            ))
            .child(self.switch(
                "sort-checked",
                "Move ticked to-dos to the bottom",
                settings.sort_checked,
                cx,
                |settings, on| settings.sort_checked = on,
            ))
            .child(self.switch(
                "group-by-date",
                "Group the list of notes by date",
                settings.group_by_date,
                cx,
                |settings, on| settings.group_by_date = on,
            ))
            .child(self.switch(
                "show-counts",
                "Show how many notes a folder has",
                settings.show_counts,
                cx,
                |settings, on| settings.show_counts = on,
            ))
            .child(self.switch(
                "show-outline",
                "Show the headings at the edge of a note",
                settings.show_outline,
                cx,
                |settings, on| settings.show_outline = on,
            ))
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.settings(cx).toolbar.clone();
        let buttons = ToolbarButton::ALL.into_iter().map(|button| {
            Self::line(button.label()).child(
                Switch::new(SharedString::from(format!("toolbar-{button:?}")))
                    .checked(shown.contains(&button))
                    .on_click(cx.listener(move |this, on: &bool, _, cx| {
                        let on = *on;
                        this.change(cx, |settings| {
                            settings.toolbar.retain(|other| *other != button);
                            if on {
                                settings.toolbar.push(button);
                            }
                        });
                    })),
            )
        });
        let buttons: Vec<_> = buttons.collect();
        v_flex()
            .child(Self::note(
                "The buttons at the top right of the window.",
                cx,
            ))
            .children(buttons)
    }

    fn shortcuts(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.settings(cx).shortcuts.clone();
        let typed = self.search.read(cx).value().trim().to_lowercase();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (group, commands) in &shortcuts::GROUPS {
            let keys_now = |command: &Command| shortcuts::keys_now(command.name, &chosen, cx);
            let found: Vec<_> = commands
                .iter()
                .map(|command| (command, keys_now(command)))
                .filter(|(command, keys)| {
                    let keys = keys.as_deref().map(shortcuts::label).unwrap_or_default();
                    command.label.to_lowercase().contains(&typed)
                        || keys.to_lowercase().contains(&typed)
                })
                .collect();
            if found.is_empty() {
                continue;
            }
            rows.push(
                div()
                    .pt_3()
                    .pb_1()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child(*group)
                    .into_any_element(),
            );
            for (command, keys) in found {
                let what = KeysFor::Command(command);
                let is_changed = chosen.contains_key(command.name);
                let has_keys = keys.is_some();
                let button = self
                    .keys_button(command.name, what, keys, cx)
                    .debug_selector(|| command.name.into());
                let line = Self::line(command.label)
                    .when(is_changed, |line| {
                        line.child(
                            Button::new(SharedString::from(format!("usual-{}", command.name)))
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(IconName::Undo2))
                                .tooltip("Back to the usual keys")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.keys = Keys::Ready;
                                    this.change(cx, |settings| {
                                        settings.shortcuts.remove(command.name);
                                    });
                                })),
                        )
                    })
                    .when(has_keys, |line| {
                        line.child(
                            Button::new(SharedString::from(format!("no-keys-{}", command.name)))
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(IconName::Close))
                                .tooltip("Remove the keys")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.keys = Keys::Ready;
                                    this.set_keys(command, None, cx);
                                })),
                        )
                    })
                    .child(button);
                rows.push(line.into_any_element());
                rows.extend(
                    self.keys_problem(what, cx)
                        .map(|row| row.into_any_element()),
                );
            }
        }
        v_flex()
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.search).small()))
                    .child(
                        Button::new("usual-shortcuts")
                            .small()
                            .label("Reset All")
                            .disabled(chosen.is_empty())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.keys = Keys::Ready;
                                this.change(cx, |settings| settings.shortcuts.clear());
                            })),
                    ),
            )
            .children(rows)
            .child(
                Self::note(
                    "Click the keys of a line to change them. Moving the cursor, copying and the \
                 like always have the keys that Windows uses.",
                    cx,
                )
                .pt_3(),
            )
    }

    fn quick_notes(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings(cx).clone();
        let has_keys = settings.quick_note_keys.is_some();
        v_flex()
            .child(
                Self::line("Keys for a quick note, from any app")
                    .when(has_keys, |line| {
                        line.child(
                            Button::new("no-quick-note")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(IconName::Close))
                                .tooltip("Remove the keys")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.keys = Keys::Ready;
                                    this.change(cx, |settings| settings.quick_note_keys = None);
                                })),
                        )
                    })
                    .child(self.keys_button(
                        "quick-note-keys",
                        KeysFor::QuickNote,
                        settings.quick_note_keys,
                        cx,
                    )),
            )
            .children(self.keys_problem(KeysFor::QuickNote, cx))
            .child(self.switch(
                "quick-note-is-new",
                "Always start a new note",
                settings.quick_note_is_new,
                cx,
                |settings, on| settings.quick_note_is_new = on,
            ))
            .child(Self::note(
                "Otherwise the keys open your last quick note again. Quick notes are in the \
                 folder Quick Notes.",
                cx,
            ))
            .child(self.switch(
                "stay-in-tray",
                "Stay beside the clock when the last window closes",
                settings.stay_in_tray,
                cx,
                |settings, on| settings.stay_in_tray = on,
            ))
            .child(Self::note(
                "Reminders and quick notes only work while Tars runs. Quit it from its menu \
                 beside the clock.",
                cx,
            ))
    }

    fn locked_notes(&self, cx: &mut Context<Self>) -> Div {
        let after = self.settings(cx).lock_after_minutes;
        let times = LOCK_TIMES.map(|minutes| {
            let label = match minutes {
                0 => "Never".into(),
                1 => "1 minute".into(),
                60 => "1 hour".into(),
                _ => format!("{minutes} minutes").into(),
            };
            (label, minutes)
        });
        let library = self.library.read(cx);
        let has_password = library.has_password();
        let is_open = library.has_open_locks();
        let (for_password, for_lock) = (self.library.clone(), self.library.clone());
        v_flex()
            .child(
                Self::line("Lock again when Tars wasn't used for").child(select(
                    "lock-after",
                    &after,
                    times.into(),
                    cx,
                    |this: &mut Self, minutes, _, cx| {
                        this.change(cx, |settings| settings.lock_after_minutes = minutes);
                    },
                )),
            )
            .child(
                Self::line("Password").child(
                    Button::new("change-password")
                        .small()
                        .label(if has_password { "Change…" } else { "Set…" })
                        .on_click(move |_, window, cx| {
                            locks::change_password(&for_password, window, cx);
                        }),
                ),
            )
            .child(
                Self::line("Locked notes that are open now").child(
                    Button::new("lock-now")
                        .small()
                        .label("Lock Now")
                        .disabled(!is_open)
                        .on_click(move |_, _, cx| {
                            for_lock.update(cx, |library, cx| library.lock_all(cx));
                        }),
                ),
            )
            .child(Self::note(locks::NO_WAY_BACK, cx))
    }

    fn emoji(&self, cx: &mut Context<Self>) -> Div {
        let library = self.library.read(cx);
        let emoji = library.emoji().iter().map(|emoji| {
            let name = emoji.name.clone();
            let path = library.file_path(&emoji.hash);
            h_flex()
                .min_h(rems(2.25))
                .gap_3()
                .child(img(path).size(rems(1.5)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(format!(":{name}:")),
                )
                .child(
                    Button::new(SharedString::from(format!("delete-emoji-{name}")))
                        .ghost()
                        .xsmall()
                        .icon(Icon::new(IconName::Trash))
                        .tooltip("Remove")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.library
                                .update(cx, |library, cx| library.delete_emoji(&name, cx));
                        })),
                )
        });
        let emoji: Vec<_> = emoji.collect();
        let is_busy = matches!(self.adding, Adding::Busy);
        let problem = match &self.adding {
            Adding::Failed(why) => Some(why.clone()),
            Adding::No | Adding::Busy => None,
        };
        v_flex()
            .child(Self::note(
                "Make a picture into an emoji. Type : and its name in a note to use it. \
                 Notes keep an emoji that you remove here.",
                cx,
            ))
            .child(
                h_flex()
                    .gap_2()
                    .pb_2()
                    .child(div().flex_1().child(Input::new(&self.emoji_name).small()))
                    .child(
                        Button::new("add-emoji")
                            .small()
                            .label("Choose Picture…")
                            .loading(is_busy)
                            .disabled(is_busy)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_emoji(cx))),
                    ),
            )
            .children(problem.map(|why| {
                div()
                    .pb_2()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(why)
            }))
            .children(emoji)
    }

    fn about(&self, cx: &mut Context<Self>) -> Div {
        let folder = self.library.read(cx).data_folder();
        let shown: SharedString = folder.display().to_string().into();
        let copied = shown.clone();
        v_flex()
            .child(Self::line(format!("Tars {}", env!("CARGO_PKG_VERSION"))))
            .child(Self::note(
                "Tars does not look for updates by itself. To update \
                 it, run the installer of a newer version. Your notes stay.",
                cx,
            ))
            .child(
                Self::line("Your notes are in this folder")
                    .child(
                        Button::new("copy-folder")
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::Copy))
                            .tooltip("Copy the path")
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    copied.to_string(),
                                ));
                            }),
                    )
                    .child(
                        Button::new("open-folder")
                            .small()
                            .label("Show")
                            .on_click(move |_, _, cx| cx.reveal_path(&folder)),
                    )
                    .children(notes_folder::notes_folder(cx).map(|_| {
                        Button::new("move-folder")
                            .small()
                            .label("Move…")
                            .debug_selector(|| "move-folder".into())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose_folder(window, cx);
                            }))
                    })),
            )
            .child(Self::note(shown, cx))
            .children(self.folder_problem.clone().map(|why| {
                div()
                    .pb_2()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(why)
            }))
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sections = Section::ALL.map(|section| {
            let is_open = self.section == section;
            Button::new(section.label())
                .ghost()
                .small()
                .w_full()
                .icon(Icon::new(section.icon()))
                .label(section.label())
                // Pushes the rest to the left. Buttons put it in the middle.
                .child(div().flex_1())
                .when(is_open, |button| button.bg(cx.theme().accent))
                .debug_selector(move || format!("settings-{section:?}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.section = section;
                    this.keys = Keys::Ready;
                    this.folder_problem = None;
                    cx.notify();
                }))
        });
        let content = match self.section {
            Section::General => self.general(cx),
            Section::Appearance => self.appearance(window, cx),
            Section::Toolbar => self.toolbar(cx),
            Section::Shortcuts => self.shortcuts(cx),
            Section::QuickNotes => self.quick_notes(cx),
            Section::LockedNotes => self.locked_notes(cx),
            Section::Calendars => self.calendars(cx),
            Section::Emoji => self.emoji(cx),
            Section::About => self.about(cx),
        };
        h_flex()
            .h(rems(28.))
            .items_start()
            .gap_4()
            .child(v_flex().flex_none().w(rems(12.)).gap_1().children(sections))
            .child(
                div().flex_1().min_w_0().h_full().child(
                    v_flex()
                        // Each section starts at its top.
                        .id(self.section.label())
                        .size_full()
                        .pr_3()
                        .overflow_y_scrollbar()
                        .child(content),
                ),
            )
    }
}

pub(crate) fn open(library: &Entity<Library>, window: &mut Window, cx: &mut App) {
    open_at(library, Section::General, window, cx);
}

/// Opens the settings where calendars are added.
pub(crate) fn open_calendars(library: &Entity<Library>, window: &mut Window, cx: &mut App) {
    open_at(library, Section::Calendars, window, cx);
}

fn open_at(library: &Entity<Library>, section: Section, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let view = cx.new(|cx| {
        let mut view = SettingsView::new(library.clone(), window, cx);
        view.section = section;
        view
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title("Settings")
            .w(px(760.))
            // Enter is for the fields inside.
            .on_ok(|_, _, _| false)
            .child(view.clone())
    });
}
