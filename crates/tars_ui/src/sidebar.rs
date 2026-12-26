use std::collections::HashSet;

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, SharedString, Stateful,
    Subscription, Window, div, prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariant, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem},
    notification::Notification,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{Folder, FolderId, Matching, PageId, Tag, TagFilter};

use crate::{
    actions::{self, CancelRename},
    drag::{DragLabel, DraggedFolder, DraggedNote},
    icons::page_icon,
    library::{Counts, Library, LibraryEvent, Source},
    settings::{NewNoteStyle, TEXT_SIZES, ThemeChoice},
    smart_folder_form::SmartFolderForm,
    theme,
};

/// What the rest of the window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    Notes(Source),
    Graph,
}

/// The user picked another place.
pub(crate) struct PlaceChanged(pub Place);

/// The user clicked one of the favourites.
pub(crate) struct FavoriteOpened(pub PageId);

struct Rename {
    folder: FolderId,
    input: Entity<InputState>,
    _events: Subscription,
}

pub(crate) struct Sidebar {
    library: Entity<Library>,
    place: Place,
    counts: Counts,
    collapsed: HashSet<FolderId>,
    rename: Option<Rename>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PlaceChanged> for Sidebar {}
impl EventEmitter<FavoriteOpened> for Sidebar {}

impl Sidebar {
    pub(crate) fn new(library: Entity<Library>, cx: &mut Context<Self>) -> Self {
        let subscriptions = [
            cx.observe(&library, |this, library, cx| {
                this.counts = library.read(cx).counts();
                this.leave_missing_place(cx);
                cx.notify();
            }),
            cx.subscribe(&library, |this, _, event, cx| match event {
                LibraryEvent::TagReplaced { from, to: Some(to) } => this.follow_tag(from, to, cx),
                // A tag without notes is no longer shown anyway.
                LibraryEvent::TagReplaced { to: None, .. }
                | LibraryEvent::MissingPageMade { .. }
                | LibraryEvent::SaveFailed
                | LibraryEvent::SyncedChanged { .. }
                | LibraryEvent::Notice(_)
                | LibraryEvent::ContentChanged { .. } => {}
            }),
        ];
        Self {
            counts: library.read(cx).counts(),
            library,
            place: Place::Notes(Source::AllNotes),
            collapsed: HashSet::new(),
            rename: None,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) const fn place(&self) -> &Place {
        &self.place
    }

    /// The folder or tag that was selected may be gone.
    fn leave_missing_place(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let place = match &self.place {
            Place::Notes(Source::Folder(id)) if library.folder(*id).is_none() => Source::AllNotes,
            Place::Notes(Source::Tags(filter)) if !filter.is_empty() => {
                let tags = library.tags();
                let mut left = filter.clone();
                left.with.retain(|tag| tags.contains_key(tag));
                left.without.retain(|tag| tags.contains_key(tag));
                if left.is_empty() {
                    Source::AllNotes
                } else {
                    Source::Tags(left)
                }
            }
            Place::Notes(_) | Place::Graph => return,
        };
        self.open(Place::Notes(place), cx);
    }

    fn follow_tag(&mut self, from: &Tag, to: &Tag, cx: &mut Context<Self>) {
        let Place::Notes(Source::Tags(filter)) = &self.place else {
            return;
        };
        let mut filter = filter.clone();
        for tags in [&mut filter.with, &mut filter.without] {
            if let Some(index) = tags.iter().position(|tag| tag == from) {
                tags.remove(index);
                if !tags.contains(to) {
                    tags.insert(index, to.clone());
                }
            }
        }
        self.open(Place::Notes(Source::Tags(filter)), cx);
    }

    pub(crate) fn open(&mut self, place: Place, cx: &mut Context<Self>) {
        if self.place != place {
            self.place = place.clone();
            cx.emit(PlaceChanged(place));
            cx.notify();
        }
    }

    pub(crate) fn create_folder(
        &mut self,
        parent: Option<FolderId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self
            .library
            .update(cx, |library, cx| library.create_folder(parent, cx));
        if let Some(parent) = parent {
            self.collapsed.remove(&parent);
        }
        self.open(Place::Notes(Source::Folder(id)), cx);
        self.start_rename(id, window, cx);
    }

    fn start_rename(&mut self, id: FolderId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self
            .library
            .read(cx)
            .folder(id)
            .map(|folder| folder.name.clone())
        else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let events = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.finish_rename(cx),
            InputEvent::Change | InputEvent::Focus => {}
        });
        self.rename = Some(Rename {
            folder: id,
            input: input.clone(),
            _events: events,
        });
        cx.notify();
        input.update(cx, |input, cx| {
            let everything = 0..input.value().len();
            input.set_selections(vec![(everything, false)], cx);
            input.focus(window, cx);
        });
    }

