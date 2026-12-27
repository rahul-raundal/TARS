//! The graph with its buttons, settings and menus.

mod form;

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription, Task, Window, div,
    prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Selectable as _, Sizable as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem},
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{PageId, Tag};
use tars_graph::{
    Graph, GraphEvent, GraphPage, GraphSettings, GraphSource, GraphTarget, GraphView, NodeKey,
};
use tars_store::Result;

use self::form::{Form, Section};
use crate::{
    library::{Library, files},
    note_pane::copy_page_link,
    note_window,
    settings::Settings,
    theme,
};

/// Changes to notes come in bursts, so the graph waits a little for more.
const AFTER_CHANGE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Everything,
    /// The page in the middle, if a note is open.
    AroundPage(Option<PageId>),
}

impl Scope {
    /// Each scope has settings of its own.
    const fn settings(self, all: &Settings) -> &GraphSettings {
        match self {
            Self::Everything => &all.graph,
            Self::AroundPage(_) => &all.local_graph,
        }
    }

    const fn settings_mut(self, all: &mut Settings) -> &mut GraphSettings {
        match self {
            Self::Everything => &mut all.graph,
            Self::AroundPage(_) => &mut all.local_graph,
        }
    }

    const fn center(self) -> Option<PageId> {
        match self {
            Self::Everything => None,
            Self::AroundPage(page) => page,
        }
    }
}

pub(crate) enum GraphPanelEvent {
    OpenPage(PageId),
    OpenTag(Tag),
}

/// Whether the dots show what is in the library.
enum Content {
    /// Nothing was shown yet.
    Missing,
    Stale,
    /// Dropping the task stops the update.
    Loading(Task<()>),
    /// Something changed after the update began.
    LoadingStale(Task<()>),
    Ready,
}

pub(crate) struct GraphPanel {
    library: Entity<Library>,
    scope: Scope,
    view: Entity<GraphView>,
    /// What is shown now. A slider changes it before it is saved.
    settings: GraphSettings,
    /// What the library has, to notice changes from another window.
    saved: GraphSettings,
    content: Content,
    form: Option<Form>,
    /// Parts of the settings that are folded away.
    folded: Vec<Section>,
    _subscriptions: [Subscription; 3],
}

/// Lines to pages that are not in the graph are left out of it later.
fn add_relations(pages: &mut [GraphPage], related: &HashMap<PageId, Vec<PageId>>) {
    for page in pages {
        let to = related.get(&page.page).into_iter().flatten();
        page.links.extend(to.copied().map(GraphTarget::Page));
    }
}

impl EventEmitter<GraphPanelEvent> for GraphPanel {}

impl GraphPanel {
    pub(crate) fn new(
        library: Entity<Library>,
        scope: Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = scope.settings(library.read(cx).settings()).clone();
        let view = cx.new(|cx| GraphView::new(theme::graph(cx), &settings, cx));
        let subscriptions = [
            cx.observe_in(&library, window, Self::library_changed),
            cx.subscribe(&view, |this, _, event, cx| match event {
                GraphEvent::Clicked(key) => this.open(key, cx),
                GraphEvent::LapseChanged => cx.notify(),
            }),
            cx.observe_global::<Theme>(|this, cx| {
                let style = theme::graph(cx);
                this.view.update(cx, |view, cx| view.set_style(style, cx));
            }),
        ];
        Self {
            library,
            scope,
            view,
            saved: settings.clone(),
            settings,
            content: Content::Missing,
            form: None,
            folded: vec![Section::Groups, Section::Display, Section::Forces],
            _subscriptions: subscriptions,
        }
    }

    /// Puts another page in the middle.
    pub(crate) fn follow(&mut self, page: Option<PageId>, cx: &mut Context<Self>) {
        let scope = Scope::AroundPage(page);
        if self.scope != scope {
            self.scope = scope;
            self.content = Content::Missing;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) const fn view(&self) -> &Entity<GraphView> {
        &self.view
    }

    /// Opens the settings, adds a group and changes a force.
    #[cfg(test)]
    pub(crate) fn change_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_form(window, cx);
        self.folded.clear();
        self.change_groups(window, cx, |groups| {
            groups.push(tars_graph::Group {
                search: "x".into(),
                color: tars_core::Color::Red,
            });
        });
        self.change_settings(cx, |settings| settings.repel = 3.);
    }

    fn library_changed(
        &mut self,
        library: Entity<Library>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let settings = self.scope.settings(library.read(cx).settings());
        if self.saved != *settings {
            // Another window changed them.
            self.saved = settings.clone();
            self.settings = settings.clone();
            self.view
                .update(cx, |view, cx| view.set_settings(&self.settings, cx));
            if self.form.is_some() {
                self.form = Some(Form::new(&self.settings, window, cx));
            }
        }
        self.content = match std::mem::replace(&mut self.content, Content::Stale) {
            Content::Missing => Content::Missing,
            Content::Loading(task) | Content::LoadingStale(task) => Content::LoadingStale(task),
            Content::Stale | Content::Ready => Content::Stale,
        };
        cx.notify();
    }

