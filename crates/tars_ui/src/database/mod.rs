//! Shows a database: its views, rows and everything that changes them.

mod calendar;
mod cards;
mod cell;
mod cell_editor;
mod chart;
mod csv_form;
mod filters;
mod form;
mod formula;
mod menus;
mod panels;
mod properties;
mod range;
mod settings;
mod table;
#[cfg(test)]
mod tests;
mod timeline;
mod toolbar;

use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, DismissEvent, Entity, FocusHandle, Focusable,
    ListAlignment, ListState, MouseButton, MouseMoveEvent, Pixels, Point, Role, ScrollHandle,
    SharedString, Subscription, Task, WeakEntity, Window, anchored, canvas, deferred, div,
    prelude::*, px,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _, WindowExt as _,
    button::Button,
    input::{InputEvent, InputState},
    menu::PopupMenu,
    notification::Notification,
    v_flex,
};
use jiff::{Timestamp, civil::Date};
use tars_core::{PageId, PropertyId, ViewId};
use tars_data::{
    CellChange, Edit, GroupKey, Layout, OpenIn, PropertyKind, PropertyType, Query, Row, Schema,
    ShownGroup, ShownRows, Value, View, position_between,
};

use self::{
    calendar::{Days, Times},
    cell_editor::After,
    chart::ChartState,
    form::FormState,
    panels::Panel,
    range::Marked,
    timeline::TimelineState,
};
pub(crate) use self::{
    cell::{Lines, checkbox, color_label, popup_box, render_value, tag_color, type_icon},
    cell_editor::{CellEditor, CellEvent},
    filters::{FilterChanged, FilterForm},
    formula::{FormulaPlace, open_formula},
    menus::icon as menu_icon,
    panels::{labels, select},
};
use crate::{
    actions::{
        self, ClearCell, CopyCell, EditCell, ExtendDown, ExtendLeft, ExtendRight, ExtendUp,
        FillDown, FillRight, PasteCells, RedoEdit, SelectDown, SelectLeft, SelectNext,
        SelectPrevious, SelectRight, SelectUp, UndoEdit, Unselect,
    },
    button_run::{self, Pressed},
    dates,
    library::{
        Library,
        databases::{NewRow, RowsState, Tables, Template, clock},
    },
};

/// Up to this many rows are worked out at once, without another thread.
const FEW_ROWS: usize = 300;
/// The most that a database inside a page shows without scrolling by itself.
const INLINE_ITEMS: usize = 25;
/// Behind a panel or a cell's editor, but above everything else.
const BACKDROP: usize = 10;
pub(crate) const POPUP: usize = 11;

/// The user opened a row.
pub(crate) struct OpenRow {
    pub row: PageId,
    pub how: OpenIn,
    /// Knows which rows are next to it.
    pub from: WeakEntity<DatabaseView>,
}

pub(crate) type Opener = Rc<dyn Fn(OpenRow, &mut Window, &mut App)>;

/// Where a database is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// It is the whole page.
    Page,
    /// Between the blocks of another page.
    Inline,
    /// Only the properties of one row, above its page.
    Row(PageId),
}

/// A group among the shown ones, or one inside it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
struct At {
    group: usize,
    inner: Option<usize>,
}

impl At {
    const fn group(group: usize) -> Self {
        Self { group, inner: None }
    }

    /// For the IDs of elements.
    fn name(self) -> String {
        match self.inner {
            Some(inner) => format!("{}-{inner}", self.group),
            None => self.group.to_string(),
        }
    }
}

/// A line of a table, list, gallery or timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Heading(At),
    Row {
        at: At,
        row: PageId,
        /// How many rows it is under.
        depth: u8,
    },
    /// Cards beside each other, starting with this one.
    Cards {
        at: At,
        first: usize,
    },
    /// The parts of all columns of a board that are in one of the inner groups.
    Lane(usize),
    New(At),
    /// A new row under another one.
    NewChild {
        parent: PageId,
        depth: u8,
    },
    Totals(At),
}

enum Popup {
    Menu {
        menu: Entity<PopupMenu>,
        place: Point<Pixels>,
        _closed: Subscription,
    },
    Cell {
        editor: Entity<CellEditor>,
        row: PageId,
        property: PropertyId,
        _closed: Subscription,
    },
    Panel {
        panel: Panel,
        place: Point<Pixels>,
    },
}

/// A column while its edge is dragged.
struct Resizing {
    property: PropertyId,
    from: Pixels,
    start: u16,
    width: u16,
}

/// What the user may change.
#[derive(Debug, Clone, Copy)]
struct Access {
    rows: bool,
    properties: bool,
    views: bool,
}

/// A row being dragged, with the group it is in.
#[derive(Clone)]
struct DraggedRow {
    database: PageId,
    row: PageId,
    groups: Vec<GroupKey>,
}

type WorkedOut = Arc<BTreeMap<PropertyId, Value>>;

/// Everything that the shown rows depend on.
type Seen = (u64, ViewId, String, Date);

/// The start of a page's text, for a card.
struct Excerpt {
    edited_at: Timestamp,
    text: SharedString,
}