    #[cfg(test)]
    pub(crate) fn new_name(&self, cx: &App) -> Option<String> {
        let rename = self.rename.as_ref()?;
        Some(rename.input.read(cx).value().to_string())
    }

    fn finish_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        let name = rename.input.read(cx).value().trim().to_owned();
        if !name.is_empty() {
            self.library.update(cx, |library, cx| {
                library.rename_folder(rename.folder, name, cx);
            });
        }
        cx.notify();
    }

    fn confirm_delete_folder(&self, id: FolderId, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let Some(folder) = library.read(cx).folder(id) else {
            return;
        };
        let title = SharedString::from(format!("Delete “{}”?", folder.name));
        let description = if folder.rules.is_some() {
            "The notes in it stay where they are."
        } else {
            "Folders inside it are deleted too. The notes go to Recently Deleted."
        };
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let library = library.clone();
            dialog
                .confirm()
                .title(title.clone())
                .description(description)
                .ok_text("Delete Folder")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    library.update(cx, |library, cx| library.delete_folder(id, cx));
                    true
                })
        });
    }

    fn confirm_make_smart(&mut self, id: FolderId, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let Some(tag) = library.read(cx).tag_for_smart_folder(id) else {
            return;
        };
        let Some(folder) = library.read(cx).folder(id) else {
            return;
        };
        let title = SharedString::from(format!("Make “{}” a smart folder?", folder.name));
        let description = SharedString::from(format!(
            "Its notes move to Notes and get the tag {tag}. The folder then shows every note with \
             that tag. You can't undo this."
        ));
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let library = library.clone();
            dialog
                .confirm()
                .title(title.clone())
                .description(description.clone())
                .ok_text("Make Smart Folder")
                .on_ok(move |_, _, cx| {
                    library.update(cx, |library, cx| library.make_smart(id, cx));
                    true
                })
        });
    }

    fn rename_tag(&self, tag: &Tag, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(tag.as_str().to_owned()));
        name.update(cx, |name, cx| {
            let all = 0..name.value().len();
            name.focus(window, cx);
            name.set_selections(vec![(all, false)], cx);
        });
        let from = tag.clone();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (library, name, from) = (library.clone(), name.clone(), from.clone());
            dialog
                .confirm()
                .title("Rename Tag")
                .description("It changes in every note. An existing name joins the two tags.")
                .child(Input::new(&name))
                .ok_text("Rename")
                .on_ok(move |_, window, cx| {
                    let typed = name.read(cx).value();
                    let Ok(to) = typed.trim().trim_start_matches('#').parse::<Tag>() else {
                        window.push_notification(
                            Notification::warning(
                                "A tag is one word with a letter. It can have - and _ in it.",
                            )
                            .id::<Tag>(),
                            cx,
                        );
                        return false;
                    };
                    library.update(cx, |library, cx| library.rename_tag(&from, to, cx));
                    true
                })
        });
    }

    fn confirm_delete_tag(&self, tag: &Tag, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let tag = tag.clone();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (library, tag) = (library.clone(), tag.clone());
            dialog
                .confirm()
                .title(SharedString::from(format!("Delete {tag}?")))
                .description("It becomes ordinary text in every note. You can't undo this.")
                .ok_text("Delete Tag")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    library.update(cx, |library, cx| library.delete_tag(&tag, cx));
                    true
                })
        });
    }

    fn folder_menu(
        menu: PopupMenu,
        sidebar: &Entity<Self>,
        folder: &Folder,
        can_be_smart: bool,
        window: &mut Window,
    ) -> PopupMenu {
        let id = folder.id;
        let nested = folder.parent.is_some();
        let smart = folder.rules.is_some();
        let item =
            |label, icon, action: fn(&mut Self, FolderId, &mut Window, &mut Context<Self>)| {
                PopupMenuItem::new(label)
                    .icon(Icon::new(icon))
                    .on_click(window.listener_for(
                        sidebar,
                        move |this, _: &ClickEvent, window, cx| {
                            action(this, id, window, cx);
                        },
                    ))
            };
        menu.item(item("Rename", IconName::Pencil, Self::start_rename))
            .when(smart, |menu| {
                menu.item(item(
                    "Edit Rules",
                    IconName::SlidersHorizontal,
                    |this, id, window, cx| {
                        SmartFolderForm::open(this.library.clone(), Some(id), window, cx);
                    },
                ))
            })
            .when(!smart, |menu| {
                menu.item(item(
                    "New Folder Inside",
                    IconName::FolderPlus,
                    |this, id, window, cx| this.create_folder(Some(id), window, cx),
                ))
            })
            .when(can_be_smart, |menu| {
                menu.item(item(
                    "Make Into Smart Folder",
                    IconName::FolderCog,
                    Self::confirm_make_smart,
                ))
            })
            .when(nested, |menu| {
                menu.item(item(
                    "Move to Top Level",
                    IconName::CornerLeftUp,
                    |this, id, _, cx| {
                        this.library
                            .update(cx, |library, cx| library.move_folder(id, None, cx));
                    },
                ))
            })
            .separator()
            .item(
                item("Delete Folder", IconName::Trash, |this, id, window, cx| {
                    this.confirm_delete_folder(id, window, cx);
                })
                .danger(),
            )
    }

    /// Folders in the order they appear, with how deeply each is nested.
    fn visible_folders(&self, cx: &App) -> Vec<(Folder, usize, bool)> {
        fn add(
            library: &Library,
            collapsed: &HashSet<FolderId>,
            parent: Option<FolderId>,
            depth: usize,
            rows: &mut Vec<(Folder, usize, bool)>,
        ) {
            for folder in library.folders_in(parent) {
                let has_children = !library.folders_in(Some(folder.id)).is_empty();
                rows.push((folder.clone(), depth, has_children));
                if !collapsed.contains(&folder.id) {
                    add(library, collapsed, Some(folder.id), depth + 1, rows);
                }
            }
        }
        let mut rows = Vec::new();
        add(self.library.read(cx), &self.collapsed, None, 0, &mut rows);
        rows
    }

    fn row(
        &self,
        id: impl Into<gpui::ElementId>,
        source: Source,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let place = Place::Notes(source);
        let theme = cx.theme();
        let hover = theme.sidebar_accent.opacity(0.6);
        h_flex()
            .id(id)
            .h(rems(1.75))
            .mx_2()
            .px_2()
            .gap_2()
            .text_sm()
            .rounded(theme.radius)
            .map(|row| {
                if self.place == place {
                    row.bg(theme.sidebar_accent)
                } else {
                    row.hover(|row| row.bg(hover))
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| this.open(place.clone(), cx)))
    }

    fn count(&self, source: &Source, cx: &App) -> Option<impl IntoElement + use<>> {
        self.library.read(cx).settings().show_counts.then(|| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(self.counts.get(source).to_string())
        })
    }

    fn fixed_row(
        &self,
        label: &'static str,
        icon: IconName,
        source: Source,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let count = self.count(&source, cx);
        self.row(label, source, cx)
            .child(Icon::new(icon).small().text_color(theme::accent(cx)))
            .child(div().flex_1().truncate().child(label))
            .children(count)
    }

    fn folder_row(
        &self,
        folder: &Folder,
        depth: usize,
        has_children: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = folder.id;
        let name = SharedString::from(folder.name.clone());
        let smart = folder.rules.is_some();
        let can_be_smart = self.library.read(cx).tag_for_smart_folder(id).is_some();
        let folder = folder.clone();
        let rename = self.rename.as_ref().filter(|rename| rename.folder == id);
        let collapsed = self.collapsed.contains(&id);
        let muted = cx.theme().muted_foreground;
        let library = self.library.clone();
        let sidebar = cx.entity();

        let arrow = div()
            .id("arrow")
            .flex_none()
            .size(rems(0.875))
            .when(has_children, |arrow| {
                let icon = if collapsed {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronDown
                };
                arrow
                    .child(Icon::new(icon).xsmall().text_color(muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if !this.collapsed.remove(&id) {
                            this.collapsed.insert(id);
                        }
                        cx.notify();
                    }))
            });

        self.row(SharedString::from(id.to_string()), Source::Folder(id), cx)
            .pl(rems(0.25 + 0.875 * depth as f32))
            .gap_1p5()
            .child(arrow)
            .child(
                Icon::new(if smart {
                    IconName::FolderCog
                } else {
                    IconName::Folder
                })
                .small()
                .text_color(theme::accent(cx)),
            )
            .map(|row| match rename {
                Some(rename) => row.child(
                    div()
                        .flex_1()
                        .key_context(actions::FOLDER_NAME)
                        .on_action(cx.listener(|this, _: &CancelRename, _, cx| {
                            this.rename = None;
                            cx.notify();
                        }))
                        .child(Input::new(&rename.input).xsmall()),
                ),
                None => row
                    .child(div().flex_1().truncate().child(name.clone()))
                    .children(self.count(&Source::Folder(id), cx))
                    .on_drag(DraggedFolder(id), move |_, _, _, cx| {
                        DragLabel::new(name.clone(), cx)
                    }),
            })
            .can_drop(move |dragged, _, cx| {
                // A smart folder picks its own notes.
                !smart
                    && dragged
                        .downcast_ref::<DraggedFolder>()
                        .is_none_or(|folder| library.read(cx).can_move_folder(folder.0, Some(id)))
            })
            .drag_over::<DraggedNote>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .drag_over::<DraggedFolder>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(move |this, note: &DraggedNote, _, cx| {
                this.library
                    .update(cx, |library, cx| library.move_note(note.0, Some(id), cx));
            }))
            .on_drop(cx.listener(move |this, folder: &DraggedFolder, _, cx| {
                this.library.update(cx, |library, cx| {
                    library.move_folder(folder.0, Some(id), cx);
                });
            }))
            .context_menu(move |menu, window, _| {
                Self::folder_menu(menu, &sidebar, &folder, can_be_smart, window)
            })
            .into_any_element()
    }

    fn settings_menu(
        menu: PopupMenu,
        library: &Entity<Library>,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let settings = library.read(cx).settings().clone();
        let show_counts = library.clone();
        let themes = library.clone();
        let sizes = library.clone();
        let styles = library.clone();
        let sort_checked = library.clone();
        menu.submenu("Theme", window, cx, move |menu, _, _| {
            ThemeChoice::ALL.into_iter().fold(menu, |menu, choice| {
                let library = themes.clone();
                menu.item(
                    PopupMenuItem::new(choice.label())
                        .checked(settings.theme == choice)
                        .on_click(move |_, _, cx| {
                            library.update(cx, |library, cx| {
                                library.update_settings(cx, |settings| settings.theme = choice);
                            });
                        }),
                )
            })
        })
        .submenu("Text Size", window, cx, move |menu, _, _| {
            TEXT_SIZES.into_iter().fold(menu, |menu, size| {
                let library = sizes.clone();
                menu.item(
                    PopupMenuItem::new(size.to_string())
                        .checked(settings.text_size == size)
                        .on_click(move |_, _, cx| {
                            library.update(cx, |library, cx| {
                                library.update_settings(cx, |settings| settings.text_size = size);
                            });
                        }),
                )
            })
        })
        .submenu("New Notes Start With", window, cx, move |menu, _, _| {
            NewNoteStyle::ALL.into_iter().fold(menu, |menu, style| {
                let library = styles.clone();
                menu.item(
                    PopupMenuItem::new(style.label())
                        .checked(settings.new_note_style == style)
                        .on_click(move |_, _, cx| {
                            library.update(cx, |library, cx| {
                                library.update_settings(cx, |settings| {
                                    settings.new_note_style = style;
                                });
                            });
                        }),
                )
            })
        })
        .separator()
        .item(
            PopupMenuItem::new("Move Ticked To-dos to the Bottom")
                .checked(settings.sort_checked)
                .on_click(move |_, _, cx| {
                    sort_checked.update(cx, |library, cx| {
                        library.update_settings(cx, |settings| {
                            settings.sort_checked = !settings.sort_checked;
                        });
                    });
                }),
        )
        .item(
            PopupMenuItem::new("Show Note Counts")
                .checked(settings.show_counts)
                .on_click(move |_, _, cx| {
                    show_counts.update(cx, |library, cx| {
                        library.update_settings(cx, |settings| {
                            settings.show_counts = !settings.show_counts;
                        });
                    });
                }),
        )
    }

    fn bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library.clone();
        let sidebar = cx.entity();
        let graph_open = self.place == Place::Graph;
        h_flex()
            .p_2()
            .gap_1()
            .border_t_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                Button::new("graph")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Waypoints))
                    .tooltip("Graph (Ctrl+G)")
                    .when(graph_open, |button| button.bg(cx.theme().sidebar_accent))
                    .on_click(cx.listener(|this, _, _, cx| this.open(Place::Graph, cx))),
            )
            .child(
                Button::new("settings")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Settings))
                    .tooltip("Settings")
                    .dropdown_menu_with_anchor(
                        gpui::Anchor::BottomLeft,
                        move |menu, window, cx| Self::settings_menu(menu, &library, window, cx),
                    ),
            )
            .child(div().flex_1())
            .child(
                Button::new("new-folder")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::FolderPlus))
                    .tooltip("New Folder")
                    .dropdown_menu_with_anchor(gpui::Anchor::BottomRight, move |menu, window, _| {
                        let new = |label, icon, action: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                            PopupMenuItem::new(label).icon(Icon::new(icon)).on_click(
                                window.listener_for(&sidebar, move |this, _: &ClickEvent, window, cx| {
                                    action(this, window, cx);
                                }),
                            )
                        };
                        menu.item(new("New Folder", IconName::FolderPlus, |this, window, cx| {
                            this.create_folder(None, window, cx);
                        }))
                        .item(new(
                            "New Smart Folder",
                            IconName::FolderCog,
                            |this, window, cx| {
                                SmartFolderForm::open(this.library.clone(), None, window, cx);
                            },
                        ))
                    }),
            )
    }

    fn heading(label: &'static str, cx: &Context<Self>) -> Div {
        h_flex()
            .px_4()
            .pt_3()
            .pb_1()
            .justify_between()
            .text_xs()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(cx.theme().muted_foreground)
            .child(label)
    }

    fn favorites(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let library = self.library.read(cx);
        let pages: Vec<(PageId, SharedString, AnyElement)> = library
            .favorites()
            .into_iter()
            .map(|note| {
                let accent = theme::accent(cx);
                let icon = match note.icon.as_ref() {
                    Some(icon) => page_icon(Some(icon), 1., accent, library, cx),
                    None => Icon::new(IconName::Star)
                        .small()
                        .text_color(accent)
                        .into_any_element(),
                };
                (note.id, note.display_title().to_owned().into(), icon)
            })
            .collect();
        if pages.is_empty() {
            return Vec::new();
        }
        let theme = cx.theme();
        let (hover, radius) = (theme.sidebar_accent.opacity(0.6), theme.radius);
        let rows = pages.into_iter().map(|(page, title, icon)| {
            let library = self.library.clone();
            h_flex()
                .id(SharedString::from(format!("favorite-{page}")))
                .h(rems(1.75))
                .mx_2()
                .px_2()
                .gap_2()
                .text_sm()
                .rounded(radius)
                .hover(|row| row.bg(hover))
                .child(icon)
                .child(div().flex_1().truncate().child(title))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(FavoriteOpened(page))))
                .context_menu(move |menu, _, _| {
                    let library = library.clone();
                    let remove = PopupMenuItem::new("Remove from Favourites")
                        .icon(Icon::new(IconName::StarOff))
                        .on_click(move |_, _, cx| {
                            library.update(cx, |library, cx| library.toggle_favorite(page, cx));
                        });
                    menu.item(remove)
                })
                .into_any_element()
        });
        let rows: Vec<_> = rows.collect();
        let mut section = vec![Self::heading("Favourites", cx).into_any_element()];
        section.extend(rows);
        section.push(div().h_2().into_any_element());
        section
    }

    /// The tags that are picked, if a list of tags is open.
    const fn tag_filter(&self) -> Option<&TagFilter> {
        match &self.place {
            Place::Notes(Source::Tags(filter)) => Some(filter),
            Place::Notes(_) | Place::Graph => None,
        }
    }

    pub(crate) fn click_tag(&mut self, tag: &Tag, cx: &mut Context<Self>) {
        let mut filter = self.tag_filter().cloned().unwrap_or_default();
        filter.click(tag);
        let source = if filter.is_empty() {
            Source::AllNotes
        } else {
            Source::Tags(filter)
        };
        self.open(Place::Notes(source), cx);
    }

    fn tag_chip(&self, tag: &Tag, cx: &Context<Self>) -> AnyElement {
        let filter = self.tag_filter();
        let is_in = filter.is_some_and(|filter| filter.with.contains(tag));
        let is_out = filter.is_some_and(|filter| filter.without.contains(tag));
        let clicked = tag.clone();
        let named = tag.clone();
        let sidebar = cx.entity();
        Self::chip(SharedString::from(tag.to_string()), is_in, cx)
            .when(is_out, |chip| {
                chip.line_through()
                    .text_color(cx.theme().muted_foreground)
                    .border_color(cx.theme().muted_foreground)
            })
            .on_click(cx.listener(move |this, _, _, cx| this.click_tag(&clicked, cx)))
            .context_menu(move |menu, window, _| {
                let item =
                    |label, icon, action: fn(&Self, &Tag, &mut Window, &mut Context<Self>)| {
                        let tag = named.clone();
                        PopupMenuItem::new(label).icon(Icon::new(icon)).on_click(
                            window.listener_for(
                                &sidebar,
                                move |this, _: &ClickEvent, window, cx| {
                                    action(this, &tag, window, cx)
                                },
                            ),
                        )
                    };
                menu.item(item("Rename Tag", IconName::Pencil, Self::rename_tag))
                    .item(item("Delete Tag", IconName::Trash, Self::confirm_delete_tag).danger())
            })
            .into_any_element()
    }

    fn chip(label: SharedString, is_on: bool, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        div()
            .id(label.clone())
            .max_w_full()
            .truncate()
            .px_2()
            .py(px(1.))
            .text_xs()
            .rounded_full()
            .border_1()
            .border_color(theme.sidebar_border)
            .cursor_pointer()
            .map(|chip| {
                if is_on {
                    chip.bg(theme::selected_note(cx))
                        .text_color(theme.foreground)
                } else {
                    chip.bg(theme.sidebar_accent)
                }
            })
            .child(label)
    }

    fn tags(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let tags: Vec<Tag> = self.library.read(cx).tags().into_keys().cloned().collect();
        if tags.is_empty() {
            return None;
        }
        let filter = self.tag_filter();
        let shows_all = filter.is_some_and(TagFilter::is_empty);
        // With one tag, all and any are the same.
        let matching = filter.filter(|filter| filter.with.len() > 1).map(|filter| {
            let (label, other) = match filter.matching {
                Matching::All => ("All selected", Matching::Any),
                Matching::Any => ("Any selected", Matching::All),
            };
            let next = TagFilter {
                matching: other,
                ..filter.clone()
            };
            div()
                .id("matching")
                .cursor_pointer()
                .hover(|label| label.underline())
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open(Place::Notes(Source::Tags(next.clone())), cx);
                }))
        });
        let all =
            Self::chip("All Tags".into(), shows_all, cx).on_click(cx.listener(|this, _, _, cx| {
                this.open(Place::Notes(Source::Tags(TagFilter::default())), cx);
            }));
        let chips: Vec<_> = tags.iter().map(|tag| self.tag_chip(tag, cx)).collect();
        Some(
            v_flex()
                .child(Self::heading("Tags", cx).children(matching))
                .child(
                    h_flex()
                        .px_3()
                        .pb_2()
                        .gap_1()
                        .flex_wrap()
                        .child(all)
                        .children(chips),
                ),
        )
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let folders: Vec<_> = self
            .visible_folders(cx)
            .iter()
            .map(|(folder, depth, has_children)| self.folder_row(folder, *depth, *has_children, cx))
            .collect();
        let notes = self
            .fixed_row("Notes", IconName::Folder, Source::Notes, cx)
            .drag_over::<DraggedNote>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(|this, note: &DraggedNote, _, cx| {
                this.library
                    .update(cx, |library, cx| library.move_note(note.0, None, cx));
            }));
        let has_templates = self.library.read(cx).has_templates();
        let templates = has_templates
            .then(|| self.fixed_row("Templates", IconName::LayoutTemplate, Source::Templates, cx));
        let deleted = self
            .fixed_row(
                "Recently Deleted",
                IconName::Trash,
                Source::RecentlyDeleted,
                cx,
            )
            .drag_over::<DraggedNote>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(|this, note: &DraggedNote, _, cx| {
                this.library
                    .update(cx, |library, cx| library.trash_note(note.0, cx));
            }));

        v_flex()
            .size_full()
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(
                div().flex_1().min_h_0().child(
                    v_flex()
                        .size_full()
                        .py_2()
                        .gap(px(1.))
                        .children(self.favorites(cx))
                        .child(self.fixed_row(
                            "All Notes",
                            IconName::NotebookText,
                            Source::AllNotes,
                            cx,
                        ))
                        .child(notes)
                        .children(folders)
                        .children(templates)
                        .child(deleted)
                        .children(self.tags(cx))
                        .overflow_y_scrollbar(),
                ),
            )
            .child(self.bottom_bar(cx))
    }
}