    // Settings

    /// Uses changed settings without saving them, while a slider moves.
    fn try_settings(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut GraphSettings)) {
        let before = self.settings.clone();
        change(&mut self.settings);
        self.view
            .update(cx, |view, cx| view.set_settings(&self.settings, cx));
        if !self.settings.shows_same(&before) {
            self.load(Duration::ZERO, cx);
        }
        cx.notify();
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.saved = self.settings.clone();
        let (scope, settings) = (self.scope, self.settings.clone());
        self.library.update(cx, |library, cx| {
            library.update_settings(cx, |all| *scope.settings_mut(all) = settings);
        });
    }

    fn change_settings(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut GraphSettings)) {
        self.try_settings(cx, change);
        self.save_settings(cx);
    }

    fn toggle_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.form = match self.form.take() {
            Some(_) => None,
            None => Some(Form::new(&self.settings, window, cx)),
        };
        cx.notify();
    }

    // Content

    /// Reads the library after a while and shows what is in it.
    fn load(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.content = Content::Loading(cx.spawn(async move |this, cx| {
            if !after.is_zero() {
                cx.background_executor().timer(after).await;
            }
            let Ok(graph) = this.update(cx, |this, cx| this.read_library(cx)) else {
                // The window is closing.
                return;
            };
            let graph = graph.await;
            this.update(cx, |this, cx| {
                match graph {
                    Ok(graph) => this.view.update(cx, |view, cx| view.show(graph, cx)),
                    // What was there stays, which beats an empty graph.
                    Err(error) => tracing::error!("could not read the graph: {error:#}"),
                }
                this.content = match this.content {
                    Content::LoadingStale(_) => Content::Stale,
                    Content::Missing | Content::Stale | Content::Loading(_) | Content::Ready => {
                        Content::Ready
                    }
                };
                cx.notify();
            })
            // An error here only means the window is closing.
            .ok();
        }));
    }

    fn read_library(&self, cx: &Context<Self>) -> Task<Result<Graph>> {
        let library = self.library.read(cx);
        let settings = self.settings.clone();
        let mut pages = library.graph_pages(&settings.hidden_folders);
        let related = settings.relations.then(|| library.related_pages());
        let found = library.find_for_graph(&settings.search);
        let groups: Vec<_> = settings
            .groups
            .iter()
            .map(|group| (group.color, library.find_for_graph(&group.search)))
            .collect();
        let center = self.scope.center();
        let is_empty = self.scope == Scope::AroundPage(None);
        cx.background_spawn(async move {
            if is_empty {
                return Ok(Graph::default());
            }
            if let Some(related) = related {
                add_relations(&mut pages, &related.await?);
            }
            let found: Option<HashSet<PageId>> = found.await?;
            let mut colors = Vec::with_capacity(groups.len());
            for (color, pages) in groups {
                // A group without a search has nothing in it yet.
                colors.push((color, pages.await?.unwrap_or_default()));
            }
            let source = GraphSource {
                pages,
                found,
                groups: colors,
                center,
            };
            Ok(Graph::new(&source, &settings))
        })
    }

    // Dots

    fn open(&self, key: &NodeKey, cx: &mut Context<Self>) {
        match key {
            NodeKey::Page(page) => cx.emit(GraphPanelEvent::OpenPage(*page)),
            NodeKey::Tag(tag) => cx.emit(GraphPanelEvent::OpenTag(tag.clone())),
            NodeKey::Missing(_) => self.make_page(key, cx),
            NodeKey::File(hash) => {
                if let Some(file) = self.library.read(cx).stored_file(hash) {
                    files::open_file(&self.library, &file, cx);
                }
            }
        }
    }

    /// Makes the page that a dot without one stands for.
    fn make_page(&self, key: &NodeKey, cx: &mut Context<Self>) {
        let graph = self.view.read(cx).graph().clone();
        let Some(node) = graph.nodes.iter().find(|node| node.key == *key) else {
            return;
        };
        let page = self
            .library
            .update(cx, |library, cx| library.make_missing_page(&node.label, cx));
        cx.emit(GraphPanelEvent::OpenPage(page));
    }

    fn menu(
        this: &Entity<Self>,
        menu: PopupMenu,
        window: &Window,
        cx: &Context<PopupMenu>,
    ) -> PopupMenu {
        let panel = this.read(cx);
        let view = panel.view.read(cx);
        let action = |label: &'static str, run: fn(&Self, &NodeKey, &mut Context<Self>)| {
            let (this, key) = (this.clone(), view.key_at(window.mouse_position()).cloned());
            PopupMenuItem::new(label).on_click(move |_, _, cx| {
                if let Some(key) = &key {
                    this.update(cx, |this, cx| run(this, key, cx));
                }
            })
        };
        match view.key_at(window.mouse_position()) {
            Some(NodeKey::Page(page)) => {
                let page = *page;
                let note = panel.library.read(cx).note(page);
                let is_favorite = note.is_some_and(|note| note.favorite.is_some());
                let item = |label: &'static str, run: fn(&Entity<Library>, PageId, &mut App)| {
                    let library = panel.library.clone();
                    PopupMenuItem::new(label).on_click(move |_, _, cx| run(&library, page, cx))
                };
                menu.item(action("Open", Self::open))
                    .item(item("Open in new window", |library, page, cx| {
                        note_window::open(library.clone(), page, cx);
                    }))
                    .item(item("Copy link", |_, page, cx| copy_page_link(page, cx)))
                    .item(
                        item("Favourite", |library, page, cx| {
                            library.update(cx, |library, cx| library.toggle_favorite(page, cx));
                        })
                        .checked(is_favorite),
                    )
                    .separator()
                    .item(item("Delete", |library, page, cx| {
                        library.update(cx, |library, cx| library.trash_note(page, cx));
                    }))
            }
            Some(NodeKey::Tag(_)) => menu.item(action("Show notes", Self::open)),
            Some(NodeKey::File(_)) => menu.item(action("Open file", Self::open)),
            Some(NodeKey::Missing(_)) => menu.item(action("Create page", Self::make_page)),
            None => {
                let item =
                    |label: &'static str, run: fn(&mut GraphView, &mut Context<GraphView>)| {
                        let view = panel.view.clone();
                        PopupMenuItem::new(label).on_click(move |_, _, cx| view.update(cx, run))
                    };
                let lapse = if view.is_playing() {
                    "Stop time-lapse"
                } else {
                    "Play time-lapse"
                };
                menu.item(item("Show everything", GraphView::fit))
                    .item(item(lapse, GraphView::toggle_lapse))
            }
        }
    }

    fn buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_playing = self.view.read(cx).is_playing();
        let button = |id, icon, tooltip| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(icon))
                .tooltip(tooltip)
        };
        let (lapse_icon, lapse_tooltip) = if is_playing {
            (IconName::CircleStop, "Stop the time-lapse")
        } else {
            (IconName::CirclePlay, "Play a time-lapse")
        };
        h_flex()
            .occlude()
            .rounded(cx.theme().radius)
            .bg(theme::card(cx))
            .child(
                button("graph-fit", IconName::Maximize, "Show everything").on_click(
                    cx.listener(|this, _, _, cx| this.view.update(cx, |view, cx| view.fit(cx))),
                ),
            )
            .child(button("graph-lapse", lapse_icon, lapse_tooltip).on_click(
                cx.listener(|this, _, _, cx| {
                    this.view.update(cx, |view, cx| view.toggle_lapse(cx))
                }),
            ))
            .child(
                button("graph-settings", IconName::Settings2, "Graph settings")
                    .selected(self.form.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_form(window, cx))),
            )
    }
}

