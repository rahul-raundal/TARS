mod panes;
mod tabs;

use anyhow::Result;
use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable as _, MouseButton,
    NavigationDirection, SharedString, Subscription, Task, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowOptions, div, prelude::*, px, rems, size,
};
use gpui_base::Root;
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, TitleBar, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    notification::Notification,
    resizable::{ResizableState, resizable_panel},
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{PageId, PageLink, Tag, TagFilter};

use crate::{
    actions::{
        self, CloseTab, CopyPageLink, FindInPage, GoBack, GoForward, GoUp, NewNote, NewWindow,
        NextPane, NextTab, OpenCalendar, OpenGraph, OpenPageOptions, OpenSearch, OpenSettings,
        OpenTab, PreviousPane, PreviousTab, ReopenTab, ResetZoom, ToggleAttachments,
        ToggleLocalGraph, ToggleSidebar, ToggleTheme, ZoomIn, ZoomOut,
    },
    attachments::{Attachments, AttachmentsEvent},
    calendar_view::{CalendarView, CalendarViewEvent},
    database::act,
    desktop,
    gallery::{CardOpened, Gallery},
    graph_panel::{GraphPanel, GraphPanelEvent, Scope},
    history::History,
    library::{Library, Source},
    note_pane::{FocusOnOpen, NotePane},
    note_window::{focus_for, show_problems, watch_use},
    notes_list::{NotesList, NotesListEvent},
    search_box::{SearchBox, SearchBoxEvent},
    settings::{NotesView, Settings, ThemeChoice, ToolbarButton},
    settings_view, shortcuts,
    sidebar::{FavoriteOpened, NoteWanted, Place, PlaceChanged, Sidebar},
    theme, transfer_view,
};

use self::tabs::{ClosedTab, Tab};

const TITLE: &str = "Tars";

/// The main Tars window: sidebar, notes list and note.
pub struct MainWindow {
    library: Entity<Library>,
    sidebar: Entity<Sidebar>,
    list: Entity<NotesList>,
    /// The note of the open tab.
    note: Entity<NotePane>,
    /// There is always at least one.
    tabs: Vec<Tab>,
    /// Which tab is open.
    tab: usize,
    /// The one closed last is at the end.
    closed_tabs: Vec<ClosedTab>,
    gallery: Entity<Gallery>,
    graph: Entity<GraphPanel>,
    calendar: Entity<CalendarView>,
    /// The graph around the open note.
    local_graph: Entity<GraphPanel>,
    /// Whether the gallery is hidden behind a note that was opened from it.
    note_covers_gallery: bool,
    /// Shown instead of the notes while it is open.
    attachments: Option<(Entity<Attachments>, Subscription)>,
    history: History,
    search: Option<(Entity<SearchBox>, Subscription)>,
    sidebar_columns: Entity<ResizableState>,
    note_columns: Entity<ResizableState>,
    graph_columns: Entity<ResizableState>,
    /// The settings the theme was last set from.
    applied: Settings,
    focus: FocusHandle,
    /// For the gallery and the attachments.
    cards_focus: FocusHandle,
    _subscriptions: [Subscription; 12],
}

/// Opens a page in the main window that `window` is.
pub(crate) fn go_to(page: PageId, window: &mut Window, cx: &mut App) {
    let root = window.root::<Root>().flatten();
    let view = root.map(|root| root.read(cx).view().clone());
    if let Some(Ok(main)) = view.map(|view| view.downcast::<MainWindow>()) {
        main.update(cx, |main, cx| {
            main.open_page(PageLink::page(page), window, cx);
        });
    }
}