pub(crate) struct DatabaseView {
    library: Entity<Library>,
    page: PageId,
    place: Place,
    opener: Opener,
    view: ViewId,
    seen: Option<Seen>,
    shown: ShownRows,
    /// The view that `shown` was made for.
    shown_view: ViewId,
    /// What formulas, rollups and relations of the rows show.
    worked_out: HashMap<PageId, WorkedOut>,
    /// Rows whose sub-items are shown.
    opened: HashSet<PageId>,
    query: Option<Task<()>>,
    items: Vec<Item>,
    list: ListState,
    /// The columns of a board.
    columns: Vec<ListState>,
    /// How far a table or board is scrolled sideways.
    sideways: ScrollHandle,
    cards_place: Rc<Cell<Bounds<Pixels>>>,
    cards_in_row: usize,
    excerpts: HashMap<PageId, Excerpt>,
    excerpts_load: Option<Task<()>>,
    /// The name of a database inside a page.
    name: Entity<InputState>,
    search: Entity<InputState>,
    is_searching: bool,
    selected: Option<(PageId, PropertyId)>,
    /// The other corner, if more than one cell is selected.
    anchor: Option<(PageId, PropertyId)>,
    /// The cell where the mouse button went down.
    pressed: Option<(PageId, PropertyId)>,
    marked: Option<Marked>,
    /// The newest row and its groups. It stays on the screen even if a filter
    /// would hide it, or its title could not be typed.
    added: Option<(PageId, Vec<GroupKey>)>,
    days: Days,
    times: Times,
    /// Goes up when the shown rows change.
    shown_version: u64,
    timeline: TimelineState,
    chart: ChartState,
    form: Option<FormState>,
    resizing: Option<Resizing>,
    popup: Option<Popup>,
    shows_hidden: bool,
    /// Parts of a board that show all of their cards.
    long_lanes: HashSet<At>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

impl Focusable for DatabaseView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Keeps where something is on the screen, and draws the view again when its
/// width changes. The first drawing can't know the width yet.
fn measure<V: 'static>(
    place: Rc<Cell<Bounds<Pixels>>>,
    cx: &Context<V>,
) -> impl IntoElement + use<V> {
    let view = cx.entity_id();
    canvas(
        move |bounds, window, cx| {
            if place.replace(bounds).size.width != bounds.size.width {
                // A view that is being drawn can't ask to be drawn again.
                window.defer(cx, move |_, cx| cx.notify(view));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// Runs a change on the view from a menu or a dialog.
pub(crate) fn act<V, F>(
    view: &WeakEntity<V>,
    run: F,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<V, F>
where
    V: 'static,
    F: Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
{
    let view = view.clone();
    move |_, window, cx| {
        // An error here means the view was closed.
        view.update(cx, |view, cx| run(view, window, cx)).ok();
    }
}

/// The rows of a database with everything that is worked out, and what a view
/// shows of them. Slow if there are many.
fn work_out(
    tables: Tables,
    query: Option<&Query>,
    only: Option<PageId>,
) -> (HashMap<PageId, WorkedOut>, ShownRows) {
    let rows = match only {
        Some(row) => tables.world().row(row).into_iter().collect(),
        None => tables.rows(),
    };
    let shown = query.map(|query| query.run(&rows)).unwrap_or_default();
    let worked_out = rows
        .into_iter()
        .filter(|row| !row.worked_out.is_empty())
        .map(|row| (row.page, row.worked_out))
        .collect();
    (worked_out, shown)
}

impl DatabaseView {
    pub(crate) fn new(
        library: Entity<Library>,
        page: PageId,
        place: Place,
        opener: Opener,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = library.read(cx).note(page).map(|note| note.title.clone());
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Untitled database")
                .default_value(title.unwrap_or_default())
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let view = library
            .read(cx)
            .schema(page)
            .and_then(|schema| schema.views.first())
            .map_or_else(ViewId::new, |view| view.id);
        let subscriptions = [
            cx.observe_in(&library, window, |this, _, window, cx| {
                this.update_name(window, cx);
                this.refresh(cx);
            }),
            cx.subscribe(&search, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.refresh(cx);
                }
            }),
            cx.subscribe_in(&name, window, |this, name, event, window, cx| match event {
                InputEvent::Change => {
                    let title = name.read(cx).value().to_string();
                    this.library
                        .update(cx, |library, cx| library.set_title(this.page, title, cx));
                }
                InputEvent::PressEnter { .. } => this.focus.focus(window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            }),
        ];
        let mut this = Self {
            library,
            page,
            place,
            opener,
            view,
            seen: None,
            shown: ShownRows::default(),
            shown_view: view,
            worked_out: HashMap::new(),
            opened: HashSet::new(),
            query: None,
            items: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            columns: Vec::new(),
            sideways: ScrollHandle::new(),
            cards_place: Rc::default(),
            cards_in_row: 1,
            excerpts: HashMap::new(),
            excerpts_load: None,
            name,
            search,
            is_searching: false,
            selected: None,
            anchor: None,
            pressed: None,
            marked: None,
            added: None,
            days: Days::default(),
            times: Times::default(),
            shown_version: 0,
            timeline: TimelineState::default(),
            chart: ChartState::default(),
            form: None,
            resizing: None,
            popup: None,
            shows_hidden: false,
            long_lanes: HashSet::new(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        this.refresh(cx);
        this
    }

    pub(crate) const fn page(&self) -> PageId {
        self.page
    }

    fn schema(&self, cx: &App) -> Option<Arc<Schema>> {
        self.library.read(cx).schema(self.page).cloned()
    }

    /// A row with everything that it shows.
    fn row(&self, page: PageId, cx: &App) -> Option<Row> {
        let mut row = self.library.read(cx).row(page)?;
        if let Some(worked_out) = self.worked_out.get(&page) {
            row.worked_out = worked_out.clone();
        }
        Some(row)
    }

    fn access(&self, cx: &App) -> Access {
        let library = self.library.read(cx);
        let is_deleted = |page| {
            library
                .note(page)
                .is_none_or(|note| note.deleted_at.is_some())
        };
        // The rows of a linked database are gone with the original.
        let rows = !is_deleted(self.page)
            && !is_deleted(library.source_of(self.page))
            && match self.place {
                Place::Row(row) => {
                    !is_deleted(row) && library.note(row).is_some_and(|note| !note.locked)
                }
                Place::Page | Place::Inline => true,
            };
        let schema = library.schema(self.page);
        let locked = schema.is_none_or(|schema| schema.locked);
        let views_locked = schema.is_none_or(|schema| schema.views_locked);
        Access {
            rows,
            properties: rows && !locked,
            views: rows && !locked && !views_locked,
        }
    }

    /// The name can change in another window.
    fn update_name(&self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self
            .library
            .read(cx)
            .note(self.page)
            .map(|note| &note.title);
        if let Some(title) = title.filter(|title| *self.name.read(cx).value() != ***title) {
            let title = title.clone();
            self.name
                .update(cx, |name, cx| name.set_value(title, window, cx));
        }
    }

    // What is shown

    /// Works out the rows again if something changed.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(schema) = self.schema(cx) else {
            return;
        };
        if self.library.read(cx).rows_state(self.page) == RowsState::NotLoaded {
            let page = self.page;
            self.library
                .update(cx, |library, cx| library.load_rows(page, cx));
        }
        if schema.view(self.view).is_none()
            && let Some(first) = schema.views.first()
        {
            self.view = first.id;
        }
        if self.query.is_some() {
            return;
        }
        let only = match self.place {
            Place::Row(row) => Some(row),
            Place::Page | Place::Inline => None,
        };
        let library = self.library.read(cx);
        let search = if self.is_searching {
            self.search.read(cx).value().trim().to_owned()
        } else {
            String::new()
        };
        let clock = clock();
        let version = library.database_version(self.page);
        let seen = (version, self.view, search.clone(), clock.today);
        if self.seen.as_ref() == Some(&seen) || library.rows_state(self.page) != RowsState::Ready {
            return;
        }
        self.seen = Some(seen);
        let mut tables = library.tables(self.page);
        if let Some(template) = only
            .and_then(|row| library.row(row))
            .filter(|row| row.values.is_template)
        {
            tables.include(template);
        }
        let view = self.view;
        let query = only.is_none().then_some(Query {
            schema,
            view,
            search,
            clock,
        });
        if tables.count() <= FEW_ROWS {
            let (worked_out, shown) = work_out(tables, query.as_ref(), only);
            self.worked_out = worked_out;
            return self.show(shown, view, cx);
        }
        let done = cx.background_spawn(async move { work_out(tables, query.as_ref(), only) });
        self.query = Some(cx.spawn(async move |this, cx| {
            let (worked_out, shown) = done.await;
            // An error here means the view was closed.
            this.update(cx, |this, cx| {
                this.query = None;
                this.worked_out = worked_out;
                this.show(shown, view, cx);
                // More may have changed since.
                this.refresh(cx);
            })
            .ok();
        }));
    }

    fn show(&mut self, shown: ShownRows, view: ViewId, cx: &mut Context<Self>) {
        let is_other_view = self.shown_view != view || self.items.is_empty();
        self.shown = shown;
        self.shown_view = view;
        self.shown_version += 1;
        self.keep_added(cx);
        if is_other_view {
            self.items.clear();
            self.columns.clear();
            self.list.reset(0);
        }
        self.build_items(cx);
        cx.notify();
    }

    fn keep_added(&mut self, cx: &App) {
        let Some((row, keys)) = self.added.clone() else {
            return;
        };
        let note = self.library.read(cx).note(row);
        let is_gone = note.is_none_or(|note| !note.is_listed());
        if is_gone || self.shown_rows().contains(&row) {
            return;
        }
        fn add(groups: &mut [ShownGroup], keys: &[GroupKey], row: PageId) {
            let index = groups
                .iter()
                .position(|one| one.key.as_ref() == keys.first());
            if let Some(group) = groups.get_mut(index.unwrap_or(0)) {
                group.rows.push(row);
                add(&mut group.inner, keys.get(1..).unwrap_or_default(), row);
            }
        }
        add(&mut self.shown.groups, &keys, row);
        self.shown.count += 1;
    }

    fn group_at(&self, at: At) -> Option<&ShownGroup> {
        let group = self.shown.groups.get(at.group)?;
        match at.inner {
            Some(inner) => group.inner.get(inner),
            None => Some(group),
        }
    }

    /// The keys of a group and of the one around it, the outer one first.
    fn keys_at(&self, at: At) -> Vec<GroupKey> {
        let outer = self.group_at(At::group(at.group));
        let inner = at.inner.and_then(|_| self.group_at(at));
        let groups = outer.into_iter().chain(inner);
        groups.filter_map(|group| group.key.clone()).collect()
    }

    /// Rows with the sub-items of those that are open.
    fn push_rows(&self, items: &mut Vec<Item>, at: At, rows: &[PageId], depth: u8) {
        for row in rows {
            let row = *row;
            items.push(Item::Row { at, row, depth });
            if self.opened.contains(&row) {
                let depth = depth.saturating_add(1);
                if let Some(children) = self.shown.children.get(&row) {
                    self.push_rows(items, at, children, depth);
                }
                items.push(Item::NewChild { parent: row, depth });
            }
        }
    }

    fn push_group(&self, items: &mut Vec<Item>, at: At, layout: Layout) {
        let Some(group) = self.group_at(at) else {
            return;
        };
        match layout {
            Layout::Gallery => {
                let firsts = (0..group.rows.len()).step_by(self.cards_in_row.max(1));
                items.extend(firsts.map(|first| Item::Cards { at, first }));
            }
            Layout::Table
            | Layout::List
            | Layout::Timeline
            | Layout::Board
            | Layout::Calendar
            | Layout::Chart
            | Layout::Form => self.push_rows(items, at, &group.rows, 0),
        }
        items.push(Item::New(at));
        if layout == Layout::Table && group.key.is_some() && !group.totals.is_empty() {
            items.push(Item::Totals(at));
        }
    }

    fn build_items(&mut self, cx: &App) {
        let Some(schema) = self.schema(cx) else {
            return;
        };
        let Some(view) = schema.view(self.shown_view) else {
            return;
        };
        let has_lanes = self.shown.groups.iter().any(|one| !one.inner.is_empty());
        if view.layout == Layout::Board && !has_lanes {
            return self.build_columns();
        }
        let is_closed = |grouping: &Option<tars_data::Grouping>, group: &ShownGroup| {
            let closed = grouping.as_ref().map(|grouping| &grouping.closed);
            closed.is_some_and(|closed| group.key.as_ref().is_some_and(|key| closed.contains(key)))
        };
        let mut items = Vec::with_capacity(self.shown.count + 2);
        if view.layout == Layout::Board {
            self.columns.clear();
            let lanes = self.shown.groups.first().map_or(0, |one| one.inner.len());
            items.extend((0..lanes).map(Item::Lane));
        } else {
            for (index, group) in self.shown.groups.iter().enumerate() {
                let at = At::group(index);
                if group.key.is_some() {
                    items.push(Item::Heading(at));
                    if is_closed(&view.grouping, group) {
                        continue;
                    }
                }
                if group.inner.is_empty() {
                    self.push_group(&mut items, at, view.layout);
                }
                for (inner, group) in group.inner.iter().enumerate() {
                    let at = At {
                        inner: Some(inner),
                        ..at
                    };
                    items.push(Item::Heading(at));
                    if !is_closed(&view.sub_grouping, group) {
                        self.push_group(&mut items, at, view.layout);
                    }
                }
            }
        }
        // Only what changed is measured again, so the place in the list stays.
        let old = &self.items;
        let same = |(a, b): &(&Item, &Item)| a == b;
        let start = old.iter().zip(&items).take_while(same).count();
        let left = old.len().min(items.len()) - start;
        let end = old
            .iter()
            .rev()
            .zip(items.iter().rev())
            .take(left)
            .take_while(same)
            .count();
        if self.list.item_count() == old.len() {
            self.list
                .splice(start..old.len() - end, items.len() - end - start);
        } else {
            self.list.reset(items.len());
        }
        self.items = items;
    }

    /// Shows the sub-items of a row, or hides them.
    fn toggle_row(&mut self, row: PageId, cx: &mut Context<Self>) {
        if !self.opened.remove(&row) {
            self.opened.insert(row);
        }
        self.build_items(cx);
        cx.notify();
    }

    fn build_columns(&mut self) {
        let groups = &self.shown.groups;
        self.columns.resize_with(groups.len(), || {
            ListState::new(0, ListAlignment::Top, px(300.))
        });
        for (list, group) in self.columns.iter().zip(groups) {
            let old = list.item_count();
            if old != group.rows.len() {
                let kept = old.min(group.rows.len());
                list.splice(kept..old, group.rows.len() - kept);
            }
        }
        self.items = groups
            .iter()
            .enumerate()
            .flat_map(|(group, one)| {
                one.rows.iter().map(move |row| Item::Row {
                    at: At::group(group),
                    row: *row,
                    depth: 0,
                })
            })
            .collect();
    }

    /// The rows in the order they are shown, with all sub-items.
    fn shown_rows(&self) -> Vec<PageId> {
        let mut rows = Vec::with_capacity(self.shown.count);
        let groups = self.shown.groups.iter().rev();
        let mut next: Vec<_> = groups.flat_map(|group| group.rows.iter().rev()).collect();
        while let Some(row) = next.pop() {
            rows.push(*row);
            let children = self.shown.children.get(row);
            next.extend(children.into_iter().flatten().rev());
        }
        rows
    }

    /// The row before or after another one.
    pub(crate) fn neighbour(&self, row: PageId, forward: bool) -> Option<PageId> {
        let rows = self.shown_rows();
        let index = rows.iter().position(|other| *other == row)?;
        let index = if forward {
            index + 1
        } else {
            index.checked_sub(1)?
        };
        rows.get(index).copied()
    }

    pub(crate) fn choose_view(&mut self, view: ViewId, cx: &mut Context<Self>) {
        if self.view != view {
            // The form belongs to the old view.
            self.save_form(cx);
            self.form = None;
            self.view = view;
            self.selected = None;
            self.anchor = None;
            self.added = None;
            self.popup = None;
            self.chart.leave();
            self.long_lanes.clear();
            self.sideways.set_offset(Point::default());
            self.refresh(cx);
        }
    }

    // Changes

    fn edit(&self, edit: Edit, cx: &mut Context<Self>) {
        let page = self.page;
        self.library
            .update(cx, |library, cx| library.edit_database(page, edit, cx));
    }

    fn change_schema<R>(
        &self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Schema) -> R,
    ) -> Option<R> {
        let page = self.page;
        self.library
            .update(cx, |library, cx| library.change_schema(page, cx, change))
    }

    fn change_view(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut View)) {
        let view = self.view;
        self.change_schema(cx, |schema| {
            if let Some(view) = schema.view_mut(view) {
                change(view);
            }
        });
    }

    pub(crate) fn open_row(
        &self,
        row: PageId,
        how: OpenIn,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let opener = self.opener.clone();
        let from = cx.weak_entity();
        // The page around this view may be busy right now.
        window.defer(cx, move |window, cx| {
            opener(OpenRow { row, how, from }, window, cx);
        });
    }

    fn open_in(&self, cx: &App) -> OpenIn {
        self.schema(cx)
            .and_then(|schema| Some(schema.view(self.view)?.open_in))
            .unwrap_or_default()
    }

    fn add_row(&mut self, new: NewRow<'_>, cx: &mut Context<Self>) -> Option<PageId> {
        let (page, view) = (self.page, self.view);
        let keys = new.groups.to_vec();
        let row = self
            .library
            .update(cx, |library, cx| library.add_row(page, view, new, cx));
        self.added = row.map(|row| (row, keys));
        row
    }

    fn layout(&self, cx: &App) -> Option<Layout> {
        Some(self.schema(cx)?.view(self.view)?.layout)
    }

    /// Adds a row, and starts typing its title in a table. Other layouts have
    /// no cells, so there the row opens.
    fn add_and_edit(&mut self, new: NewRow<'_>, window: &mut Window, cx: &mut Context<Self>) {
        // A template may have more than a title, which is worth seeing.
        let uses_template = matches!(new.template, Template::Is(_));
        let Some(row) = self.add_row(new, cx) else {
            return;
        };
        let title = self.schema(cx).and_then(|schema| Some(schema.title()?.id));
        let is_table = self.layout(cx) == Some(Layout::Table) && !uses_template;
        match title.filter(|_| is_table) {
            Some(title) => {
                // It has to be in the list before it can be scrolled to.
                self.refresh(cx);
                self.edit_cell(row, title, window, cx);
            }
            None => self.open_row(row, self.open_in(cx), window, cx),
        }
    }

    /// Adds a row under another one.
    fn add_child(&mut self, parent: PageId, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.schema(cx).and_then(|schema| schema.sub_items());
        let Some(items) = items else {
            return;
        };
        self.opened.insert(parent);
        let new = NewRow {
            cells: BTreeMap::from([(items.parent, Value::Pages(vec![parent]))]),
            ..NewRow::default()
        };
        self.add_and_edit(new, window, cx);
    }

    /// Deletes rows with everything under them.
    fn trash_rows(&self, rows: &[PageId], cx: &mut Context<Self>) {
        let trash = self.library.read(cx).rows_with_sub_items(rows);
        self.edit(
            Edit {
                trash,
                ..Edit::default()
            },
            cx,
        );
    }

    /// Puts a dragged row where another one is, or at the end of a group.
    fn drop_row(
        &self,
        dragged: &DraggedRow,
        target: Option<PageId>,
        groups: &[GroupKey],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if dragged.database != self.page || target == Some(dragged.row) {
            return;
        }
        let Some(schema) = self.schema(cx) else {
            return;
        };
        let Some(view) = schema.view(self.view) else {
            return;
        };
        let mut edit = Edit::default();
        let moves_group = groups != dragged.groups;
        let row = self.row(dragged.row, cx);
        let zone = clock().zone;
        let groupings = [&view.grouping, &view.sub_grouping].into_iter().flatten();
        for (index, (key, grouping)) in groups.iter().zip(groupings).enumerate() {
            let from = dragged.groups.get(index);
            let Some(property) = schema
                .property(grouping.property)
                .filter(|_| from != Some(key))
            else {
                continue;
            };
            let stored = |row: &Row| row.values.cells.get(&property.id).cloned();
            let old = row.as_ref().and_then(|row| {
                // A relation shows the titles of its pages, not what is stored.
                let is_relation = property.kind.relation().is_some();
                if is_relation {
                    stored(row)
                } else {
                    Some(row.cell(property, &zone)?.into_owned())
                }
            });
            let Some(value) = grouping.value_in(key, property, old.as_ref(), from) else {
                window.push_notification(
                    Notification::warning("Rows can't be moved into this group."),
                    cx,
                );
                return;
            };
            if property.is_title() {
                let title = value.map(|value| property.text(&value, dates::today()));
                edit.titles
                    .push((dragged.row, title.unwrap_or_default().into()));
            } else {
                edit.cells.push(CellChange {
                    row: dragged.row,
                    property: property.id,
                    value,
                });
            }
        }
        if !view.sorts.is_empty() {
            if !moves_group {
                window.push_notification(
                    Notification::warning("Remove the sorting to move rows by hand."),
                    cx,
                );
            }
        } else if let Some(target) = target {
            let mut order = self.library.read(cx).manual_order(self.page);
            let place =
                |order: &[(PageId, f64)], row| order.iter().position(|(one, _)| *one == row);
            let from = place(&order, dragged.row);
            let to = place(&order, target);
            order.retain(|(row, _)| *row != dragged.row);
            if let (Some(from), Some(to)) = (from, to)
                && let Some(index) = place(&order, target)
            {
                // It takes the place of the target, from whichever side.
                let index = index + usize::from(from < to && !moves_group);
                edit.positions = position_between(&order, index, &[dragged.row]);
            }
        }
        self.edit(edit, cx);
    }

    // The selected cell

    /// Clicking a cell ticks its box or opens its editor.
    fn click_cell(
        &mut self,
        row: PageId,
        property: PropertyId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_popup(window, cx);
        if window.modifiers().shift && self.selected.is_some() {
            self.focus.focus(window, cx);
            return self.extend_to(row, property, cx);
        }
        self.selected = Some((row, property));
        self.anchor = None;
        let schema = self.schema(cx);
        let is_button = schema
            .as_ref()
            .and_then(|schema| schema.property(property))
            .is_some_and(|property| property.kind.kind() == PropertyType::Button);
        if is_button {
            // Only the button itself does what it is for.
            self.focus.focus(window, cx);
        } else {
            self.edit_cell(row, property, window, cx);
        }
        cx.notify();
    }

    fn edit_cell(
        &mut self,
        row: PageId,
        property: PropertyId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = Some((row, property));
        self.show_selected(window, cx);
        self.focus.focus(window, cx);
        let Some(schema) = self.schema(cx).filter(|_| self.access(cx).rows) else {
            return;
        };
        let Some(property) = schema.property(property) else {
            return;
        };
        if property.kind.kind() == PropertyType::Checkbox {
            let is_checked = self
                .row(row, cx)
                .is_some_and(|row| row.values.cells.contains_key(&property.id));
            let value = (!is_checked).then_some(Value::Checked);
            let edit = self.edit_marked(row, property.id, value, cx);
            return self.edit(edit, cx);
        }
        if let PropertyKind::Button(button) = &property.kind {
            return self.press(row, button, window, cx);
        }
        if property
            .kind
            .relation()
            .is_some_and(|relation| relation.database.is_none())
        {
            // It has to lead somewhere first.
            return self.open_property(property.id, window.mouse_position(), window, cx);
        }
        let editor = CellEditor::open(self.library.clone(), self.page, row, property, window, cx);
        let Some(editor) = editor else {
            return;
        };
        let id = property.id;
        let closed = cx.subscribe_in(&editor, window, move |this, _, event, window, cx| {
            let after = match event {
                CellEvent::Closed(after) => after,
                CellEvent::Changed(_) => return,
                CellEvent::Open(page) => {
                    this.close_popup(window, cx);
                    return this.open_row(*page, OpenIn::Side, window, cx);
                }
            };
            this.popup = None;
            this.focus.focus(window, cx);
            this.copy_to_marked(row, id, cx);
            match after {
                After::Stay => {}
                After::Down => this.move_selection(0, 1, window, cx),
                After::Next => this.move_selection(1, 0, window, cx),
                After::Previous => this.move_selection(-1, 0, window, cx),
            }
            cx.notify();
        });
        self.popup = Some(Popup::Cell {
            editor,
            row,
            property: property.id,
            _closed: closed,
        });
        cx.notify();
    }

    /// Does what a button of a row is for.
    fn press(
        &self,
        row: PageId,
        button: &tars_data::Button,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.access(cx).rows {
            return;
        }
        let opener = self.opener.clone();
        let from = cx.weak_entity();
        let open = Rc::new(move |row, window: &mut Window, cx: &mut App| {
            let from = from.clone();
            let how = OpenIn::Side;
            opener(OpenRow { row, how, from }, window, cx);
        });
        let pressed = Pressed {
            library: self.library.clone(),
            row: Some(row),
            insert: None,
            open,
        };
        button_run::run(pressed, button.steps.clone(), window, cx);
    }

    fn show_selected(&self, window: &Window, cx: &Context<Self>) {
        self.show_selected_column(window, cx);
        if let Some((selected, _)) = self.selected
            && !self.items.is_empty()
            && self.columns.is_empty()
        {
            let is_it = |item: &Item| matches!(item, Item::Row { row, .. } if *row == selected);
            if let Some(index) = self.items.iter().position(is_it) {
                self.list.scroll_to_reveal_item(index);
            }
        }
    }

    /// The rows and properties that arrow keys move through.
    fn grid(&self, cx: &App) -> (Vec<PageId>, Vec<PropertyId>) {
        let Some(schema) = self.schema(cx) else {
            return (Vec::new(), Vec::new());
        };
        if let Place::Row(row) = self.place {
            let shown = self.page_properties(&schema, row, cx);
            return (
                vec![row],
                shown.iter().map(|property| property.id).collect(),
            );
        }
        let Some(view) = schema.view(self.view) else {
            return (Vec::new(), Vec::new());
        };
        let mut columns = schema.visible_columns(view);
        if view.layout == Layout::Timeline {
            // The table beside it only has the titles.
            columns.retain(|(_, property)| property.is_title());
        }
        let rows = self.items.iter().filter_map(|item| match item {
            Item::Row { row, .. } => Some(*row),
            Item::Heading(_)
            | Item::Cards { .. }
            | Item::Lane(_)
            | Item::New(_)
            | Item::NewChild { .. }
            | Item::Totals(_) => None,
        });
        (
            rows.collect(),
            columns.iter().map(|(column, _)| column.property).collect(),
        )
    }

    fn move_selection(
        &mut self,
        across: isize,
        down: isize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.anchor = None;
        self.move_selected(across, down, window, cx);
    }

    fn move_selected(
        &mut self,
        across: isize,
        down: isize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (rows, properties) = self.grid(cx);
        let Some((row, property)) = self.selected else {
            // The first arrow only gets to the first cell.
            if let (Some(row), Some(property)) = (rows.first(), properties.first()) {
                self.selected = Some((*row, *property));
                cx.notify();
            }
            return;
        };
        // The properties of one row are below each other.
        let (across, down) = match self.place {
            Place::Row(_) => (across + down, 0),
            Place::Page | Place::Inline => (across, down),
        };
        let moved = |index: Option<usize>, by: isize, count: usize| {
            let last = count.checked_sub(1)?;
            Some(index?.saturating_add_signed(by).min(last))
        };
        let row = moved(rows.iter().position(|one| *one == row), down, rows.len());
        let property = properties.iter().position(|one| *one == property);
        let property = moved(property, across, properties.len());
        if let (Some(row), Some(property)) = (row, property) {
            self.selected = Some((rows[row], properties[property]));
            self.show_selected(window, cx);
        }
        cx.notify();
    }

    // Popups

    /// Saves what is being typed, before the page goes away.
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        self.save_form(cx);
        match &self.popup {
            Some(Popup::Cell { editor, .. }) => {
                editor.clone().update(cx, |editor, cx| editor.save(cx));
                self.popup = None;
                cx.notify();
            }
            Some(Popup::Panel { .. }) => self.save_panel(cx),
            Some(Popup::Menu { .. }) | None => {}
        }
    }

    fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
        if self.popup.take().is_some() {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn open_menu(
        &mut self,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
        build: impl FnOnce(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu,
    ) {
        self.close_popup(window, cx);
        self.focus.focus(window, cx);
        let menu = PopupMenu::build(window, cx, |menu, window, cx| {
            let menu = menu.max_h(window.viewport_size().height * 0.9);
            build(menu, window, cx)
        });
        window.focus(&menu.focus_handle(cx), cx);
        let closed = cx.subscribe_in(&menu, window, |this, menu, _: &DismissEvent, window, cx| {
            this.popup = None;
            // Unless what was chosen has the focus now, such as a dialog.
            if menu.focus_handle(cx).contains_focused(window, cx) || window.focused(cx).is_none() {
                this.focus.focus(window, cx);
            }
            cx.notify();
        });
        self.popup = Some(Popup::Menu {
            menu,
            place,
            _closed: closed,
        });
        cx.notify();
    }

    /// Covers the window, so a click outside a popup only closes it.
    fn backdrop(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let size = window.viewport_size();
        let close = |button| {
            (
                button,
                cx.listener(|this: &mut Self, _: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.close_popup(window, cx);
                }),
            )
        };
        let (left, close_left) = close(MouseButton::Left);
        let (right, close_right) = close(MouseButton::Right);
        div()
            .w(size.width)
            .h(size.height)
            .occlude()
            .on_mouse_down(left, close_left)
            .on_mouse_down(right, close_right)
            .on_scroll(|_, _, cx| cx.stop_propagation())
    }

    fn popup_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let over = |child: AnyElement, place: Point<Pixels>| {
            anchored()
                .position(place)
                .snap_to_window_with_margin(px(8.))
                .child(child)
        };
        let layer = match self.popup.as_ref()? {
            Popup::Menu { menu, place, .. } => {
                deferred(over(menu.clone().into_any_element(), *place)).with_priority(POPUP)
            }
            // The editor itself is drawn in its cell.
            Popup::Cell { .. } => deferred(
                anchored()
                    .position(Point::default())
                    .child(self.backdrop(window, cx)),
            )
            .with_priority(BACKDROP),
            Popup::Panel { place, .. } => {
                let place = *place;
                let panel = self.render_panel(window, cx)?;
                let backdrop = self.backdrop(window, cx).child(over(panel, place));
                deferred(anchored().position(Point::default()).child(backdrop))
                    .with_priority(BACKDROP)
            }
        };
        Some(layer.into_any_element())
    }

    /// The editor of this cell, if it is open.
    fn editor_in(&self, row: PageId, property: PropertyId) -> Option<AnyElement> {
        match &self.popup {
            Some(Popup::Cell {
                editor,
                row: edited,
                property: column,
                ..
            }) if *edited == row && *column == property => Some(
                deferred(
                    anchored().snap_to_window_with_margin(px(8.)).child(
                        div()
                            .debug_selector(|| "cell-editor".into())
                            .child(editor.clone()),
                    ),
                )
                .with_priority(POPUP)
                .into_any_element(),
            ),
            Some(Popup::Cell { .. } | Popup::Menu { .. } | Popup::Panel { .. }) | None => None,
        }
    }

    /// Tells why there are no rows, and helps with it.
    fn no_source(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let library = self.library.read(cx);
        let source = library.source_of(self.page);
        let is_deleted = library.note(source)?.deleted_at.is_some();
        if source == self.page || !is_deleted {
            return None;
        }
        let row = gpui_component::h_flex()
            .px(gpui::rems(self.margin()))
            .py_2()
            .gap_2()
            .text_color(cx.theme().muted_foreground)
            .child("The original of this database is in Recently Deleted.")
            .child(
                Button::new("restore-source")
                    .small()
                    .label("Restore it")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.library
                            .update(cx, |library, cx| library.restore_note(source, cx));
                    })),
            );
        Some(row.into_any_element())
    }

    /// Whether keys are meant for the selected cell and not for a text field.
    fn has_keys(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        let has_keys = self.focus.is_focused(window);
        if !has_keys {
            cx.propagate();
        }
        has_keys
    }

    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let message = |text: &'static str| {
            div()
                .p_4()
                .text_sm()
                .text_color(muted)
                .child(text)
                .into_any_element()
        };
        let Some(schema) = self.schema(cx) else {
            return message("This database is gone.");
        };
        if let Place::Row(row) = self.place {
            return self.row_properties(row, &schema, window, cx);
        }
        match self.library.read(cx).rows_state(self.page) {
            RowsState::Failed => return message("This database could not be read."),
            RowsState::NotLoaded | RowsState::Loading => return div().into_any_element(),
            RowsState::Ready => {}
        }
        let Some(view) = schema.view(self.view) else {
            return div().into_any_element();
        };
        if self.shown_view != self.view {
            // Its rows are still being worked out.
            return div().flex_1().into_any_element();
        }
        if let Some(notice) = self.no_source(cx) {
            return notice;
        }
        match view.layout {
            Layout::Table => self.table(&schema, view, window, cx),
            Layout::Board => self.board(&schema, view, window, cx),
            Layout::List | Layout::Gallery => self.lines(&schema, view, window, cx),
            Layout::Calendar => self.calendar(&schema, view, window, cx),
            Layout::Timeline => self.timeline(&schema, view, window, cx),
            Layout::Chart => self.chart(view, window, cx),
            Layout::Form => self.form(&schema, view, window, cx),
        }
    }
}