impl Focusable for GraphPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.focus_handle(cx)
    }
}

impl Render for GraphPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Only a graph on the screen is kept up to date.
        match self.content {
            Content::Missing => self.load(Duration::ZERO, cx),
            Content::Stale => self.load(AFTER_CHANGE, cx),
            Content::Loading(_) | Content::LoadingStale(_) | Content::Ready => {}
        }
        let is_empty =
            matches!(self.content, Content::Ready) && self.view.read(cx).graph().nodes.is_empty();
        let empty = is_empty.then(|| {
            let text = match self.scope {
                Scope::AroundPage(None) => "Open a note to see what it links to.",
                Scope::AroundPage(Some(_)) => "This note is not in the graph.",
                Scope::Everything if self.settings == GraphSettings::default() => {
                    "Your notes appear here, with a line for each link between them."
                }
                Scope::Everything => "No notes match the graph settings.",
            };
            v_flex()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .px_4()
                .text_center()
                .text_color(cx.theme().muted_foreground)
                .child(text)
        });
        let this = cx.entity();
        div()
            .relative()
            .size_full()
            .children(theme::dot_grid(cx))
            .when(
                matches!(self.scope, Scope::AroundPage(_)) && !theme::has_panes(cx),
                |panel| panel.border_l_1().border_color(cx.theme().border),
            )
            .child(
                div()
                    .id("graph-area")
                    .size_full()
                    .child(self.view.clone())
                    .context_menu(move |menu, window, cx| Self::menu(&this, menu, window, cx)),
            )
            .children(empty)
            .child(
                v_flex()
                    .absolute()
                    .top_2()
                    .right_2()
                    .left_2()
                    .bottom_2()
                    .items_end()
                    .gap_1()
                    .child(self.buttons(cx))
                    .children(self.form.as_ref().map(|form| {
                        div()
                            .id("graph-form")
                            .occlude()
                            .w_full()
                            .max_w(rems(17.))
                            .min_h_0()
                            .overflow_y_scroll()
                            .bg(cx.theme().popover)
                            .text_color(cx.theme().popover_foreground)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded(cx.theme().radius)
                            .shadow_lg()
                            .child(self.render_form(form, cx))
                    })),
            )
    }
}