impl MainWindow {
    fn new(library: Entity<Library>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = library.read(cx).settings().clone();
        let folder = library.read(cx).data_folder();
        theme::apply(&settings, &folder, cx);

        let sidebar = cx.new(|cx| Sidebar::new(library.clone(), cx));
        let list = cx.new(|cx| NotesList::new(library.clone(), Source::AllNotes, window, cx));
        let tab = Tab::first(&library, window, cx);
        let note = tab.note.clone();
        let gallery = cx.new(|cx| Gallery::new(library.clone(), Source::AllNotes, cx));
        let graph = cx.new(|cx| GraphPanel::new(library.clone(), Scope::Everything, window, cx));
        let calendar = cx.new(|cx| CalendarView::new(library.clone(), cx));
        let local_graph =
            cx.new(|cx| GraphPanel::new(library.clone(), Scope::AroundPage(None), window, cx));
        let first = list.read(cx).selected();
        note.update(cx, |note, cx| {
            note.open(first, FocusOnOpen::Unchanged, window, cx);
        });

        local_graph.update(cx, |graph, cx| graph.follow(first, cx));

        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut history = History::default();
        if let Some(first) = first {
            history.visit(first);
        }
        let subscriptions = [
            cx.subscribe_in(&gallery, window, |this, _, CardOpened(page), window, cx| {
                this.open_page(PageLink::page(*page), window, cx);
            }),
            cx.subscribe_in(&sidebar, window, |this, _, event, window, cx| {
                let FavoriteOpened(page) = event;
                this.open_page(PageLink::page(*page), window, cx);
            }),
            cx.subscribe_in(&sidebar, window, |this, _, _: &NoteWanted, window, cx| {
                this.new_note(window, cx);
            }),
            cx.subscribe_in(&graph, window, Self::graph_event),
            cx.subscribe_in(&local_graph, window, Self::graph_event),
            cx.subscribe_in(&calendar, window, |this, _, event, window, cx| {
                let CalendarViewEvent::OpenNote(page) = event;
                this.open_page(PageLink::page(*page), window, cx);
            }),
            cx.observe(&library, Self::library_changed),
            show_problems(&library, window, cx),
            cx.subscribe_in(
                &sidebar,
                window,
                |this, _, PlaceChanged(place), window, cx| {
                    this.note_covers_gallery = false;
                    this.attachments = None;
                    match place {
                        Place::Notes(source) => this.show(source, cx),
                        Place::Graph => {
                            // Links that were just typed belong in it too.
                            this.note.update(cx, |note, cx| note.save(cx));
                            this.graph.focus_handle(cx).focus(window, cx);
                        }
                        Place::Calendar => {
                            this.note.update(cx, |note, cx| note.save(cx));
                            this.calendar.focus_handle(cx).focus(window, cx);
                        }
                    }
                    cx.notify();
                },
            ),
            cx.subscribe_in(&list, window, Self::list_event),
            cx.observe_window_appearance(window, |this, _, cx| {
                let folder = this.library.read(cx).data_folder();
                theme::apply(&this.applied, &folder, cx);
            }),
            // Without a focused element, shortcuts would not reach this window.
            cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx)),
        ];

        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            // An error here means that the notes are already closed, and so saved.
            this.update(cx, |this, cx| this.save_all(cx)).ok();
            true
        });

        Self {
            library,
            sidebar,
            list,
            note,
            tabs: vec![tab],
            tab: 0,
            closed_tabs: Vec::new(),
            gallery,
            graph,
            calendar,
            local_graph,
            note_covers_gallery: false,
            attachments: None,
            history,
            search: None,
            sidebar_columns: cx.new(|_| ResizableState::default()),
            note_columns: cx.new(|_| ResizableState::default()),
            graph_columns: cx.new(|_| ResizableState::default()),
            applied: settings,
            focus,
            cards_focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn library_changed(&mut self, library: Entity<Library>, cx: &mut Context<Self>) {
        let settings = library.read(cx).settings().clone();
        if settings == self.applied {
            return;
        }
        if theme::changes(&settings, &self.applied) {
            let folder = library.read(cx).data_folder();
            theme::apply(&settings, &folder, cx);
        }
        if settings.zoom != self.applied.zoom {
            self.list.read(cx).zoom_changed(cx);
        }
        self.applied = settings;
        cx.notify();
    }

    fn list_event(
        &mut self,
        _: &Entity<NotesList>,
        event: &NotesListEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NotesListEvent::Selected(page) => {
                // Another note may have been selected since.
                if *page != self.list.read(cx).selected() {
                    return;
                }
                if let Some(page) = page {
                    self.history.visit(*page);
                }
                self.note.update(cx, |note, cx| {
                    note.open(*page, FocusOnOpen::Unchanged, window, cx);
                });
                cx.notify();
            }
            NotesListEvent::Enter => self.focus_content(window, cx),
            NotesListEvent::NewNote => self.new_note(window, cx),
            NotesListEvent::OpenInTab(page) => self.add_tab(PageLink::page(*page), window, cx),
            NotesListEvent::Duplicate(page) => {
                self.note.update(cx, |note, cx| note.save(cx));
                let copy = self
                    .library
                    .update(cx, |library, cx| library.duplicate_note(*page, cx));
                if copy.is_some() {
                    self.list.update(cx, |list, cx| list.select(copy, cx));
                }
            }
        }
    }

    fn graph_event(
        &mut self,
        _: &Entity<GraphPanel>,
        event: &GraphPanelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            GraphPanelEvent::OpenPage(page) => {
                self.open_page(PageLink::page(*page), window, cx);
            }
            GraphPanelEvent::OpenTag(tag) => self.open_tag(tag, cx),
        }
    }

    /// Shows the notes of a place in the list and the gallery.
    fn show(&self, source: &Source, cx: &mut Context<Self>) {
        self.list
            .update(cx, |list, cx| list.show(source.clone(), cx));
        self.gallery
            .update(cx, |gallery, cx| gallery.show(source.clone(), cx));
    }

    fn go_to_place(&self, source: &Source, cx: &mut Context<Self>) {
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.open(Place::Notes(source.clone()), cx);
        });
        self.show(source, cx);
    }

    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = match self.sidebar.read(cx).place() {
            // New notes don't show up in these places.
            Place::Notes(Source::RecentlyDeleted | Source::Archive)
            | Place::Graph
            | Place::Calendar => Source::AllNotes,
            Place::Notes(source) => source.clone(),
        };
        let page = self
            .library
            .update(cx, |library, cx| library.create_note(&source, cx));
        let library = self.library.read(cx);
        // A smart folder can ask for more than a new note has.
        let is_there = library
            .note(page)
            .is_some_and(|note| library.contains(&source, note));
        let source = if is_there { source } else { Source::AllNotes };
        self.go_to_place(&source, cx);
        self.open_page(PageLink::page(page), window, cx);
    }

    fn use_template(&mut self, template: PageId, window: &mut Window, cx: &mut Context<Self>) {
        // It may be open and not saved yet.
        self.note.update(cx, |note, cx| note.save(cx));
        let source = match self.sidebar.read(cx).place() {
            Place::Notes(
                Source::RecentlyDeleted | Source::Archive | Source::Templates | Source::Tags(_),
            )
            | Place::Graph
            | Place::Calendar => Source::AllNotes,
            Place::Notes(source) => source.clone(),
        };
        let page = self.library.update(cx, |library, cx| {
            library.create_from_template(template, &source, cx)
        });
        if let Some(page) = page {
            self.go_to_place(&source, cx);
            self.open_page(PageLink::page(page), window, cx);
        }
    }

    /// Opens a page, wherever it is, without leaving the current list.
    fn open_page(&mut self, link: PageLink, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let Some(note) = library.note(link.page) else {
            window.push_notification(
                Notification::warning("This page was deleted for good.").id::<PageLink>(),
                cx,
            );
            return;
        };
        let focus = focus_for(link, note.title.is_empty());
        if self.sidebar.read(cx).place().source().is_none() {
            self.go_to_place(&Source::AllNotes, cx);
        }
        self.note_covers_gallery = true;
        self.attachments = None;
        self.history.visit(link.page);
        self.note.update(cx, |note, cx| {
            note.open(Some(link.page), focus, window, cx);
        });
        self.list
            .update(cx, |list, cx| list.select(Some(link.page), cx));
        cx.notify();
    }

    fn open_tag(&self, tag: &Tag, cx: &mut Context<Self>) {
        let filter = TagFilter {
            with: vec![tag.clone()],
            ..TagFilter::default()
        };
        self.go_to_place(&Source::Tags(filter), cx);
    }

    fn go(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let page = self
            .history
            .go(forward, |page| library.note(page).is_some());
        if let Some(page) = page {
            self.open_page(PageLink::page(page), window, cx);
        }
    }

    fn go_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.note.read(cx).page();
        let parent = page.and_then(|page| self.library.read(cx).note(page)?.parent);
        if let Some(parent) = parent {
            self.open_page(PageLink::page(parent), window, cx);
        }
    }

    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What is being typed can be found too.
        self.note.update(cx, |note, cx| note.save(cx));
        let before = window.focused(cx);
        let search = cx.new(|cx| SearchBox::new(self.library.clone(), window, cx));
        let subscription = cx.subscribe_in(&search, window, move |this, _, event, window, cx| {
            this.search = None;
            if let Some(before) = &before {
                window.focus(before, cx);
            }
            if let SearchBoxEvent::Opened(page) = event {
                this.open_page(PageLink::page(*page), window, cx);
            }
            cx.notify();
        });
        self.search = Some((search, subscription));
        cx.notify();
    }

    fn exists(&self, page: PageId, cx: &Context<Self>) -> bool {
        self.library.read(cx).note(page).is_some()
    }

    fn change_settings(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.library
            .update(cx, |library, cx| library.update_settings(cx, change));
    }

    fn cards(&self, cards: impl IntoElement) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.cards_focus)
            .child(cards)
    }

    fn toggle_sidebar(&self, cx: &mut Context<Self>) {
        self.change_settings(cx, |settings| {
            settings.sidebar_open = !settings.sidebar_open;
        });
    }

    fn toggle_view(&mut self, cx: &mut Context<Self>) {
        if self.applied.notes_view == NotesView::Gallery && self.note_covers_gallery {
            self.note.update(cx, |note, cx| note.save(cx));
        } else {
            self.change_settings(cx, |settings| {
                settings.notes_view = settings.notes_view.other();
            });
        }
        self.note_covers_gallery = false;
        cx.notify();
    }

    /// Shows or hides everything that is attached to the notes of this place.
    fn toggle_attachments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.attachments.take().is_none() {
            // What was just added belongs in it too.
            self.note.update(cx, |note, cx| note.save(cx));
            let source = match self.sidebar.read(cx).place() {
                Place::Notes(source) => source.clone(),
                Place::Graph | Place::Calendar => {
                    self.go_to_place(&Source::AllNotes, cx);
                    Source::AllNotes
                }
            };
            let library = self.library.clone();
            let view = cx.new(|cx| Attachments::new(library, source, cx));
            let subscription = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
                this.attachments = None;
                if let AttachmentsEvent::Show(link) = event {
                    this.open_page(*link, window, cx);
                }
                cx.notify();
            });
            self.attachments = Some((view, subscription));
        }
        cx.notify();
    }

    fn toggle_local_graph(&self, cx: &mut Context<Self>) {
        self.change_settings(cx, |settings| {
            settings.local_graph_open = !settings.local_graph_open;
        });
    }

    fn toggle_theme(&self, cx: &mut Context<Self>) {
        let next = if cx.theme().mode.is_dark() {
            ThemeChoice::Light
        } else {
            ThemeChoice::Dark
        };
        self.change_settings(cx, |settings| settings.theme = next);
    }

    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Stops a click on a button from also dragging the window.
        let buttons = || h_flex().occlude();
        let button = |id, icon, tooltip: SharedString| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(icon))
                .tooltip(tooltip)
        };
        let can_go = |forward| self.history.can_go(forward, |page| self.exists(page, cx));
        theme::title_bar(cx).child(
            h_flex()
                .flex_1()
                .min_w_0()
                .justify_between()
                .pr_2()
                .child(
                    buttons()
                        .child(
                            button(
                                "toggle-sidebar",
                                IconName::PanelLeft,
                                shortcuts::tip("Show or hide the sidebar", "Ctrl+\\", cx),
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
                        )
                        .child(
                            button(
                                "back",
                                IconName::ChevronLeft,
                                shortcuts::tip("Back", "Ctrl+[", cx),
                            )
                            .disabled(!can_go(false))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.go(false, window, cx)),
                            ),
                        )
                        .child(
                            button(
                                "forward",
                                IconName::ChevronRight,
                                shortcuts::tip("Forward", "Ctrl+]", cx),
                            )
                            .disabled(!can_go(true))
                            .on_click(cx.listener(|this, _, window, cx| this.go(true, window, cx))),
                        ),
                )
                .children(self.tab_bar(cx))
                .child(buttons().children(self.toolbar(cx))),
        )
    }

    /// The buttons that the user wants at the right of the title bar.
    fn toolbar(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let button = |id, icon, tooltip: SharedString| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(icon))
                .tooltip(tooltip)
        };
        let wanted = ToolbarButton::ALL.into_iter();
        let wanted = wanted.filter(|one| self.applied.toolbar.contains(one));
        let buttons = wanted.filter_map(|wanted| {
            let button = match wanted {
                ToolbarButton::NotesView => {
                    // Over the gallery, an open note needs a way back.
                    let (icon, tooltip) = match self.applied.notes_view {
                        NotesView::Gallery if self.note_covers_gallery => {
                            (IconName::LayoutGrid, "Back to the gallery")
                        }
                        NotesView::Gallery => (IconName::List, "Show as a list"),
                        NotesView::List => (IconName::LayoutGrid, "Show as a gallery"),
                    };
                    button("notes-view", icon, tooltip.into())
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_view(cx)))
                }
                ToolbarButton::Attachments => {
                    let tip = shortcuts::tip("Show or hide attachments", "Ctrl+Shift+A", cx);
                    button("attachments", IconName::Paperclip, tip).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.toggle_attachments(window, cx);
                        },
                    ))
                }
                ToolbarButton::LocalGraph => {
                    let text = "Show or hide the graph around this note";
                    let tip = shortcuts::tip(text, "Ctrl+Shift+G", cx);
                    button("local-graph", IconName::Waypoints, tip)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_local_graph(cx)))
                }
                ToolbarButton::Theme => {
                    let icon = if cx.theme().mode.is_dark() {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    };
                    button(
                        "theme",
                        icon,
                        shortcuts::tip("Light or dark", "Ctrl+Shift+L", cx),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx)))
                }
                ToolbarButton::Print => button("print", IconName::Printer, "Print".into())
                    .on_click(cx.listener(|this, _, _, cx| this.print(cx))),
                ToolbarButton::NewTab => {
                    let tip = shortcuts::tip("New tab", "Ctrl+T", cx);
                    button("new-tab", IconName::Plus, tip)
                        .on_click(cx.listener(|this, _, window, cx| this.open_new_tab(window, cx)))
                }
                ToolbarButton::Search => {
                    let tip = shortcuts::tip("Search", "Ctrl+P", cx);
                    button("search", IconName::Search, tip)
                        .on_click(cx.listener(|this, _, window, cx| this.open_search(window, cx)))
                }
                ToolbarButton::NewNote => {
                    let tip = shortcuts::tip("New note", "Ctrl+N", cx);
                    button("new-note", IconName::SquarePen, tip)
                        .on_click(cx.listener(|this, _, window, cx| this.new_note(window, cx)))
                }
                ToolbarButton::Templates => {
                    return self.templates_button(cx).map(IntoElement::into_any_element);
                }
            };
            let name = format!("toolbar-{wanted:?}");
            Some(button.debug_selector(|| name).into_any_element())
        });
        buttons.collect()
    }

    fn print(&self, cx: &mut Context<Self>) {
        let page = self.note.read(cx).page();
        // Nothing can be read in a locked note, so there is nothing to print.
        let page = page.filter(|page| !self.library.read(cx).is_sealed(*page));
        if let Some(page) = page {
            transfer_view::print(&self.library, page, cx);
        }
    }

    /// Makes notes from templates, if there are any.
    fn templates_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let library = self.library.read(cx);
        let templates: Vec<_> = library
            .note_templates()
            .into_iter()
            .map(|note| (note.id, SharedString::from(note.display_title().to_owned())))
            .collect();
        if templates.is_empty() {
            return None;
        }
        let this = cx.weak_entity();
        let menu = Button::new("new-from-template")
            .ghost()
            .small()
            .icon(IconName::ChevronDown)
            .tooltip("New note from a template")
            .debug_selector(|| "new-from-template".into())
            .dropdown_menu(move |menu, _, _| {
                let menu = menu.label("New note from");
                let templates = templates.iter().cloned();
                templates
                    .fold(menu, |menu, (page, name)| {
                        menu.item(
                            PopupMenuItem::new(name)
                                .on_click(act(&this, move |this, window, cx| {
                                    this.use_template(page, window, cx)
                                })),
                        )
                    })
                    .scrollable(true)
            });
        Some(menu)
    }

    fn notes_area(&self, cx: &mut Context<Self>) -> impl IntoElement {
        theme::columns("note-columns", cx)
            .with_state(&self.note_columns)
            .child(
                resizable_panel()
                    .size(px(self.applied.list_width))
                    .size_range(px(200.)..px(480.))
                    .fixed()
                    .child(theme::pane(self.list.clone(), cx)),
            )
            .child(
                resizable_panel()
                    .size_range(px(280.)..gpui::Pixels::MAX)
                    .child(self.note_with_graph(cx)),
            )
            .on_resize(Self::remember_width(cx, 0, |settings, width| {
                settings.list_width = width;
            }))
    }

    /// The open note, with the graph around it if that is wanted.
    fn note_with_graph(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.applied.local_graph_open {
            return theme::pane(self.note.clone(), cx).into_any_element();
        }
        theme::columns("graph-columns", cx)
            .with_state(&self.graph_columns)
            .child(
                resizable_panel()
                    .size_range(px(240.)..gpui::Pixels::MAX)
                    .child(theme::pane(self.note.clone(), cx)),
            )
            .child(
                resizable_panel()
                    .size(px(self.applied.local_graph_width))
                    .size_range(px(200.)..px(800.))
                    .fixed()
                    .child(theme::pane(self.local_graph.clone(), cx)),
            )
            .on_resize(Self::remember_width(cx, 1, |settings, width| {
                settings.local_graph_width = width;
            }))
            .into_any_element()
    }

    /// Saves the width of a column after it is dragged.
    fn remember_width(
        cx: &Context<Self>,
        column: usize,
        store: fn(&mut Settings, f32),
    ) -> impl Fn(&Entity<ResizableState>, &mut Window, &mut App) + 'static {
        let library = cx.weak_entity();
        move |columns, _, cx| {
            let Some(width) = columns.read(cx).sizes().get(column).copied() else {
                return;
            };
            library
                .update(cx, |this, cx| {
                    this.change_settings(cx, |settings| store(settings, f32::from(width)));
                })
                // An error here only means the window is closing.
                .ok();
        }
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hides_note = match self.sidebar.read(cx).place() {
            Place::Notes(_) => {
                self.attachments.is_some()
                    || (self.applied.notes_view == NotesView::Gallery && !self.note_covers_gallery)
            }
            Place::Graph | Place::Calendar => true,
        };
        let covered = hides_note || self.search.is_some() || window.has_active_dialog(cx);
        self.note
            .update(cx, |note, cx| note.set_covered(covered, cx));
        let content = match self.sidebar.read(cx).place() {
            Place::Notes(_) if let Some((attachments, _)) = &self.attachments => {
                theme::pane(self.cards(attachments.clone()), cx).into_any_element()
            }
            Place::Notes(_) => match self.applied.notes_view {
                NotesView::List => self.notes_area(cx).into_any_element(),
                NotesView::Gallery if self.note_covers_gallery => self.note_with_graph(cx),
                NotesView::Gallery => {
                    theme::pane(self.cards(self.gallery.clone()), cx).into_any_element()
                }
            },
            Place::Graph => theme::pane(self.graph.clone(), cx).into_any_element(),
            Place::Calendar => theme::pane(self.calendar.clone(), cx).into_any_element(),
        };
        let search = self.search.as_ref().map(|(search, _)| {
            h_flex()
                .id("search-background")
                .absolute()
                .inset_0()
                .occlude()
                .items_start()
                .justify_center()
                .px_4()
                .pt(rems(5.))
                .bg(gpui::black().opacity(0.25))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.search = None;
                        this.focus.focus(window, cx);
                        cx.notify();
                    }),
                )
                // A click inside the box must not close it.
                .child(
                    div()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(search.clone()),
                )
        });
        let columns = theme::columns("sidebar-columns", cx)
            .with_state(&self.sidebar_columns)
            .child(
                resizable_panel()
                    .size(px(self.applied.sidebar_width))
                    .size_range(px(160.)..px(400.))
                    .fixed()
                    .visible(self.applied.sidebar_open)
                    .child(theme::pane(self.sidebar.clone(), cx)),
            )
            .child(resizable_panel().child(content))
            .on_resize(Self::remember_width(cx, 0, |settings, width| {
                settings.sidebar_width = width;
            }));

        watch_use(v_flex(), &self.library)
            .size_full()
            .key_context(actions::MAIN_WINDOW)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &NewNote, window, cx| this.new_note(window, cx)))
            .on_action(cx.listener(|this, _: &OpenTab, window, cx| this.open_new_tab(window, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.close_tab(this.tab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ReopenTab, window, cx| this.reopen_tab(window, cx)))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.step_tab(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.step_tab(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextPane, window, cx| {
                this.step_pane(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousPane, window, cx| {
                this.step_pane(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                settings_view::open(&this.library, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &ToggleTheme, _, cx| this.toggle_theme(cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                this.change_settings(cx, Settings::zoom_in);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                this.change_settings(cx, Settings::zoom_out);
            }))
            .on_action(cx.listener(|this, _: &ResetZoom, _, cx| {
                this.change_settings(cx, Settings::reset_zoom);
            }))
            .on_action(cx.listener(|this, _: &OpenPageOptions, window, cx| {
                this.note
                    .update(cx, |note, cx| note.open_page_options(window, cx));
            }))
            .on_action(cx.listener(|this, _: &FindInPage, window, cx| {
                this.note
                    .update(cx, |note, cx| note.find_in_page(window, cx));
            }))
            .on_action(cx.listener(|this, _: &CopyPageLink, _, cx| {
                this.note.update(cx, |note, cx| note.copy_link(cx));
            }))
            .on_action(cx.listener(|this, _: &OpenGraph, _, cx| {
                this.sidebar
                    .update(cx, |sidebar, cx| sidebar.open(Place::Graph, cx));
            }))
            .on_action(cx.listener(|this, _: &OpenCalendar, _, cx| {
                this.sidebar
                    .update(cx, |sidebar, cx| sidebar.open(Place::Calendar, cx));
            }))
            .on_action(cx.listener(|this, _: &ToggleLocalGraph, _, cx| {
                this.toggle_local_graph(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleAttachments, window, cx| {
                this.toggle_attachments(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSearch, window, cx| {
                this.open_search(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewWindow, _, cx| {
                this.note.update(cx, |note, cx| note.save(cx));
                open_another_window(this.library.clone(), cx);
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go(false, window, cx)))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| this.go(true, window, cx)))
            .on_action(cx.listener(|this, _: &GoUp, window, cx| this.go_up(window, cx)))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.go(false, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, window, cx| this.go(true, window, cx)),
            )
            .relative()
            .text_color(cx.theme().foreground)
            .child(theme::window_surface(cx))
            .child(self.title_bar(cx))
            .child(theme::around_panes(div().flex_1().min_h_0(), cx).child(columns))
            .children(search)
    }
}

/// Opens the main window. Dropping the task before it finishes cancels the request.
pub fn open_main_window(library: Library, cx: &mut App) -> Task<Result<WindowHandle<Root>>> {
    let library = cx.new(|_| library);
    desktop::keep(&library, cx);
    shortcuts::follow(&library, cx);
    open_window(library, cx)
}

/// Opens one more main window on the same notes.
pub(crate) fn open_another_window(library: Entity<Library>, cx: &mut App) {
    let window = open_window(library, cx);
    cx.spawn(async move |_| {
        if let Err(error) = window.await {
            tracing::error!("could not open another window: {error:#}");
        }
    })
    .detach();
}

fn open_window(library: Entity<Library>, cx: &mut App) -> Task<Result<WindowHandle<Root>>> {
    let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(720.), px(480.))),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            ..TitleBar::title_bar_options()
        }),
        ..TitleBar::window_options()
    };
    cx.open_window(options, |window, cx| {
        window.set_window_title(TITLE);
        let view = cx.new(|cx| MainWindow::new(library, window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use gpui::{TestAppContext, VisualTestContext};
    use tars_core::{
        Block, BlockKind, Cover, CoverPicture, Level, Media, NoteSummary, PageFont, PageIcon,
        SyncId, SyncRole, TextKind, plain_text, text_for_other_apps,
    };
    use tars_editor::NewFile;
    use tars_store::{LibraryData, Store};

    use super::*;
    use crate::{page_head::PickerKind, settings::NewNoteStyle};

    /// A window on a database in a temporary folder.
    pub(crate) struct Harness {
        pub(crate) store: Store,
        folder: tempfile::TempDir,
        view: Entity<MainWindow>,
        pub(crate) cx: VisualTestContext,
    }

    impl Harness {
        pub(crate) async fn new(cx: &mut TestAppContext) -> Self {
            Self::open(tempfile::tempdir().unwrap(), cx).await
        }

        async fn open(folder: tempfile::TempDir, cx: &mut TestAppContext) -> Self {
            // The database runs on a real thread.
            cx.executor().allow_parking();
            let store = Store::open(folder.path().to_owned()).unwrap();
            let library = Library::load(store.clone()).unwrap();
            let window = cx
                .update(|cx| {
                    crate::init(cx);
                    open_main_window(library, cx)
                })
                .await
                .unwrap();
            let view = window
                .read_with(cx, |root, _| {
                    root.view().clone().downcast::<MainWindow>().unwrap()
                })
                .unwrap();
            let mut harness = Self {
                store,
                folder,
                view,
                cx: VisualTestContext::from_window(window.into(), cx),
            };
            harness.settle();
            harness
        }

        /// Opens another window on the same folder, like a restart.
        pub(crate) async fn reopen(self, cx: &mut TestAppContext) -> Self {
            Self::open(self.folder, cx).await
        }

        /// Runs the window and the database until neither has work left.
        pub(crate) fn settle(&mut self) {
            for _ in 0..3 {
                self.cx.run_until_parked();
                self.store.finish().unwrap();
            }
            self.cx.run_until_parked();
        }

        /// Buttons only do something when the key is let go.
        pub(crate) fn press_enter(&mut self) {
            self.keys("enter");
            let keystroke = gpui::Keystroke::parse("enter").unwrap();
            self.cx.simulate_event(gpui::KeyUpEvent { keystroke });
            self.settle();
        }

        pub(crate) fn keys(&mut self, keys: &str) {
            self.cx.simulate_keystrokes(keys);
            self.settle();
        }

        pub(crate) fn write_note(&mut self, title: &str, body: &str) {
            self.keys("ctrl-n");
            self.cx.simulate_input(title);
            self.keys("enter");
            self.cx.simulate_input(body);
            self.settle();
        }

        /// What a task gives, once the window and the database are done with it.
        pub(crate) fn wait_for<T: 'static>(&mut self, task: Task<T>) -> T {
            let result = std::rc::Rc::new(std::cell::RefCell::new(None));
            let slot = result.clone();
            self.cx
                .foreground_executor()
                .spawn(async move { *slot.borrow_mut() = Some(task.await) })
                .detach();
            for _ in 0..10 {
                self.settle();
            }
            let result = result.borrow_mut().take();
            result.expect("the task did not end")
        }

        pub(crate) fn wait_for_autosave(&mut self) {
            self.cx
                .executor()
                .advance_clock(std::time::Duration::from_secs(1));
            self.settle();
        }

        pub(crate) fn saved(&self) -> LibraryData {
            self.store
                .run_blocking(|database| database.library())
                .unwrap()
        }

        pub(crate) fn saved_note(&self, title: &str) -> NoteSummary {
            let notes = self.saved().notes;
            notes.into_iter().find(|note| note.title == title).unwrap()
        }

        fn saved_text(&self, title: &str) -> String {
            let id = self.saved_note(title).id;
            let blocks = self
                .store
                .run_blocking(move |database| database.blocks(id))
                .unwrap();
            plain_text(&blocks)
        }

        pub(crate) fn library(&self) -> Entity<Library> {
            self.view
                .read_with(&self.cx, |view, _| view.library.clone())
        }

        pub(crate) fn note(&self) -> Entity<NotePane> {
            self.view.read_with(&self.cx, |view, _| view.note.clone())
        }

        pub(crate) fn calendar(&self) -> Entity<CalendarView> {
            self.view
                .read_with(&self.cx, |view, _| view.calendar.clone())
        }

        /// What the open note shows now.
        pub(crate) fn blocks(&self) -> Vec<tars_core::Block> {
            self.view.read_with(&self.cx, |view, cx| {
                view.note.read(cx).editor().read(cx).blocks().to_vec()
            })
        }

        pub(crate) fn update_library<R>(
            &mut self,
            change: impl FnOnce(&mut Library, &mut Context<Library>) -> R,
        ) -> R {
            let library = self
                .view
                .read_with(&self.cx, |view, _| view.library.clone());
            let result = library.update(&mut self.cx, change);
            self.settle();
            result
        }

        /// The titles in the tabs, with a star at the open one.
        pub(crate) fn tabs(&self) -> Vec<String> {
            self.view.read_with(&self.cx, |view, cx| {
                let title = |page: Option<PageId>| view.library.read(cx).title(page?);
                let titles = view.tabs.iter().enumerate().map(|(index, tab)| {
                    let title = title(tab.note.read(cx).page()).unwrap_or_default();
                    let star = if index == view.tab { "*" } else { "" };
                    format!("{star}{title}")
                });
                titles.collect()
            })
        }

        pub(crate) fn selected_title(&self) -> Option<String> {
            self.view.read_with(&self.cx, |view, cx| {
                let id = view.list.read(cx).selected()?;
                Some(view.library.read(cx).note(id)?.title.clone())
            })
        }

        pub(crate) fn open_note(&mut self, title: &str) {
            let page = self.saved_note(title).id;
            let view = self.view.clone();
            self.cx.update(|window, cx| {
                view.update(cx, |view, cx| {
                    view.open_page(PageLink::page(page), window, cx);
                });
            });
            self.settle();
        }

        /// Clicks what has this debug selector.
        pub(crate) fn click(&mut self, name: &'static str) {
            let place = self
                .cx
                .debug_bounds(name)
                .unwrap_or_else(|| panic!("{name} is not on the screen"))
                .center();
            self.cx
                .simulate_mouse_move(place, None, gpui::Modifiers::default());
            self.settle();
            self.cx.simulate_click(place, gpui::Modifiers::default());
            self.settle();
        }

        pub(crate) fn is_shown(&mut self, name: &'static str) -> bool {
            self.cx.debug_bounds(name).is_some()
        }

        /// Puts the cursor into the text of the open note.
        pub(crate) fn focus_text(&mut self) {
            let editor = self
                .view
                .read_with(&self.cx, |view, cx| view.note.read(cx).editor().clone());
            self.cx.update(|window, cx| {
                editor.update(cx, |editor, cx| editor.focus(window, cx));
            });
            self.settle();
        }

        /// The titles of the pages that link to a page.
        fn backlinks(&self, title: &str) -> Vec<String> {
            let page = self.saved_note(title).id;
            self.view.read_with(&self.cx, |view, cx| {
                let notes = view.library.read(cx).backlinks(page);
                notes.into_iter().map(|note| note.title.clone()).collect()
            })
        }

        pub(crate) fn found(&self) -> Vec<String> {
            self.view.read_with(&self.cx, |view, cx| {
                let (search, _) = view.search.as_ref().unwrap();
                search.read(cx).titles(cx)
            })
        }

        pub(crate) fn show(&mut self, source: Source) {
            let sidebar = self
                .view
                .read_with(&self.cx, |view, _| view.sidebar.clone());
            sidebar.update(&mut self.cx, |sidebar, cx| {
                sidebar.open(Place::Notes(source), cx);
            });
            self.settle();
        }
    }

    #[gpui::test]
    async fn window_opens_with_its_title(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        assert_eq!(window.cx.window_title().as_deref(), Some(TITLE));
    }

    #[gpui::test]
    async fn typed_text_saves_itself_and_opens_again(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Shopping", "milk");
        window.keys("enter");
        window.cx.simulate_input("eggs");
        window.wait_for_autosave();
        assert_eq!(window.saved_text("Shopping"), "milk\neggs");
        assert_eq!(window.saved_note("Shopping").preview, "milk");

        // A second window on the same folder stands in for a restart.
        let Harness { folder, .. } = window;
        let window = Harness::open(folder, cx).await;
        assert_eq!(window.selected_title().as_deref(), Some("Shopping"));
        let text = window
            .view
            .read_with(&window.cx, |view, cx| view.note.read(cx).text(cx));
        assert_eq!(text, "milk\neggs");
    }

    #[gpui::test]
    async fn formatting_is_saved_and_opens_again(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "one two");
        window.keys("ctrl-shift-left ctrl-b shift-left ctrl-k");
        window.cx.simulate_input("example.com");
        window.keys("enter");
        window.wait_for_autosave();
        let before = window.blocks();
        let text = before[0].text().unwrap();
        assert_eq!(text.runs().count(), 3);
        let (_, link) = text.link_at(4).unwrap();
        assert_eq!(&*link, "https://example.com");

        let Harness { folder, .. } = window;
        let window = Harness::open(folder, cx).await;
        assert_eq!(window.blocks(), before);
    }

    #[gpui::test]
    async fn blocks_and_folding_are_saved_without_a_new_date(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "# Goals");
        window.keys("enter");
        window.cx.simulate_input("> more");
        window.keys("enter");
        window.cx.simulate_input("inside");
        window.wait_for_autosave();
        let edited = window.saved_note("Plan").edited_at;
        window.keys("ctrl-alt-t");
        window.wait_for_autosave();
        assert_eq!(window.saved_note("Plan").edited_at, edited);
        let before = window.blocks();
        let kinds: Vec<_> = before.iter().map(|block| block.text_kind()).collect();
        assert_eq!(
            kinds,
            [
                Some(&TextKind::Heading(Level::One)),
                Some(&TextKind::Toggle { open: false }),
                Some(&TextKind::Paragraph),
            ]
        );
        assert_eq!(before[2].depth, 1);

        let Harness { folder, .. } = window;
        let window = Harness::open(folder, cx).await;
        assert_eq!(window.blocks(), before);
    }

    #[gpui::test]
    async fn new_notes_start_with_the_chosen_style(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.update_library(|library, cx| {
            library.update_settings(cx, |settings| {
                settings.new_note_style = NewNoteStyle::ToDoList;
                settings.sort_checked = true;
            });
        });
        window.write_note("Tasks", "one");
        window.keys("enter");
        window.cx.simulate_input("two");
        window.keys("up ctrl-enter");
        assert_eq!(
            text_for_other_apps(&window.blocks()),
            "- [ ] two\n- [x] one"
        );
    }

    #[gpui::test]
    async fn page_options_work_with_the_keyboard_and_are_saved(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "two words");
        // The first item is the default font, so the second is Serif.
        window.keys("ctrl-shift-o down down enter");
        // Below full width are outline, lock, favourite, copy link, new window,
        // history, password, archive, template, export and print.
        window.keys("ctrl-shift-o up up up up up up up up up up up up enter");
        let look = window.saved_note("Plan").look;
        assert_eq!(look.font, PageFont::Serif);
        assert!(look.full_width && !look.small_text);
        // The cursor is back in the note.
        window.cx.simulate_input("!");
        assert_eq!(plain_text(&window.blocks()), "two words!");
    }

    #[gpui::test]
    async fn a_refused_link_keeps_the_box_open(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "word");
        window.keys("ctrl-a ctrl-k");
        window.cx.simulate_input("file:///C:/x.exe");
        window.keys("enter");
        assert_eq!(window.blocks()[0].text().unwrap().link_at(0), None);
        // Still typing in the box, not in the note.
        window.cx.simulate_input("zzz");
        assert_eq!(plain_text(&window.blocks()), "word");
        window.keys("escape");
        window.cx.simulate_input("new");
        assert_eq!(plain_text(&window.blocks()), "new");
    }

    #[gpui::test]
    async fn undo_still_works_after_visiting_another_note(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("One", "first");
        window.write_note("Two", "second");
        let first = window.saved_note("One").id;
        let list = window
            .view
            .read_with(&window.cx, |view, _| view.list.clone());
        list.update(&mut window.cx, |list, cx| list.select(Some(first), cx));
        window.settle();
        assert_eq!(plain_text(&window.blocks()), "first");
        let editor = window
            .view
            .read_with(&window.cx, |view, cx| view.note.read(cx).editor().clone());
        window.cx.update(|window, cx| {
            editor.update(cx, |editor, cx| editor.focus(window, cx));
        });
        window.keys("ctrl-z");
        assert_eq!(plain_text(&window.blocks()), "");
        window.keys("ctrl-y");
        window.wait_for_autosave();
        assert_eq!(window.saved_text("One"), "first");
        assert_eq!(window.saved_text("Two"), "second");
    }

    #[gpui::test]
    async fn up_from_the_first_line_goes_to_the_title(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "text");
        window.keys("up end");
        window.cx.simulate_input("s");
        window.wait_for_autosave();
        assert_eq!(window.saved_text("Plans"), "text");
    }

    #[gpui::test]
    async fn a_deleted_note_cannot_be_edited(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Gone", "text");
        window.wait_for_autosave();
        let id = window.saved_note("Gone").id;
        window.update_library(|library, cx| library.trash_note(id, cx));
        window.show(Source::RecentlyDeleted);
        let editor = window
            .view
            .read_with(&window.cx, |view, cx| view.note.read(cx).editor().clone());
        window.cx.update(|window, cx| {
            editor.update(cx, |editor, cx| editor.focus(window, cx));
        });
        window.cx.simulate_input("x");
        assert_eq!(plain_text(&window.blocks()), "text");
        window.update_library(|library, cx| library.restore_note(id, cx));
        window.show(Source::AllNotes);
        window.cx.update(|window, cx| {
            editor.update(cx, |editor, cx| editor.focus(window, cx));
        });
        window.cx.simulate_input("x");
        assert_eq!(plain_text(&window.blocks()), "xtext");
    }

    #[gpui::test]
    async fn switching_notes_saves_without_waiting(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("One", "first");
        window.write_note("Two", "second");
        assert_eq!(window.saved_text("One"), "first");
    }

    #[gpui::test]
    async fn opening_a_note_does_not_change_its_date(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("One", "first");
        window.write_note("Two", "second");
        window.wait_for_autosave();
        let before = window.saved_note("One").edited_at;
        let id = window.saved_note("One").id;
        let list = window
            .view
            .read_with(&window.cx, |view, _| view.list.clone());
        list.update(&mut window.cx, |list, cx| list.select(Some(id), cx));
        window.settle();
        window.wait_for_autosave();
        assert_eq!(window.selected_title().as_deref(), Some("One"));
        assert_eq!(window.saved_note("One").edited_at, before);
    }

    #[gpui::test]
    async fn deleting_and_restoring_a_note(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Keep", "a");
        window.write_note("Drop", "b");
        window.wait_for_autosave();
        let id = window.saved_note("Drop").id;

        window.update_library(|library, cx| library.trash_note(id, cx));
        assert_eq!(window.selected_title().as_deref(), Some("Keep"));
        assert!(window.saved_note("Drop").deleted_at.is_some());

        window.show(Source::RecentlyDeleted);
        assert_eq!(window.selected_title().as_deref(), Some("Drop"));
        window.update_library(|library, cx| library.restore_note(id, cx));
        assert_eq!(window.selected_title(), None);
        assert_eq!(window.saved_note("Drop").deleted_at, None);
    }

    #[gpui::test]
    async fn a_late_save_does_not_bring_back_a_deleted_note(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Gone", "text");
        window.wait_for_autosave();
        let id = window.saved_note("Gone").id;
        window.cx.simulate_input("more");
        window.update_library(|library, cx| library.delete_note_forever(id, cx));
        window.wait_for_autosave();
        assert!(window.saved().notes.is_empty());
    }

    #[gpui::test]
    async fn duplicating_copies_text_that_is_not_saved_yet(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "step");
        let list = window
            .view
            .read_with(&window.cx, |view, _| view.list.clone());
        list.update(&mut window.cx, |list, cx| {
            let id = list.selected().unwrap();
            cx.emit(NotesListEvent::Duplicate(id));
        });
        window.settle();
        assert_eq!(window.saved_text("Plan copy"), "step");
        assert_eq!(window.selected_title().as_deref(), Some("Plan copy"));
    }

    #[gpui::test]
    async fn new_notes_go_in_the_open_folder(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        let folder = window.update_library(|library, cx| library.create_folder(None, cx));
        window.show(Source::Folder(folder));
        window.write_note("Inside", "x");
        window.wait_for_autosave();
        assert_eq!(window.saved_note("Inside").folder, Some(folder));

        // Deleting the folder leaves the window on a place that exists.
        window.update_library(|library, cx| library.delete_folder(folder, cx));
        let place = window
            .view
            .read_with(&window.cx, |view, cx| view.sidebar.read(cx).place().clone());
        assert_eq!(place, Place::Notes(Source::AllNotes));
        // The window and the database must agree on what happened.
        let shown = window.update_library(|library, _| {
            let notes = library.notes_in(&Source::RecentlyDeleted);
            notes.into_iter().cloned().collect::<Vec<_>>()
        });
        assert_eq!(shown, window.saved().notes);
    }

    #[gpui::test]
    async fn the_sidebar_makes_a_note_in_the_open_folder(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        let folder = window.update_library(|library, cx| library.create_folder(None, cx));
        window.show(Source::Folder(folder));
        window.click("new-item");
        window.keys("down enter");
        // The cursor is in the title, as after Ctrl+N.
        window.cx.simulate_input("Inside");
        window.wait_for_autosave();
        assert_eq!(window.saved_note("Inside").folder, Some(folder));
    }

    #[gpui::test]
    async fn the_list_makes_a_note_in_the_open_folder(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        let folder = window.update_library(|library, cx| library.create_folder(None, cx));
        window.show(Source::Folder(folder));
        // The list is still empty, and has the button all the same.
        window.click("list-new-note");
        window.cx.simulate_input("Inside");
        window.wait_for_autosave();
        assert_eq!(window.saved_note("Inside").folder, Some(folder));
        assert_eq!(window.selected_title().as_deref(), Some("Inside"));
    }

    #[gpui::test]
    async fn lists_without_new_notes_have_no_button_for_them(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        for source in [Source::RecentlyDeleted, Source::Archive] {
            window.show(source);
            assert_eq!(window.cx.debug_bounds("list-new-note"), None);
        }
        window.show(Source::AllNotes);
        assert!(window.cx.debug_bounds("list-new-note").is_some());
    }

    #[gpui::test]
    async fn the_sidebar_makes_a_note_where_it_can_be_seen(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        for (place, title) in [
            (Place::Graph, "From the graph"),
            (Place::Notes(Source::RecentlyDeleted), "From the deleted"),
        ] {
            let sidebar = window
                .view
                .read_with(&window.cx, |view, _| view.sidebar.clone());
            sidebar.update(&mut window.cx, |sidebar, cx| sidebar.open(place, cx));
            window.settle();
            window.click("new-item");
            window.keys("down enter");
            window.cx.simulate_input(title);
            window.wait_for_autosave();
            assert_eq!(window.selected_title().as_deref(), Some(title));
            let place = sidebar.read_with(&window.cx, |sidebar, _| sidebar.place().clone());
            assert_eq!(place, Place::Notes(Source::AllNotes));
        }
    }

    #[gpui::test]
    async fn the_sidebar_makes_a_folder_and_asks_for_its_name(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.click("new-item");
        window.keys("down down enter");
        window.cx.simulate_input("Trips");
        window.keys("enter");
        let folders = window.saved().folders;
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].name, "Trips");
        assert_eq!(folders[0].parent, None);
    }

    #[gpui::test]
    async fn a_folder_cannot_move_inside_itself(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        let outer = window.update_library(|library, cx| library.create_folder(None, cx));
        let inner = window.update_library(|library, cx| library.create_folder(Some(outer), cx));
        window.update_library(|library, cx| library.move_folder(outer, Some(inner), cx));
        let folders = window.saved().folders;
        let outer = folders.iter().find(|folder| folder.id == outer).unwrap();
        assert_eq!(outer.parent, None);
    }

    #[gpui::test]
    async fn shortcuts_change_and_keep_settings(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.keys("ctrl-\\ ctrl-= ctrl-shift-l");
        let settings: Settings = window
            .store
            .run_blocking(|database| database.setting(crate::settings::KEY))
            .unwrap()
            .unwrap();
        assert!(!settings.sidebar_open);
        assert_eq!(settings.zoom, 110);
        assert_ne!(settings.theme, ThemeChoice::System);
    }

    /// Positions in the test window, which is 1200 by 800.
    const FIRST_FOLDER: (f32, f32) = (90., 146.);
    const FIRST_NOTE: (f32, f32) = (360., 162.);
    const GRAPH_ICON: (f32, f32) = (20., 778.);

    fn at((x, y): (f32, f32)) -> gpui::Point<gpui::Pixels> {
        gpui::point(px(x), px(y))
    }

    #[gpui::test]
    async fn renaming_a_folder_from_its_menu(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.update_library(|library, cx| library.create_folder(None, cx));
        let button = gpui::MouseButton::Right;
        let none = gpui::Modifiers::default();
        window
            .cx
            .simulate_mouse_down(at(FIRST_FOLDER), button, none);
        window.cx.simulate_mouse_up(at(FIRST_FOLDER), button, none);
        window.settle();
        window.keys("down enter");
        window.cx.simulate_input("Trips");
        window.keys("enter");
        assert_eq!(window.saved().folders[0].name, "Trips");
    }

    #[gpui::test]
    async fn escape_keeps_the_old_folder_name(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        let sidebar = window
            .view
            .read_with(&window.cx, |view, _| view.sidebar.clone());
        window.cx.update(|window, cx| {
            sidebar.update(cx, |sidebar, cx| sidebar.create_folder(None, window, cx));
        });
        window.settle();
        window.cx.simulate_input("Wrong");
        let typed = window
            .view
            .read_with(&window.cx, |view, cx| view.sidebar.read(cx).new_name(cx));
        assert_eq!(typed.as_deref(), Some("Wrong"));
        window.keys("escape");
        assert_eq!(window.saved().folders[0].name, "New Folder");
    }

    #[gpui::test]
    async fn dragging_a_note_into_a_folder(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        let folder = window.update_library(|library, cx| library.create_folder(None, cx));
        window.write_note("Lisbon", "flights");
        window.wait_for_autosave();
        let button = gpui::MouseButton::Left;
        let none = gpui::Modifiers::default();
        window.cx.simulate_mouse_down(at(FIRST_NOTE), button, none);
        for position in [(340., 160.), (200., 130.), FIRST_FOLDER] {
            window.cx.simulate_mouse_move(at(position), button, none);
        }
        window.cx.simulate_mouse_up(at(FIRST_FOLDER), button, none);
        window.settle();
        assert_eq!(window.saved_note("Lisbon").folder, Some(folder));
    }

    #[gpui::test]
    async fn the_outline_stays_open_under_the_mouse(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Trip", "# Flights");
        window.keys("enter");
        window.cx.simulate_input("# Hotels");
        window.settle();
        let none = gpui::Modifiers::default();
        let lines = window.cx.debug_bounds("outline").unwrap().center();
        assert!(window.cx.debug_bounds("outline-list").is_none());
        // The list takes the place of the lines, so the mouse is then over it.
        for _ in 0..3 {
            window.cx.simulate_mouse_move(lines, None, none);
            window.settle();
            assert!(window.cx.debug_bounds("outline-list").is_some());
        }
        window.cx.simulate_mouse_move(at((5., 300.)), None, none);
        window.settle();
        assert!(window.cx.debug_bounds("outline-list").is_none());
    }

    #[gpui::test]
    async fn the_cover_can_be_changed_with_the_mouse(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Trip", "sea");
        window.wait_for_autosave();
        let page = window.saved_note("Trip").id;
        let cover = Cover {
            picture: CoverPicture::Gradient(1),
            position: 0,
        };
        window.update_library(|library, cx| library.set_cover(page, Some(cover), cx));
        let none = gpui::Modifiers::default();
        let picture = window.cx.debug_bounds("cover").unwrap().center();
        window.cx.simulate_mouse_move(picture, None, none);
        let button = window.cx.debug_bounds("cover-buttons").unwrap().center();
        // The buttons stay while the mouse is over them.
        window.cx.simulate_mouse_move(button, None, none);
        window.settle();
        window.cx.simulate_click(button, none);
        window.settle();
        let is_picking = window
            .view
            .read_with(&window.cx, |view, cx| view.note.read(cx).is_picking());
        assert!(is_picking);
    }

    #[gpui::test]
    async fn the_graph_icon_opens_the_graph(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window
            .cx
            .simulate_click(at(GRAPH_ICON), gpui::Modifiers::default());
        window.settle();
        let place = |window: &Harness| {
            window
                .view
                .read_with(&window.cx, |view, cx| view.sidebar.read(cx).place().clone())
        };
        assert_eq!(place(&window), Place::Graph);
        window.keys("ctrl-n");
        assert_eq!(place(&window), Place::Notes(Source::AllNotes));
    }

    #[gpui::test]
    async fn the_scrollbar_counts_rows_that_are_not_drawn_yet(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.update_library(|library, cx| {
            for _ in 0..500 {
                library.create_note(&Source::AllNotes, cx);
            }
        });
        let length = window
            .view
            .read_with(&window.cx, |view, cx| view.list.read(cx).scroll_length());
        // 500 rows of about 60 pixels, less the height of the window.
        assert!(length > px(27_000.) && length < px(33_000.), "{length:?}");
    }

    #[gpui::test]
    async fn links_survive_renaming_deleting_and_restoring(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Lisbon", "flights");
        window.write_note("Plan", "see [[lis");
        window.keys("enter");
        window.wait_for_autosave();
        assert_eq!(window.backlinks("Lisbon"), ["Plan"]);
        assert_eq!(plain_text(&window.blocks()).trim_end(), "see Lisbon");

        let page = window.saved_note("Lisbon").id;
        window.open_note("Lisbon");
        window.keys("up end");
        window.cx.simulate_input("s");
        window.wait_for_autosave();
        window.open_note("Plan");
        assert_eq!(plain_text(&window.blocks()).trim_end(), "see Lisbons");
        assert_eq!(window.saved_note("Lisbons").id, page);
        assert_eq!(window.backlinks("Lisbons"), ["Plan"]);

        // Moving it changes nothing for the link.
        let folder = window.update_library(|library, cx| library.create_folder(None, cx));
        window.update_library(|library, cx| library.move_note(page, Some(folder), cx));
        assert_eq!(window.backlinks("Lisbons"), ["Plan"]);

        let plan = window.saved_note("Plan").id;
        window.update_library(|library, cx| library.trash_note(plan, cx));
        assert_eq!(window.backlinks("Lisbons"), [""; 0]);
        window.update_library(|library, cx| library.restore_note(plan, cx));
        assert_eq!(window.backlinks("Lisbons"), ["Plan"]);

        // The links are there after a restart too.
        let Harness { folder, .. } = window;
        let window = Harness::open(folder, cx).await;
        assert_eq!(window.backlinks("Lisbons"), ["Plan"]);
    }

    #[gpui::test]
    async fn a_page_block_takes_its_page_along(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Trip", "/page");
        window.keys("enter");
        // The new page is open, with the cursor in its title.
        window.cx.simulate_input("Hotels");
        window.wait_for_autosave();
        let trip = window.saved_note("Trip").id;
        assert_eq!(window.saved_note("Hotels").parent, Some(trip));
        window.keys("ctrl-shift-u");
        assert_eq!(window.selected_title().as_deref(), Some("Trip"));
        assert_eq!(
            window.blocks()[0].sub_page(),
            Some(window.saved_note("Hotels").id)
        );

        window.focus_text();
        window.keys("ctrl-a ctrl-a delete");
        window.wait_for_autosave();
        assert!(window.saved_note("Hotels").deleted_at.is_some());
        window.keys("ctrl-z");
        window.wait_for_autosave();
        assert_eq!(window.saved_note("Hotels").deleted_at, None);
        assert_eq!(window.saved_note("Hotels").parent, Some(trip));
    }

    #[gpui::test]
    async fn going_back_and_forward(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("One", "1");
        window.write_note("Two", "2");
        window.write_note("Three", "3");
        window.keys("ctrl-[ ctrl-[");
        assert_eq!(window.selected_title().as_deref(), Some("One"));
        assert_eq!(plain_text(&window.blocks()), "1");
        window.keys("ctrl-]");
        assert_eq!(window.selected_title().as_deref(), Some("Two"));
    }

    #[gpui::test]
    async fn renaming_and_deleting_a_tag_changes_every_note(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("One", "#work now");
        window.write_note("Two", "do #work ");
        window.wait_for_autosave();
        let tag = |name: &str| name.parse::<Tag>().unwrap();
        window.update_library(|library, cx| library.rename_tag(&tag("work"), tag("job"), cx));
        assert_eq!(window.saved_text("One"), "#job now");
        assert_eq!(window.saved_text("Two").trim_end(), "do #job");
        assert_eq!(plain_text(&window.blocks()).trim_end(), "do #job");

        window.show(Source::Tags(TagFilter {
            with: vec![tag("job")],
            ..TagFilter::default()
        }));
        let shown = |window: &mut Harness| {
            window.update_library(|library, _| {
                let filter = TagFilter {
                    with: vec![tag("job")],
                    ..TagFilter::default()
                };
                library.notes_in(&Source::Tags(filter)).len()
            })
        };
        assert_eq!(shown(&mut window), 2);
        window.update_library(|library, cx| library.delete_tag(&tag("job"), cx));
        assert_eq!(shown(&mut window), 0);
        assert_eq!(window.saved_text("Two").trim_end(), "do job");
        let place = window
            .view
            .read_with(&window.cx, |view, cx| view.sidebar.read(cx).place().clone());
        assert_eq!(place, Place::Notes(Source::AllNotes));
    }

    #[gpui::test]
    async fn search_finds_text_and_opens_the_note(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Lisbon", "book the flights");
        window.write_note("Shopping", "milk");
        window.keys("ctrl-p");
        // With nothing typed, the last used notes.
        assert_eq!(window.found(), ["Shopping", "Lisbon"]);
        window.cx.simulate_input("flig");
        window.settle();
        assert_eq!(window.found(), ["Lisbon"]);
        window.keys("enter");
        assert_eq!(window.selected_title().as_deref(), Some("Lisbon"));
        assert!(
            window
                .view
                .read_with(&window.cx, |view, _| view.search.is_none())
        );

        window.keys("ctrl-p");
        window.cx.simulate_input("nothing like this");
        window.settle();
        assert_eq!(window.found(), [""; 0]);
        window.keys("escape");
        assert!(
            window
                .view
                .read_with(&window.cx, |view, _| view.search.is_none())
        );
    }

    #[gpui::test]
    async fn find_in_page_counts_and_steps(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "one two one");
        window.keys("ctrl-f");
        window.cx.simulate_input("one");
        window.settle();
        let found = |window: &Harness| {
            window.view.read_with(&window.cx, |view, cx| {
                view.note.read(cx).editor().read(cx).found()
            })
        };
        let (first, count) = found(&window);
        assert_eq!(count, 2);
        window.keys("enter");
        assert_ne!(found(&window).0, first);
        window.keys("escape");
        assert_eq!(found(&window).1, 0);
        // The cursor is back in the note, not in the box.
        let text = plain_text(&window.blocks());
        window.cx.simulate_input("x");
        assert_ne!(plain_text(&window.blocks()), text);
    }

    #[gpui::test]
    async fn a_locked_page_cannot_be_edited(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Rules", "text");
        window.wait_for_autosave();
        let page = window.saved_note("Rules").id;
        window.update_library(|library, cx| library.toggle_lock(page, cx));
        window.focus_text();
        window.cx.simulate_input("x");
        assert_eq!(plain_text(&window.blocks()), "text");
        window.keys("up end");
        window.cx.simulate_input("x");
        window.wait_for_autosave();
        assert!(window.saved_note("Rules").locked);
        window.update_library(|library, cx| library.toggle_lock(page, cx));
        window.focus_text();
        window.cx.simulate_input("x");
        assert_eq!(plain_text(&window.blocks()).len(), 5);
    }

    /// Opens a window on two pages that show the same line, "One" being the
    /// original.
    async fn with_synced_pages(cx: &mut TestAppContext) -> Harness {
        let mut window = Harness::new(cx).await;
        let sync = SyncId::new();
        for (title, role) in [("Two", SyncRole::Copy), ("One", SyncRole::Original)] {
            window.write_note(title, "x");
            window.wait_for_autosave();
            let note = window.saved_note(title);
            let blocks = vec![
                Block::new(BlockKind::Synced { sync, role }),
                Block::paragraph("shared").at_depth(1),
                Block::paragraph(title),
            ];
            window
                .store
                .run_blocking(move |database| database.save_note(&note, &blocks).map(drop))
                .unwrap();
        }
        let Harness { folder, .. } = window;
        let mut window = Harness::open(folder, cx).await;
        window.open_note("One");
        window
    }

    #[gpui::test]
    async fn synced_blocks_change_on_every_page(cx: &mut TestAppContext) {
        let mut window = with_synced_pages(cx).await;
        // Another window has the copy open.
        let library = window
            .view
            .read_with(&window.cx, |view, _| view.library.clone());
        let two = window.saved_note("Two").id;
        let other = window.cx.update(|w, cx| {
            let other = cx.new(|cx| NotePane::new(library, w, cx));
            other.update(cx, |other, cx| {
                other.open(Some(two), FocusOnOpen::Unchanged, w, cx);
            });
            other
        });
        window.settle();
        window.focus_text();
        window.keys("ctrl-home");
        window.cx.simulate_input("now ");
        window.wait_for_autosave();
        assert_eq!(window.saved_text("One"), "now shared\nOne");
        assert_eq!(window.saved_text("Two"), "now shared\nTwo");
        assert_eq!(window.saved_note("Two").preview, "now shared");
        let text = other.read_with(&window.cx, |other, cx| other.text(cx));
        assert_eq!(text, "now shared\nTwo");
    }

    /// Ends the syncing of the original on the open page.
    fn end_sync(window: &mut Harness, deletes_copies: bool) {
        let note = window
            .view
            .read_with(&window.cx, |view, _| view.note.clone());
        let head = window.blocks().remove(0);
        let BlockKind::Synced { sync, .. } = head.kind else {
            panic!("the page starts with synced blocks");
        };
        window.cx.update(|w, cx| {
            note.update(cx, |note, cx| {
                note.confirm_end_sync(head.id, sync, true, w, cx);
                assert!(w.has_active_dialog(cx));
                w.close_dialog(cx);
                note.end_sync(head.id, sync, true, deletes_copies, w, cx);
            });
        });
        window.settle();
    }

    #[gpui::test]
    async fn copies_can_stay_when_the_original_is_deleted(cx: &mut TestAppContext) {
        let mut window = with_synced_pages(cx).await;
        end_sync(&mut window, false);
        assert_eq!(window.saved_text("One"), "One");
        assert_eq!(window.saved_text("Two"), "shared\nTwo");
        assert!(window.saved().synced.is_empty());
    }

    #[gpui::test]
    async fn copies_can_go_with_the_original(cx: &mut TestAppContext) {
        let mut window = with_synced_pages(cx).await;
        end_sync(&mut window, true);
        assert_eq!(window.saved_text("One"), "One");
        assert_eq!(window.saved_text("Two"), "Two");
    }

    #[gpui::test]
    async fn a_duplicate_of_an_original_is_a_copy(cx: &mut TestAppContext) {
        let mut window = with_synced_pages(cx).await;
        let one = window.saved_note("One").id;
        window.update_library(|library, cx| library.duplicate_note(one, cx));
        let copy = window.saved_note("One copy").id;
        let synced = window.saved().synced;
        let roles: Vec<_> = synced
            .iter()
            .filter(|(page, ..)| *page == copy)
            .map(|(_, _, role)| *role)
            .collect();
        assert_eq!(roles, [SyncRole::Copy]);
    }

    #[gpui::test]
    async fn icons_and_covers_are_saved_and_copied(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "text");
        window.wait_for_autosave();
        let before = window.saved_note("Plan");
        let cover = Cover {
            picture: CoverPicture::Gradient(3),
            position: 500,
        };
        window.update_library(|library, cx| {
            library.set_icon(before.id, Some(PageIcon::Emoji("🚀".into())), cx);
            library.set_cover(before.id, Some(cover.clone()), cx);
            library.duplicate_note(before.id, cx);
        });
        for title in ["Plan", "Plan copy"] {
            let note = window.saved_note(title);
            assert_eq!(note.icon, Some(PageIcon::Emoji("🚀".into())));
            assert_eq!(note.cover.as_ref(), Some(&cover));
        }
        assert_eq!(window.saved_note("Plan").edited_at, before.edited_at);
    }

    #[gpui::test]
    async fn the_icon_box_sets_the_first_emoji_found(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "text");
        let note = window
            .view
            .read_with(&window.cx, |view, _| view.note.clone());
        let open = |window: &mut Harness| {
            window.cx.update(|w, cx| {
                note.update(cx, |note, cx| note.pick(PickerKind::Icon, w, cx));
            });
            window.settle();
        };
        open(&mut window);
        window.cx.simulate_input("rocket");
        window.keys("enter");
        window.wait_for_autosave();
        let icon = window.saved_note("Plan").icon;
        assert_eq!(icon, Some(PageIcon::Emoji("🚀".into())));
        open(&mut window);
        window.keys("escape");
        window.cx.simulate_input("!");
        assert_eq!(plain_text(&window.blocks()), "text!");
    }

    #[gpui::test]
    async fn attachments_are_listed_and_open_their_note(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Trip", "x");
        window.wait_for_autosave();
        let added = window.update_library(|library, cx| {
            let file = NewFile::Bytes {
                name: "tickets.pdf".into(),
                bytes: b"%PDF".to_vec(),
            };
            library.add_file(file, cx)
        });
        let file = added.await.unwrap();
        let media = Media::of(file);
        let note = window.saved_note("Trip");
        window
            .store
            .run_blocking(move |database| {
                database.save_note(&note, &[Block::media(media)]).map(drop)
            })
            .unwrap();
        let Harness { folder, .. } = window;
        let mut window = Harness::open(folder, cx).await;
        window.write_note("Other", "y");
        window.keys("ctrl-shift-a");
        let names = window.view.read_with(&window.cx, |view, cx| {
            let (attachments, _) = view.attachments.as_ref().unwrap();
            attachments.read(cx).names()
        });
        assert_eq!(names, ["tickets.pdf"]);
        window.open_note("Trip");
        assert!(
            window
                .view
                .read_with(&window.cx, |view, _| view.attachments.is_none())
        );
        // The name of a file can be searched for.
        window.keys("ctrl-p");
        window.cx.simulate_input("tickets");
        window.wait_for_autosave();
        assert_eq!(window.found(), ["Trip"]);
    }

    #[gpui::test]
    async fn an_equation_is_asked_for_and_added(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Maths", "so ");
        window.keys("ctrl-shift-e");
        window.cx.simulate_input("x^2");
        window.keys("enter");
        let blocks = window.blocks();
        let text = blocks[0].text().unwrap().to_text();
        assert_eq!(text.trim_end(), "so x^2");
        window.cx.simulate_input("!");
        assert!(plain_text(&window.blocks()).contains('!'));
    }

    #[gpui::test]
    async fn two_windows_show_the_same_note(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "one");
        window.wait_for_autosave();
        let before = window.cx.windows().len();
        window.keys("ctrl-shift-n");
        let windows = window.cx.windows();
        assert_eq!(windows.len(), before + 1);
        let other = windows
            .into_iter()
            .find(|other| *other != window.cx.window_handle())
            .unwrap()
            .downcast::<Root>()
            .unwrap();
        let other = other
            .read_with(&window.cx, |root, _| {
                root.view().clone().downcast::<MainWindow>().unwrap()
            })
            .unwrap();
        window.focus_text();
        window.keys("ctrl-end");
        window.cx.simulate_input(" two");
        window.wait_for_autosave();
        let text = other.read_with(&window.cx, |view, cx| view.note.read(cx).text(cx));
        assert_eq!(text, "one two");
    }

    #[gpui::test]
    async fn a_folder_becomes_a_smart_folder(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        let folder = window.update_library(|library, cx| library.create_folder(None, cx));
        window.show(Source::Folder(folder));
        window.write_note("Inside", "x");
        window.wait_for_autosave();
        window.update_library(|library, cx| library.make_smart(folder, cx));
        assert_eq!(window.saved_note("Inside").folder, None);
        assert_eq!(window.saved_note("Inside").tags.len(), 1);
        let count =
            window.update_library(|library, _| library.notes_in(&Source::Folder(folder)).len());
        assert_eq!(count, 1);

        // A new note there fits its rules.
        window.keys("ctrl-n");
        let count =
            window.update_library(|library, _| library.notes_in(&Source::Folder(folder)).len());
        assert_eq!(count, 2);
    }

    #[gpui::test]
    async fn the_gallery_shows_text_and_opens_notes(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "one");
        window.wait_for_autosave();
        window
            .view
            .clone()
            .update(&mut window.cx, |view, cx| view.toggle_view(cx));
        window.settle();
        let texts = window
            .view
            .read_with(&window.cx, |view, cx| view.gallery.read(cx).texts());
        assert_eq!(texts, ["one"]);
        window.open_note("Plan");
        assert!(
            window
                .view
                .read_with(&window.cx, |view, _| view.note_covers_gallery)
        );
    }

    #[gpui::test]
    async fn a_note_in_its_own_window_follows_edits(cx: &mut TestAppContext) {
        let mut window = Harness::new(cx).await;
        window.write_note("Plan", "one");
        window.wait_for_autosave();
        let page = window.saved_note("Plan").id;
        let library = window
            .view
            .read_with(&window.cx, |view, _| view.library.clone());
        window
            .cx
            .update(|_, cx| crate::note_window::open(library, page, cx));
        window.settle();
        let handles = window.cx.windows();
        let main = window.cx.window_handle();
        let own = handles.into_iter().find(|other| *other != main).unwrap();
        // Its title and text can be edited, and the main window follows.
        let mut other = VisualTestContext::from_window(own, &window.cx);
        assert_eq!(other.window_title().as_deref(), Some("Plan"));
        other.simulate_input("x");
        window.wait_for_autosave();
        assert_eq!(window.saved_text("Plan"), "xone");
        assert_eq!(plain_text(&window.blocks()), "xone");
    }

    /// Lets the graph of a place notice changes and come to rest.
    fn graph_titles(window: &mut Harness, panel: &Entity<GraphPanel>) -> Vec<String> {
        for _ in 0..3 {
            window
                .cx
                .executor()
                .advance_clock(std::time::Duration::from_millis(300));
            window.settle();
        }
        panel.read_with(&window.cx, |panel, cx| {
            let graph = panel.view().read(cx).graph().clone();
            let mut titles: Vec<_> = graph
                .nodes
                .iter()
                .map(|node| node.label.to_string())
                .collect();
            titles.sort();
            titles
        })
    }

    fn link_to(title: &str, page: Option<PageId>) -> tars_core::Block {
        let title = title.into();
        let mention = match page {
            Some(page) => tars_core::Mention::Page {
                link: PageLink::page(page),
                title,
            },
            None => tars_core::Mention::NoPage { title },
        };
        let style = tars_core::Style::default();
        tars_core::Block::paragraph(tars_core::RichText::mention(mention, &style))
    }

    /// Alpha links to Beta and to Later, which has no page. Gamma has no links.
    async fn linked_notes(cx: &mut TestAppContext) -> Harness {
        let mut window = Harness::new(cx).await;
        window.write_note("Gamma", "x");
        window.write_note("Beta", "red apple");
        window.write_note("Alpha", "x");
        window.wait_for_autosave();
        let (alpha, beta) = (window.saved_note("Alpha").id, window.saved_note("Beta").id);
        window.update_library(|library, cx| {
            let links = vec![link_to("Beta", Some(beta)), link_to("Later", None)];
            library.append_blocks(alpha, links, cx);
        });
        window
    }

    fn change_graph(window: &mut Harness, change: impl FnOnce(&mut tars_graph::GraphSettings)) {
        window.update_library(|library, cx| {
            library.update_settings(cx, |settings| change(&mut settings.graph));
        });
    }

    #[gpui::test]
    async fn the_graph_follows_the_notes_and_its_filters(cx: &mut TestAppContext) {
        let mut window = linked_notes(cx).await;
        window.keys("ctrl-g");
        let panel = window
            .view
            .read_with(&window.cx, |view, _| view.graph.clone());
        let titles = graph_titles(&mut window, &panel);
        assert_eq!(titles, ["Alpha", "Beta", "Gamma", "Later"]);

        change_graph(&mut window, |graph| graph.orphans = false);
        let titles = graph_titles(&mut window, &panel);
        assert_eq!(titles, ["Alpha", "Beta", "Later"]);
        change_graph(&mut window, |graph| {
            graph.orphans = true;
            graph.search = "apple".into();
        });
        assert_eq!(graph_titles(&mut window, &panel), ["Beta"]);

        change_graph(&mut window, |graph| graph.search.clear());
        let gamma = window.saved_note("Gamma").id;
        window.update_library(|library, cx| library.trash_note(gamma, cx));
        let titles = graph_titles(&mut window, &panel);
        assert_eq!(titles, ["Alpha", "Beta", "Later"]);
    }

    #[gpui::test]
    async fn folders_can_be_hidden_with_the_pages_inside_them(cx: &mut TestAppContext) {
        let mut window = linked_notes(cx).await;
        let beta = window.saved_note("Beta").id;
        let folder = window.update_library(|library, cx| {
            let outer = library.create_folder(None, cx);
            let inner = library.create_folder(Some(outer), cx);
            library.move_note(beta, Some(inner), cx);
            outer
        });
        change_graph(&mut window, |graph| graph.hidden_folders.push(folder));
        window.keys("ctrl-g");
        let panel = window
            .view
            .read_with(&window.cx, |view, _| view.graph.clone());
        let titles = graph_titles(&mut window, &panel);
        assert_eq!(titles, ["Alpha", "Gamma", "Later"]);
    }

    #[gpui::test]
    async fn a_dot_without_a_page_makes_one(cx: &mut TestAppContext) {
        let mut window = linked_notes(cx).await;
        window.open_note("Alpha");
        window.keys("ctrl-g");
        let panel = window
            .view
            .read_with(&window.cx, |view, _| view.graph.clone());
        graph_titles(&mut window, &panel);
        let view = panel.read_with(&window.cx, |panel, _| panel.view().clone());
        view.update(&mut window.cx, |view, cx| {
            let graph = view.graph().clone();
            let later = graph.nodes.iter().find(|node| &*node.label == "Later");
            let key = later.unwrap().key.clone();
            cx.emit(tars_graph::GraphEvent::Clicked(key));
        });
        window.wait_for_autosave();
        assert_eq!(window.selected_title().as_deref(), Some("Later"));
        assert_eq!(window.backlinks("Later"), ["Alpha"]);
        // The database has the link too.
        let later = window.saved_note("Later").id;
        let links = window.saved().links;
        let to_later = links
            .iter()
            .filter(|(_, link)| link.to == Some(PageLink::page(later)));
        assert_eq!(to_later.count(), 1);
        // So does the text, which another save must not take back.
        window.open_note("Alpha");
        window.focus_text();
        window.cx.simulate_input("y");
        window.wait_for_autosave();
        assert_eq!(window.backlinks("Later"), ["Alpha"]);
    }

    #[gpui::test]
    async fn the_small_graph_shows_the_open_note_and_is_remembered(cx: &mut TestAppContext) {
        let mut window = linked_notes(cx).await;
        window.open_note("Beta");
        window.keys("ctrl-shift-g");
        let panel = window
            .view
            .read_with(&window.cx, |view, _| view.local_graph.clone());
        assert_eq!(graph_titles(&mut window, &panel), ["Alpha", "Beta"]);
        window.open_note("Gamma");
        assert_eq!(graph_titles(&mut window, &panel), ["Gamma"]);

        let Harness { folder, .. } = window;
        let window = Harness::open(folder, cx).await;
        let open = window
            .view
            .read_with(&window.cx, |view, _| view.applied.local_graph_open);
        assert!(open);
    }

    #[gpui::test]
    async fn graph_settings_are_saved_and_restored(cx: &mut TestAppContext) {
        let mut window = linked_notes(cx).await;
        window.keys("ctrl-g");
        let panel = window
            .view
            .read_with(&window.cx, |view, _| view.graph.clone());
        let saved = |window: &Harness| {
            let settings: Settings = window
                .store
                .run_blocking(|database| database.setting(crate::settings::KEY))
                .unwrap()
                .unwrap();
            settings.graph
        };
        window.cx.update(|window, cx| {
            panel.update(cx, |panel, cx| panel.change_for_test(window, cx));
        });
        window.settle();
        let changed = saved(&window);
        assert_eq!((changed.repel, changed.groups.len()), (3., 1));
        window.cx.update(|window, cx| {
            panel.update(cx, |panel, cx| panel.restore_now(window, cx));
        });
        window.settle();
        assert_eq!(saved(&window), tars_graph::GraphSettings::default());
    }
}