impl Render for DatabaseView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_row = matches!(self.place, Place::Row(_));
        self.marked = self.marked_cells(cx);
        let toolbar = (!is_row).then(|| self.toolbar(window, cx));
        let body = self.body(window, cx);
        let popup = self.popup_layer(window, cx);
        v_flex()
            .map(|area| match self.place {
                Place::Page => area.size_full().min_h_0(),
                Place::Inline | Place::Row(_) => area.w_full(),
            })
            .id("database")
            .role(Role::Group)
            .aria_label("Database")
            .key_context(actions::DATABASE)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SelectUp, window, cx| {
                if this.has_keys(window, cx) {
                    this.move_selection(0, -1, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectDown, window, cx| {
                if this.has_keys(window, cx) {
                    this.move_selection(0, 1, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, window, cx| {
                if this.has_keys(window, cx) {
                    this.move_selection(-1, 0, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectRight, window, cx| {
                if this.has_keys(window, cx) {
                    this.move_selection(1, 0, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectNext, window, cx| {
                if !this.has_keys(window, cx) {
                    return;
                }
                if this.grid(cx).0.is_empty() {
                    // On to the next card, as there are no cells.
                    window.focus_next(cx);
                } else {
                    this.move_selection(1, 0, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectPrevious, window, cx| {
                if !this.has_keys(window, cx) {
                    return;
                }
                if this.selected.is_some() {
                    this.move_selection(-1, 0, window, cx);
                } else {
                    window.focus_prev(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ExtendUp, window, cx| {
                if this.has_keys(window, cx) {
                    this.extend_selection(0, -1, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ExtendDown, window, cx| {
                if this.has_keys(window, cx) {
                    this.extend_selection(0, 1, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ExtendLeft, window, cx| {
                if this.has_keys(window, cx) {
                    this.extend_selection(-1, 0, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ExtendRight, window, cx| {
                if this.has_keys(window, cx) {
                    this.extend_selection(1, 0, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PasteCells, window, cx| {
                if this.has_keys(window, cx) {
                    this.paste(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FillDown, window, cx| {
                if this.has_keys(window, cx) {
                    this.fill(true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FillRight, window, cx| {
                if this.has_keys(window, cx) {
                    this.fill(false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &EditCell, window, cx| {
                if this.has_keys(window, cx)
                    && let Some((row, property)) = this.selected
                {
                    this.edit_cell(row, property, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ClearCell, window, cx| {
                if this.has_keys(window, cx) {
                    this.clear_selected(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CopyCell, window, cx| {
                if this.has_keys(window, cx) {
                    this.copy_selected(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Unselect, window, cx| {
                // Escape goes on to what is around this once nothing is
                // selected.
                if this.has_keys(window, cx) {
                    this.anchor = None;
                    if this.selected.take().is_none() {
                        cx.propagate();
                    }
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &UndoEdit, window, cx| {
                if this.has_keys(window, cx) {
                    let page = this.page;
                    this.library
                        .update(cx, |library, cx| library.undo_in_database(page, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &RedoEdit, window, cx| {
                if this.has_keys(window, cx) {
                    let page = this.page;
                    this.library
                        .update(cx, |library, cx| library.redo_in_database(page, cx));
                }
            }))
            .when(self.resizing.is_some(), |area| {
                area.on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                    this.resize_column(event, window, cx);
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.finish_resizing(cx)),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.finish_resizing(cx)),
                )
            })
            .text_sm()
            .children(toolbar)
            .child(body)
            .children(popup)
    }
}
