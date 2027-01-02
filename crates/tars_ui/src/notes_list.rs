use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable,
    ListAlignment, ListState, Pixels, Role, SharedString, Subscription, Window, canvas, div, img,
    list, prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariant, ButtonVariants as _},
    h_flex,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{DateGroup, NoteSort, NoteSummary, PageId, TagFilter, now};

use crate::{
    access::{ring_color, with_ring},
    actions::{self, DeleteNote, NextNote, OpenNote, PreviousNote},
    dates,
    drag::{DragLabel, DraggedNote},
    icons::{SmallPicture, page_icon, thumbnail},
    library::{Library, Source, transfer::ExportScope},
    locks,
    note_pane::copy_page_link,
    note_window, shortcuts,
    theme::{self, Headed as _},
    transfer_view,
};

/// Roughly how tall a note's row is, in rems. The scrollbar uses it for rows
/// that have not been drawn yet.
const ROW_HEIGHT: f32 = 3.7;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Row {
    Header(SharedString),
    Note(PageId),
}

impl Row {
    fn note(&self) -> Option<PageId> {
        match self {
            Self::Note(id) => Some(*id),
            Self::Header(_) => None,
        }
    }
}

pub(crate) enum NotesListEvent {
    /// A note was selected, or there is none left to select.
    Selected(Option<PageId>),
    Duplicate(PageId),
    OpenInTab(PageId),
    /// The keys should go to the note now.
    Enter,
    /// The user wants a new note in the open place.
    NewNote,
}

pub(crate) struct NotesList {
    library: Entity<Library>,
    source: Source,
    selected: Option<PageId>,
    rows: Vec<Row>,
    state: ListState,
    /// The list's width when its height estimates were last set.
    known_width: Rc<Cell<Pixels>>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<NotesListEvent> for NotesList {}

impl Focusable for NotesList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn sort_label(sort: NoteSort) -> &'static str {
    match sort {
        NoteSort::Edited => "Date Edited",
        NoteSort::Created => "Date Created",
        NoteSort::Title => "Title",
    }
}

fn row_height(cx: &App) -> Pixels {
    cx.theme().font_size * ROW_HEIGHT
}

fn display_title(note: &NoteSummary) -> SharedString {
    note.display_title().to_owned().into()
}

/// Such as `#work #home`, or `Tags` if none is picked.
fn tag_filter_name(filter: &TagFilter) -> SharedString {
    let with = filter.with.iter().map(ToString::to_string);
    let without = filter.without.iter().map(|tag| format!("not {tag}"));
    let names: Vec<_> = with.chain(without).collect();
    if names.is_empty() {
        "All Tags".into()
    } else {
        names.join(" ").into()
    }
}

/// The rows for a list of sorted notes, with a header wherever a group starts.
fn build_rows(library: &Library, source: &Source) -> Vec<Row> {
    let today = dates::today();
    let sort = library.sort(source);
    let group_by_date = library.settings().group_by_date;
    let mut rows = Vec::new();
    let mut current: Option<SharedString> = None;
    let mut any_pinned = false;
    for note in library.notes_in(source) {
        let header: Option<SharedString> = if *source == Source::RecentlyDeleted {
            None
        } else if note.pinned {
            any_pinned = true;
            Some("Pinned".into())
        } else if let Some(date) = sort.date(note).filter(|_| group_by_date) {
            Some(
                DateGroup::new(dates::local_date(date), today)
                    .to_string()
                    .into(),
            )
        } else {
            any_pinned.then(|| "Notes".into())
        };
        if header != current {
            if let Some(header) = &header {
                rows.push(Row::Header(header.clone()));
            }
            current = header;
        }
        rows.push(Row::Note(note.id));
    }
    rows
}

impl NotesList {
    pub(crate) fn new(
        library: Entity<Library>,
        source: Source,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rows = build_rows(library.read(cx), &source);
        let subscriptions = [
            cx.observe(&library, |this, _, cx| this.refresh(cx)),
            // The date groups are out of date after midnight.
            cx.observe_window_activation(window, |this, _, cx| this.refresh(cx)),
        ];
        Self {
            selected: rows.iter().find_map(Row::note),
            state: ListState::new(rows.len(), ListAlignment::Top, px(400.))
                .with_uniform_item_height(row_height(cx)),
            known_width: Rc::default(),
            rows,
            library,
            source,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn selected(&self) -> Option<PageId> {
        self.selected
    }

    #[cfg(test)]
    pub(crate) fn scroll_length(&self) -> Pixels {
        self.state.max_offset_for_scrollbar().y
    }

    pub(crate) fn show(&mut self, source: Source, cx: &mut Context<Self>) {
        if self.source == source {
            return;
        }
        self.source = source;
        self.rows = build_rows(self.library.read(cx), &self.source);
        self.state
            .reset_with_uniform_height(self.rows.len(), row_height(cx));
        let first = self.rows.iter().find_map(Row::note);
        self.select(first, cx);
    }

    pub(crate) fn select(&mut self, note: Option<PageId>, cx: &mut Context<Self>) {
        if self.selected != note {
            self.selected = note;
            cx.emit(NotesListEvent::Selected(note));
        }
        self.reveal_selected();
        cx.notify();
    }

    fn selected_row(&self) -> Option<usize> {
        let selected = self.selected?;
        self.rows
            .iter()
            .position(|row| row.note() == Some(selected))
    }

    fn reveal_selected(&self) {
        if let Some(index) = self.selected_row() {
            self.state.scroll_to_reveal_item(index);
        }
    }

    /// Row heights depend on the zoom, so they must be measured again.
    pub(crate) fn zoom_changed(&self, cx: &App) {
        self.state
            .reset_with_uniform_height(self.rows.len(), row_height(cx));
        self.reveal_selected();
    }

    /// The list drops its height estimates when its width changes, so this puts
    /// them back before the scrollbar is drawn. It goes right after the list.
    fn restore_row_heights(&self, cx: &App) -> impl IntoElement + use<> {
        let state = self.state.clone();
        let known_width = self.known_width.clone();
        let height = row_height(cx);
        canvas(
            move |_, _, _| {
                let width = state.viewport_bounds().size.width;
                if known_width.replace(width) != width {
                    let _shared = state.with_uniform_item_height(height);
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_0()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let rows = build_rows(self.library.read(cx), &self.source);
        if rows != self.rows {
            let old_index = self.selected_row();
            // Replace only the rows that differ, which keeps the scroll position.
            let start = self
                .rows
                .iter()
                .zip(&rows)
                .take_while(|(old, new)| old == new)
                .count();
            let end = self.rows[start..]
                .iter()
                .rev()
                .zip(rows[start..].iter().rev())
                .take_while(|(old, new)| old == new)
                .count();
            self.state
                .splice(start..self.rows.len() - end, rows.len() - end - start);
            // Copies share one state, so this fills in the new rows.
            let _shared = self.state.clone().with_uniform_item_height(row_height(cx));
            self.rows = rows;

            let new_index = self.selected_row();
            // A page opened from a link may never have been in this list.
            let is_gone = old_index.is_some()
                || self
                    .selected
                    .is_none_or(|page| self.library.read(cx).note(page).is_none());
            if new_index.is_none() && is_gone {
                // The selected note left this list, so take the one after it.
                let from = old_index.unwrap_or_default().min(self.rows.len());
                let next = self.rows[from..]
                    .iter()
                    .find_map(Row::note)
                    .or_else(|| self.rows.iter().rev().find_map(Row::note));
                self.select(next, cx);
            } else if new_index != old_index {
                self.reveal_selected();
            }
        }
        cx.notify();
    }

    fn step(&mut self, rows: impl Iterator<Item = usize>, cx: &mut Context<Self>) {
        let mut rows = rows;
        if let Some(note) = rows.find_map(|index| self.rows.get(index)?.note()) {
            self.select(Some(note), cx);
        }
    }

    fn next_note(&mut self, _: &NextNote, _: &mut Window, cx: &mut Context<Self>) {
        let start = self.selected_row().map_or(0, |index| index + 1);
        self.step(start..self.rows.len(), cx);
    }

    fn previous_note(&mut self, _: &PreviousNote, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.selected_row().unwrap_or_default();
        self.step((0..end).rev(), cx);
    }

    fn delete_selected(&mut self, _: &DeleteNote, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.delete(id, window, cx);
        }
    }

    /// Moves a note to Recently Deleted, or asks before removing it for good.
    fn delete(&mut self, id: PageId, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let Some(note) = library.read(cx).note(id) else {
            return;
        };
        if note.deleted_at.is_none() {
            library.update(cx, |library, cx| library.trash_note(id, cx));
            return;
        }
        let title = SharedString::from(format!("Delete “{}” forever?", display_title(note)));
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let library = library.clone();
            dialog
                .confirm()
                .title(title.clone())
                .description("You can't undo this.")
                .ok_text("Delete Forever")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    library.update(cx, |library, cx| library.delete_note_forever(id, cx));
                    true
                })
        });
    }

    fn note_menu(
        menu: PopupMenu,
        list: &Entity<Self>,
        note: &NoteSummary,
        window: &mut Window,
    ) -> PopupMenu {
        let id = note.id;
        let pinned = note.pinned;
        let favorite = note.favorite.is_some();
        let archived = note.archived_at.is_some();
        let sealed = note.sealed;
        let can_be_locked = !note.is_template;
        let item = |label, icon, action: fn(&mut Self, PageId, &mut Window, &mut Context<Self>)| {
            PopupMenuItem::new(label)
                .icon(Icon::new(icon))
                .on_click(
                    window.listener_for(list, move |this, _: &ClickEvent, window, cx| {
                        action(this, id, window, cx);
                    }),
                )
        };
        if note.deleted_at.is_some() {
            return menu
                .item(item("Restore", IconName::Undo2, |this, id, _, cx| {
                    this.library
                        .update(cx, |library, cx| library.restore_note(id, cx));
                }))
                .separator()
                .item(item("Delete Forever", IconName::Trash, Self::delete).danger());
        }
        let (pin_label, pin_icon) = if pinned {
            ("Unpin Note", IconName::PinOff)
        } else {
            ("Pin Note", IconName::Pin)
        };
        menu.item(item(pin_label, pin_icon, |this, id, _, cx| {
            this.library
                .update(cx, |library, cx| library.toggle_pin(id, cx));
        }))
        .item(item(
            if favorite {
                "Remove from Favourites"
            } else {
                "Add to Favourites"
            },
            IconName::Star,
            |this, id, _, cx| {
                this.library
                    .update(cx, |library, cx| library.toggle_favorite(id, cx));
            },
        ))
        .separator()
        .item(item("Open in New Tab", IconName::Plus, |_, id, _, cx| {
            cx.emit(NotesListEvent::OpenInTab(id));
        }))
        .item(item(
            "Open in New Window",
            IconName::AppWindow,
            |this, id, _, cx| note_window::open(this.library.clone(), id, cx),
        ))
        .item(item("Copy Link", IconName::Link, |_, id, _, cx| {
            copy_page_link(id, cx);
        }))
        .when(!sealed, |menu| {
            menu.item(item("Duplicate Note", IconName::Copy, |_, id, _, cx| {
                cx.emit(NotesListEvent::Duplicate(id));
            }))
        })
        .when(!sealed, |menu| {
            menu.item(item(
                "Export…",
                IconName::Download,
                |this, id, window, cx| {
                    let scope = ExportScope::Page {
                        page: id,
                        with_inside: true,
                    };
                    transfer_view::open_export(&this.library, scope, window, cx);
                },
            ))
            .item(item("Print…", IconName::Printer, |this, id, _, cx| {
                transfer_view::print(&this.library, id, cx);
            }))
        })
        .separator()
        .when(!sealed && can_be_locked, |menu| {
            menu.item(item(
                "Lock with Password…",
                IconName::Lock,
                |this, id, window, cx| locks::lock(&this.library, id, window, cx),
            ))
        })
        .item(item(
            if archived {
                "Take Out of Archive"
            } else {
                "Archive"
            },
            IconName::Archive,
            |this, id, _, cx| {
                this.library.update(cx, |library, cx| {
                    let is_listed = library.note(id).is_some_and(NoteSummary::is_listed);
                    if is_listed {
                        library.archive(id, cx);
                    } else {
                        library.unarchive(id, cx);
                    }
                });
            },
        ))
        .item(item("Delete Note", IconName::Trash, Self::delete).danger())
    }

    fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.rows.get(index) {
            Some(Row::Header(label)) => div()
                .px_4()
                .pt_3()
                .pb_1()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(theme::label(label, cx))
                .into_any_element(),
            Some(Row::Note(id)) => match self.library.read(cx).note(*id).cloned() {
                Some(note) => self.render_note(&note, window, cx),
                None => div().into_any_element(),
            },
            None => div().into_any_element(),
        }
    }

    fn render_note(
        &self,
        note: &NoteSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = note.id;
        let pinned = note.pinned;
        let deleted = note.deleted_at.is_some();
        let title = display_title(note);
        let label = title.clone();
        let list = cx.entity();
        let selected = self.selected == Some(id);
        let date = match note.deleted_at {
            Some(time) => match dates::days_left(time, now()) {
                1 => "1 day left".into(),
                days => format!("{days} days left"),
            },
            None => {
                let sort = self.library.read(cx).sort(&self.source);
                dates::short(sort.date(note).unwrap_or(note.edited_at), dates::today())
            }
        };
        let preview = if note.sealed {
            "Locked".into()
        } else if note.preview.is_empty() {
            "No additional text".into()
        } else {
            SharedString::from(note.preview.clone())
        };
        let small = note.thumbnail.as_ref();
        let small = small.map(|file| thumbnail(file, &self.library, window, cx));
        let icon = note.icon.as_ref().map(|icon| {
            let color = cx.theme().muted_foreground;
            page_icon(Some(icon), 1., color, self.library.read(cx), cx)
        });
        let note = note.clone();
        let locked = note.locked || note.sealed;
        let spoken = SharedString::from(match (pinned && !deleted, locked) {
            (true, true) => format!("{date}, pinned, locked. {preview}"),
            (true, false) => format!("{date}, pinned. {preview}"),
            (false, true) => format!("{date}, locked. {preview}"),
            (false, false) => format!("{date}. {preview}"),
        });
        let has_keys = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let theme = cx.theme();
        let ring = ring_color(cx);
        let hover = theme.list_hover;
        let muted = if selected {
            theme.foreground.opacity(0.7)
        } else {
            theme.muted_foreground
        };

        div()
            .px_2()
            .child(
                h_flex()
                    .id(SharedString::from(id.to_string()))
                    .role(Role::ListBoxOption)
                    .aria_label(title.clone())
                    .aria_description(spoken)
                    .aria_selected(selected)
                    .when(selected, |row| row.aria_active_descendant())
                    .when(selected && has_keys, |row| with_ring(row, ring))
                    .px_3()
                    .py_2()
                    .gap_2()
                    .rounded(theme.radius)
                    .map(|row| {
                        if selected {
                            row.bg(theme::selected_note(cx))
                        } else {
                            row.hover(|row| row.bg(hover))
                        }
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .children(icon)
                                    .child(div().flex_1().min_w_0().truncate().child(title))
                                    .children(selected.then(|| theme::light(cx)).flatten())
                                    .when(locked, |row| {
                                        row.child(
                                            Icon::new(IconName::Lock).xsmall().text_color(muted),
                                        )
                                    })
                                    .when(pinned && !deleted, |row| {
                                        row.child(
                                            Icon::new(IconName::Pin).xsmall().text_color(muted),
                                        )
                                    }),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .text_xs()
                                    .child(div().flex_none().child(date))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_color(muted)
                                            .child(preview),
                                    ),
                            ),
                    )
                    .children(small.and_then(|small| {
                        let place = div()
                            .flex_none()
                            .size(rems(2.25))
                            .rounded(px(4.))
                            .overflow_hidden();
                        match small {
                            SmallPicture::Ready(image) => {
                                Some(place.child(img(image).size_full().rounded(px(4.))))
                            }
                            SmallPicture::Loading => Some(place),
                            SmallPicture::Failed => None,
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus.focus(window, cx);
                        this.select(Some(id), cx);
                    }))
                    .on_drag(DraggedNote(id), move |_, _, _, cx| {
                        DragLabel::new(label.clone(), cx)
                    })
                    .context_menu(move |menu, window, _| {
                        Self::note_menu(menu, &list, &note, window)
                    }),
            )
            .into_any_element()
    }

    fn sort_menu(
        menu: PopupMenu,
        library: &Entity<Library>,
        source: &Source,
        cx: &App,
    ) -> PopupMenu {
        let default = library.read(cx).settings().sort;
        let grouped = library.read(cx).settings().group_by_date;
        // Only folders have an order of their own.
        let folder = match source {
            Source::Folder(id) => library.read(cx).folder(*id),
            Source::AllNotes
            | Source::Notes
            | Source::Tags(_)
            | Source::Templates
            | Source::Archive
            | Source::RecentlyDeleted => None,
        };
        let mut options: Vec<(String, Option<NoteSort>)> = NoteSort::ALL
            .into_iter()
            .map(|sort| (sort_label(sort).to_owned(), Some(sort)))
            .collect();
        let (current, folder) = match folder {
            Some(folder) => {
                let label = format!("Default ({})", sort_label(default));
                options.insert(0, (label, None));
                (folder.sort, Some(folder.id))
            }
            None => (Some(default), None),
        };

        let menu = options
            .into_iter()
            .fold(menu.label("Sort Notes By"), |menu, (label, sort)| {
                let library = library.clone();
                menu.item(PopupMenuItem::new(label).checked(sort == current).on_click(
                    move |_, _, cx| {
                        library.update(cx, |library, cx| match (folder, sort) {
                            (Some(folder), sort) => library.set_folder_sort(folder, sort, cx),
                            (None, Some(sort)) => {
                                library.update_settings(cx, |settings| settings.sort = sort);
                            }
                            (None, None) => {}
                        });
                    },
                ))
            });
        let library = library.clone();
        menu.separator().item(
            PopupMenuItem::new("Group by Date")
                .checked(grouped)
                .on_click(move |_, _, cx| {
                    library.update(cx, |library, cx| {
                        library.update_settings(cx, |settings| {
                            settings.group_by_date = !settings.group_by_date;
                        });
                    });
                }),
        )
    }

    /// Whether a new note would show up in this list.
    fn takes_new_notes(&self) -> bool {
        match self.source {
            Source::RecentlyDeleted | Source::Archive => false,
            Source::AllNotes
            | Source::Notes
            | Source::Templates
            | Source::Folder(_)
            | Source::Tags(_) => true,
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library.read(cx);
        let name = match &self.source {
            Source::Tags(filter) => tag_filter_name(filter),
            Source::AllNotes => "All Notes".into(),
            Source::Notes => "Notes".into(),
            Source::Templates => "Templates".into(),
            Source::Archive => "Archive".into(),
            Source::RecentlyDeleted => "Recently Deleted".into(),
            Source::Folder(id) => library
                .folder(*id)
                .map(|folder| SharedString::from(folder.name.clone()))
                .unwrap_or_default(),
        };
        let count = self.rows.iter().filter_map(Row::note).count();
        let count = if count == 1 {
            "1 note".into()
        } else {
            format!("{count} notes")
        };
        let source = self.source.clone();
        let library = self.library.clone();
        h_flex()
            .pl_4()
            .pr_2()
            .py_2()
            .gap_2()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .in_heading_font(cx)
                            .child(name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(count),
                    ),
            )
            .when(self.source != Source::RecentlyDeleted, |header| {
                header.child(
                    Button::new("sort")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::ArrowDownUp))
                        .tooltip("Sort")
                        .dropdown_menu(move |menu, _, cx| {
                            Self::sort_menu(menu, &library, &source, cx)
                        }),
                )
            })
            .when(self.takes_new_notes(), |header| {
                header.child(
                    Button::new("list-new-note")
                        .primary()
                        .small()
                        .icon(Icon::new(IconName::SquarePen))
                        .tooltip(shortcuts::tip("New note", "Ctrl+N", cx))
                        .debug_selector(|| "list-new-note".into())
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(NotesListEvent::NewNote))),
                )
            })
    }
}

impl Render for NotesList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.rows.is_empty();
        v_flex()
            .id("notes-list")
            .role(Role::ListBox)
            .aria_label("Notes")
            .size_full()
            .key_context(actions::NOTES_LIST)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::next_note))
            .on_action(cx.listener(Self::previous_note))
            .on_action(cx.listener(Self::delete_selected))
            .on_action(cx.listener(|this, _: &OpenNote, window, cx| {
                // Otherwise it's for a button in here, such as the one that sorts.
                if this.focus.is_focused(window) {
                    cx.emit(NotesListEvent::Enter);
                } else {
                    cx.propagate();
                }
            }))
            .child(self.header(cx))
            .map(|column| {
                if empty {
                    column.child(
                        v_flex()
                            .flex_1()
                            .items_center()
                            .pt(rems(4.))
                            .text_color(cx.theme().muted_foreground)
                            .child("No Notes"),
                    )
                } else {
                    column.child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(
                                list(
                                    self.state.clone(),
                                    cx.processor(|this, index, window, cx| {
                                        this.render_row(index, window, cx)
                                    }),
                                )
                                .size_full(),
                            )
                            .child(self.restore_row_heights(cx))
                            .vertical_scrollbar(&self.state),
                    )
                }
            })
    }
}
