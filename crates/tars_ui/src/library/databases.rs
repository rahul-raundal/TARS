//! Databases: pages whose rows are pages too.

use std::{
    collections::{BTreeMap, HashMap},
    mem,
    sync::Arc,
};

use gpui::{Context, Task};
use jiff::tz::TimeZone;
use tars_core::{NoteSummary, PageId, PropertyId, ViewId, now};
use tars_data::{
    CellChange, Clock, Conversion, Edit, GroupKey, Layout, LinkedEdit, Property, PropertyKind,
    PropertyType, Relation, Row, RowValues, Schema, Table, Value, World, WorldTable, convert,
    links_from_other_side, needed_databases, new_row_values, position_between, set_cells,
    shift_blocked, shown_source, with_sub_items, work_out_results,
};
use tars_store::StoredDatabase;

use super::Library;
use crate::dates;

type Cells = BTreeMap<PropertyId, Value>;

/// What a new row starts with, beside what its view needs.
#[derive(Debug, Default)]
pub(crate) struct NewRow<'a> {
    pub groups: &'a [GroupKey],
    /// Right before or after another row.
    pub beside: Option<(PageId, bool)>,
    pub template: Template,
    pub title: String,
    pub cells: Cells,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Template {
    /// The one that the user set for all new rows, if any.
    #[default]
    Usual,
    Blank,
    Is(PageId),
}

/// The most changes that can be undone in one database.
const UNDO_STEPS: usize = 200;

/// Templates have numbers from here on, so that they use up none.
const TEMPLATE_NUMBERS: u64 = 1 << 40;

pub(super) struct DatabaseState {
    /// Of another database if this one is linked to it, with its own views.
    table: Table,
    source: Option<PageId>,
    /// The databases that its values depend on, itself first.
    needed: Vec<PageId>,
    rows: RowsState,
    next_number: u64,
    /// Goes up with every change, so views know when to work out their rows.
    version: u64,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

/// Values are only read when a database is first shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowsState {
    NotLoaded,
    Loading,
    Ready,
    Failed,
}

impl DatabaseState {
    pub(super) fn new(stored: StoredDatabase) -> Self {
        Self {
            table: Table {
                schema: Arc::new(stored.schema),
                rows: HashMap::new(),
            },
            source: stored.source,
            needed: vec![stored.page],
            rows: RowsState::NotLoaded,
            next_number: stored.next_number,
            version: 0,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub(super) const fn source(&self) -> Option<PageId> {
        self.source
    }

    pub(super) const fn changed(&mut self) {
        self.version += 1;
    }
}

pub(crate) fn clock() -> Clock {
    Clock {
        now: now(),
        today: dates::today(),
        zone: TimeZone::system(),
    }
}

/// Everything that is needed to work out what a database shows.
pub(crate) struct Tables {
    database: PageId,
    tables: Vec<WorldTable>,
    clock: Clock,
}

impl Tables {
    /// Can take a while, so many rows are better read on another thread.
    pub(crate) fn rows(mut self) -> Vec<Row> {
        let database = self.database;
        let is_plain = |table: &WorldTable| {
            table.schema.live().all(|property| {
                property.kind.relation().is_none()
                    && !matches!(
                        property.kind.kind(),
                        PropertyType::Rollup | PropertyType::Formula
                    )
            })
        };
        if self.tables.len() == 1 && self.tables.iter().all(is_plain) {
            return self
                .tables
                .pop()
                .map(|table| table.rows)
                .unwrap_or_default();
        }
        World::new(self.tables, self.clock).rows_of(database)
    }

    pub(crate) fn count(&self) -> usize {
        self.tables.iter().map(|table| table.rows.len()).sum()
    }

    /// Adds a row that is not among the others, such as a template.
    pub(crate) fn include(&mut self, row: Row) {
        let mut tables = self.tables.iter_mut();
        if let Some(table) = tables.find(|table| table.database == self.database) {
            table.rows.push(row);
        }
    }

    pub(crate) fn world(self) -> World {
        World::new(self.tables, self.clock)
    }
}

impl Library {
    /// The database whose rows a database shows, which is mostly itself.
    pub(crate) fn source_of(&self, page: PageId) -> PageId {
        let database = self.databases.get(&page);
        database.and_then(|one| one.source).unwrap_or(page)
    }

    pub(crate) fn is_linked(&self, page: PageId) -> bool {
        self.source_of(page) != page
    }

    /// The properties of every database that has its own.
    pub(crate) fn schemas(&self) -> HashMap<PageId, Arc<Schema>> {
        self.databases
            .iter()
            .filter(|(_, database)| database.source.is_none())
            .map(|(page, database)| (*page, database.table.schema.clone()))
            .collect()
    }

    /// Databases by name, without linked ones.
    pub(crate) fn databases_titled(&self, typed: &str) -> Vec<&NoteSummary> {
        let typed = typed.trim().to_lowercase();
        let mut found: Vec<_> = self
            .databases
            .iter()
            .filter(|(_, database)| database.source.is_none())
            .filter_map(|(page, _)| self.note(*page))
            .filter(|note| note.is_listed())
            .filter(|note| note.display_title().to_lowercase().contains(&typed))
            .collect();
        found.sort_by_key(|note| std::cmp::Reverse(note.edited_at));
        found
    }

    /// Works out what depends on the properties of several databases. Needed
    /// after properties were changed anywhere.
    pub(super) fn refresh_schemas(&mut self, cx: Option<&mut Context<Self>>) {
        let mut schemas = self.schemas();
        work_out_results(&mut schemas);
        for (page, database) in &mut self.databases {
            if let Some(schema) = schemas.get(page) {
                if !Arc::ptr_eq(schema, &database.table.schema) {
                    database.table.schema = schema.clone();
                    database.version += 1;
                }
                database.needed = needed_databases(*page, &schemas);
            }
        }
        for database in self.databases.values_mut() {
            let Some(source) = database.source else {
                continue;
            };
            let old = &database.table.schema;
            let base = schemas.get(&source).cloned().unwrap_or_default();
            let new = base.with_views(&old.views, old.views_locked);
            if new != **old {
                database.table.schema = Arc::new(new);
                database.version += 1;
            }
            database.needed = needed_databases(source, &schemas);
        }
        // A new relation can lead to a database that was not read yet.
        if let Some(cx) = cx {
            let missing: Vec<_> = self
                .databases
                .iter()
                .filter(|(_, database)| database.rows == RowsState::Ready)
                .flat_map(|(_, database)| database.needed.clone())
                .collect();
            for page in missing {
                self.load_rows(page, cx);
            }
        }
    }

    pub(crate) fn is_database(&self, page: PageId) -> bool {
        self.databases.contains_key(&page)
    }

    /// The database that a page is a row of.
    pub(crate) fn database_of(&self, page: PageId) -> Option<PageId> {
        let parent = self.note(page)?.parent?;
        self.is_database(parent).then_some(parent)
    }

    pub(crate) fn is_row(&self, note: &NoteSummary) -> bool {
        note.parent.is_some_and(|parent| self.is_database(parent))
    }

    pub(crate) fn schema(&self, database: PageId) -> Option<&Arc<Schema>> {
        Some(&self.databases.get(&database)?.table.schema)
    }

    /// Of a database and everything that it needs.
    pub(crate) fn rows_state(&self, page: PageId) -> RowsState {
        let Some(database) = self.databases.get(&page) else {
            return RowsState::Failed;
        };
        let states = database.needed.iter();
        let states = states.map(|page| {
            let database = self.databases.get(page);
            database.map_or(RowsState::Failed, |database| database.rows)
        });
        let mut result = RowsState::Ready;
        for state in states {
            result = match (result, state) {
                (RowsState::Failed, _) | (_, RowsState::Failed) => RowsState::Failed,
                (RowsState::NotLoaded, _) | (_, RowsState::NotLoaded) => RowsState::NotLoaded,
                (RowsState::Loading, _) | (_, RowsState::Loading) => RowsState::Loading,
                (RowsState::Ready, RowsState::Ready) => RowsState::Ready,
            };
        }
        result
    }

    /// Changes whenever something that a database shows does.
    pub(crate) fn database_version(&self, page: PageId) -> u64 {
        let version = |page: &PageId| {
            let database = self.databases.get(page);
            database.map_or(0, |database| database.version)
        };
        let needed = self.databases.get(&page).map(|database| &database.needed);
        let needed = needed.into_iter().flatten().filter(|one| **one != page);
        version(&page) + needed.map(version).sum::<u64>()
    }

    /// Notes that something about a page changed, which its database shows.
    pub(super) fn touch_database_of(&mut self, page: PageId) {
        let parent = self.notes.get(&page).and_then(|note| note.parent);
        if let Some(database) = parent.and_then(|parent| self.databases.get_mut(&parent)) {
            database.changed();
        }
    }

    /// Reads the values of a database's rows, and of those that they depend on,
    /// if that hasn't happened yet.
    pub(crate) fn load_rows(&mut self, page: PageId, cx: &mut Context<Self>) {
        self.read_rows(&[page], cx).detach();
    }

    /// Like [`Self::load_rows`]. The task ends when everything is there.
    pub(crate) fn read_rows(&mut self, pages: &[PageId], cx: &mut Context<Self>) -> Task<()> {
        let mut needed: Vec<_> = pages
            .iter()
            .filter_map(|page| self.databases.get(page))
            .flat_map(|database| database.needed.clone())
            .collect();
        needed.sort_unstable();
        needed.dedup();
        let mut reading = Vec::new();
        for page in needed {
            let Some(database) = self.databases.get_mut(&page) else {
                continue;
            };
            // A linked database has no rows of its own.
            if database.rows == RowsState::Ready || database.source.is_some() {
                continue;
            }
            // Read again if it is being read, as this has to wait for it too.
            database.rows = RowsState::Loading;
            let rows = self.store.run(move |database| database.rows(page));
            reading.push((page, rows));
        }
        if reading.is_empty() {
            return Task::ready(());
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            for (page, rows) in reading {
                let rows = rows.await;
                // An error here only means the app is closing.
                this.update(cx, |this, cx| this.rows_read(page, rows, cx))
                    .ok();
            }
        })
    }

    fn rows_read(
        &mut self,
        page: PageId,
        rows: tars_store::Result<HashMap<PageId, Arc<RowValues>>>,
        cx: &mut Context<Self>,
    ) {
        let Some(database) = self.databases.get_mut(&page) else {
            return;
        };
        // What is here may be newer than what was read a second time.
        if database.rows == RowsState::Ready {
            return;
        }
        match rows {
            Ok(rows) => {
                database.table.rows = rows;
                database.rows = RowsState::Ready;
            }
            Err(error) => {
                tracing::error!(
                    error = &error as &dyn std::error::Error,
                    "could not read a database"
                );
                database.rows = RowsState::Failed;
            }
        }
        database.version += 1;
        cx.notify();
    }

    fn row_of(note: &NoteSummary, values: &Arc<RowValues>) -> Row {
        Row {
            page: note.id,
            title: note.title.as_str().into(),
            created_at: note.created_at,
            edited_at: note.edited_at,
            values: values.clone(),
            worked_out: Arc::default(),
        }
    }

    /// The rows that are not deleted, in no order and without templates. They
    /// only have what is stored.
    pub(crate) fn rows(&self, database: PageId) -> Vec<Row> {
        self.rows_and_templates(database, false)
    }

    fn rows_and_templates(&self, database: PageId, templates: bool) -> Vec<Row> {
        let database = self.source_of(database);
        let Some(table) = self.databases.get(&database).map(|one| &one.table) else {
            return Vec::new();
        };
        table
            .rows
            .iter()
            .filter(|(_, values)| values.is_template == templates)
            .filter_map(|(page, values)| Some((self.notes.get(page)?, values)))
            .filter(|(note, _)| note.parent == Some(database) && note.is_listed())
            .map(|(note, values)| Self::row_of(note, values))
            .collect()
    }

    /// What rows of a database can be made from, in the order they were made.
    pub(crate) fn templates(&self, database: PageId) -> Vec<PageId> {
        let mut rows = self.rows_and_templates(database, true);
        rows.sort_by_key(|row| row.values.number);
        rows.into_iter().map(|row| row.page).collect()
    }

    /// The template that new rows of a view start with.
    pub(crate) fn usual_template(&self, database: PageId, view: ViewId) -> Option<PageId> {
        let schema = self.schema(database)?;
        let of_view = schema.view(view).and_then(|view| view.template);
        let known = self.templates(database);
        let is_there = |template: &PageId| known.contains(template);
        of_view
            .filter(is_there)
            .or_else(|| schema.template.filter(is_there))
    }

    /// What is stored of one row.
    pub(crate) fn row(&self, page: PageId) -> Option<Row> {
        let note = self.note(page)?;
        let database = self.databases.get(&note.parent?)?;
        Some(Self::row_of(note, database.table.rows.get(&page)?))
    }

    /// Everything that a database needs to show its rows.
    pub(crate) fn tables(&self, page: PageId) -> Tables {
        let needed = self.databases.get(&page).map(|one| one.needed.clone());
        self.tables_of(self.source_of(page), &needed.unwrap_or_default())
    }

    fn tables_of(&self, database: PageId, needed: &[PageId]) -> Tables {
        let tables = needed.iter().filter_map(|page| {
            Some(WorldTable {
                database: *page,
                schema: self.schema(*page)?.clone(),
                rows: self.rows(*page),
            })
        });
        Tables {
            database,
            tables: tables.collect(),
            clock: clock(),
        }
    }

    /// Like [`Self::tables`], but without a database only the clock is known.
    pub(crate) fn tables_for(&self, page: Option<PageId>) -> Tables {
        match page {
            Some(page) => self.tables(page),
            None => self.tables_of(PageId::new(), &[]),
        }
    }

    /// Some databases with everything that they need.
    pub(crate) fn world_of(&self, databases: &[PageId]) -> World {
        let mut needed = Vec::new();
        for database in databases.iter().filter_map(|page| self.databases.get(page)) {
            for page in &database.needed {
                if !needed.contains(page) {
                    needed.push(*page);
                }
            }
        }
        let first = databases.first().copied().unwrap_or_else(PageId::new);
        self.tables_of(first, &needed).world()
    }

    // Changes

    /// Makes a change that can be undone.
    pub(crate) fn edit_database(&mut self, page: PageId, edit: Edit, cx: &mut Context<Self>) {
        let (page, mut edit) = self.for_source(page, edit);
        self.shift_dates(page, &mut edit);
        if edit.is_empty() {
            return;
        }
        let Some(undo) = self.apply_edit(page, &edit, cx) else {
            return;
        };
        for cell in &edit.cells {
            self.row_changed(cell.row, false, Some(cell.property), cx);
        }
        for (row, _) in &edit.titles {
            self.title_changed(*row, cx);
        }
        if let Some(database) = self.databases.get_mut(&page) {
            database.redo.clear();
            database.undo.push(undo);
            if database.undo.len() > UNDO_STEPS {
                database.undo.remove(0);
            }
        }
    }

    /// Turns a change of a linked database into one of its source.
    fn for_source(&self, page: PageId, mut edit: Edit) -> (PageId, Edit) {
        let source = self.source_of(page);
        if source == page {
            return (page, edit);
        }
        let old = self.databases.get(&source).map(|one| &one.table.schema);
        if let (Some(old), Some(new)) = (old, edit.schema.take()) {
            let mine = self.schema(page);
            let is_same = mine.is_some_and(|mine| {
                (&mine.views, mine.views_locked) == (&new.views, new.views_locked)
            });
            if !is_same {
                edit.linked = Some(LinkedEdit {
                    database: page,
                    views: new.views.as_slice().into(),
                    views_locked: new.views_locked,
                });
            }
            let mut schema = Schema {
                views: old.views.clone(),
                views_locked: old.views_locked,
                ..Schema::clone(&new)
            };
            schema.refit();
            if schema != **old {
                edit.schema = Some(Arc::new(schema));
            }
        }
        (source, edit)
    }

    /// Moves the dates of rows that wait for one whose date changes.
    fn shift_dates(&self, page: PageId, edit: &mut Edit) {
        let Some(table) = self.databases.get(&page).map(|one| &one.table) else {
            return;
        };
        let Some(dependencies) = table.schema.dependencies() else {
            return;
        };
        let date = |value: Option<&Value>| match value {
            Some(Value::Date(date)) => Some(*date),
            _ => None,
        };
        let is_edited: Vec<_> = edit
            .cells
            .iter()
            .filter(|cell| cell.property == dependencies.date)
            .map(|cell| cell.row)
            .collect();
        let mut shifted: Vec<CellChange> = Vec::new();
        for cell in &edit.cells {
            if cell.property != dependencies.date {
                continue;
            }
            let row = table.rows.get(&cell.row);
            let old = date(row.and_then(|row| row.cells.get(&cell.property)));
            for change in shift_blocked(table, cell.row, old, date(cell.value.as_ref())) {
                let is_known = shifted.iter().any(|known| known.row == change.row);
                if !is_edited.contains(&change.row) && !is_known {
                    shifted.push(change);
                }
            }
        }
        edit.cells.extend(shifted);
    }

    /// Changes properties and views. Returns what `change` returns.
    pub(crate) fn change_schema<R>(
        &mut self,
        page: PageId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Schema) -> R,
    ) -> Option<R> {
        let old = self.schema(page)?.clone();
        let mut schema = Schema::clone(&old);
        let result = change(&mut schema);
        if schema != *old {
            let edit = Edit {
                schema: Some(Arc::new(schema)),
                ..Edit::default()
            };
            self.edit_database(page, edit, cx);
        }
        Some(result)
    }

    pub(crate) fn undo_in_database(&mut self, page: PageId, cx: &mut Context<Self>) {
        let page = self.source_of(page);
        let edit = self
            .databases
            .get_mut(&page)
            .and_then(|database| database.undo.pop());
        if let Some(edit) = edit
            && let Some(redo) = self.apply_edit(page, &edit, cx)
            && let Some(database) = self.databases.get_mut(&page)
        {
            database.redo.push(redo);
        }
    }

    pub(crate) fn redo_in_database(&mut self, page: PageId, cx: &mut Context<Self>) {
        let page = self.source_of(page);
        let edit = self
            .databases
            .get_mut(&page)
            .and_then(|database| database.redo.pop());
        if let Some(edit) = edit
            && let Some(undo) = self.apply_edit(page, &edit, cx)
            && let Some(database) = self.databases.get_mut(&page)
        {
            database.undo.push(undo);
        }
    }

    /// Makes a change here and queues it for the disk. Returns its undo.
    fn apply_edit(&mut self, page: PageId, edit: &Edit, cx: &mut Context<Self>) -> Option<Edit> {
        let database = self.databases.get_mut(&page)?;
        let before = database.table.schema.clone();
        let mut undo = database.table.apply(edit);
        database.version += 1;
        // The links of rows are seen from other databases too.
        let mut cells = Vec::new();
        if !edit.cells.is_empty() {
            let is_ready = |one: &&mut DatabaseState| one.rows == RowsState::Ready;
            let tables = self.databases.values_mut().filter(is_ready);
            let mut tables: Vec<_> = tables.map(|one| &mut one.table).collect();
            (cells, undo.cells) = set_cells(&mut tables, &edit.cells);
            for cell in &cells {
                self.touch_database_of(cell.row);
            }
        }
        if let Some(linked) = &edit.linked
            && let Some(database) = self.databases.get_mut(&linked.database)
        {
            let schema = Arc::make_mut(&mut database.table.schema);
            undo.linked = Some(LinkedEdit {
                database: linked.database,
                views: mem::replace(&mut schema.views, linked.views.to_vec()).into(),
                views_locked: mem::replace(&mut schema.views_locked, linked.views_locked),
            });
            database.version += 1;
        }
        if undo.schema.as_ref().is_some_and(|old| {
            let new = self.schema(page);
            new.is_none_or(|new| {
                let of = |schema: &Schema| (schema.properties.clone(), schema.sub_items);
                of(new) != of(old)
            })
        }) {
            self.refresh_schemas(Some(cx));
        } else if undo.schema.is_some() || undo.linked.is_some() {
            self.refresh_linked(page);
        }
        let schema = self.schema(page)?.clone();
        let stored = Edit {
            // Not always the one in `edit`: see `Table::apply`.
            schema: undo.schema.is_some().then_some(schema),
            cells,
            linked: edit.linked.clone(),
            positions: edit.positions.clone(),
            ..Edit::default()
        };
        let time = now();
        let mut changed = Vec::new();
        for (row, title) in &edit.titles {
            if let Some(note) = self.notes.get_mut(row) {
                let old = mem::replace(&mut note.title, title.to_string());
                undo.titles.push((*row, old.into()));
                changed.push(*row);
            }
        }
        undo.titles.reverse();
        changed.extend(edit.cells.iter().map(|cell| cell.row));
        changed.push(page);
        changed.sort_unstable();
        changed.dedup();
        let notes: Vec<_> = changed
            .into_iter()
            .filter_map(|id| {
                let note = self.notes.get_mut(&id)?;
                note.edited_at = time;
                Some(note.clone())
            })
            .collect();
        self.write(cx, move |database| {
            database.save_edit(page, &before, &stored, &notes)
        });
        self.trash_notes(&edit.trash, cx);
        self.restore_notes(&edit.restore, cx);
        undo.restore.clone_from(&edit.trash);
        undo.trash.clone_from(&edit.restore);
        cx.notify();
        Some(undo)
    }

    /// Gives the databases that are linked to one its new settings.
    fn refresh_linked(&mut self, page: PageId) {
        let Some(base) = self.schema(page).cloned() else {
            return;
        };
        for database in self.databases.values_mut() {
            if database.source == Some(page) {
                let old = &database.table.schema;
                let new = base.with_views(&old.views, old.views_locked);
                database.table.schema = Arc::new(new);
                database.version += 1;
            }
        }
    }

    /// Tells the automations about it, if the page is a row.
    pub(super) fn title_changed(&mut self, row: PageId, cx: &Context<Self>) {
        let schema = self.database_of(row).and_then(|page| self.schema(page));
        let title = schema.and_then(|schema| schema.live().find(|one| one.is_title()));
        if let Some(title) = title.map(|title| title.id) {
            self.row_changed(row, false, Some(title), cx);
        }
    }

    /// Renames a page without opening it.
    pub(crate) fn set_title(&mut self, page: PageId, title: String, cx: &mut Context<Self>) {
        if self.note(page).is_some_and(|note| note.title != title) {
            self.change_note(page, cx, |note| {
                note.title = title;
                note.edited_at = now();
            });
            self.title_changed(page, cx);
        }
    }

    // New databases and rows

    /// Turns a page that has nothing on it into a database.
    pub(crate) fn turn_into_database(
        &mut self,
        page: PageId,
        schema: Schema,
        cx: &mut Context<Self>,
    ) {
        if self.is_database(page) || self.note(page).is_none() {
            return;
        }
        let stored = StoredDatabase {
            page,
            schema: schema.clone(),
            next_number: 1,
            source: None,
        };
        let mut state = DatabaseState::new(stored);
        state.rows = RowsState::Ready;
        self.databases.insert(page, state);
        self.write(cx, move |database| database.create_database(page, &schema));
        self.refresh_schemas(Some(cx));
        cx.notify();
    }

    /// Makes an empty page show the rows of another database.
    pub(crate) fn link_database(&mut self, page: PageId, source: PageId, cx: &mut Context<Self>) {
        let source = self.source_of(source);
        let Some(schema) = self.schema(source).filter(|_| !self.is_database(page)) else {
            return;
        };
        let mut schema = Schema::clone(schema);
        schema.views.clear();
        schema.views_locked = false;
        schema.add_view(Layout::Table);
        let views = schema.views.clone();
        let is_untitled = self.note(page).is_none_or(|note| note.title.is_empty());
        let title = self.note(source).filter(|_| is_untitled);
        let title = title.map(|note| note.title.clone());
        let stored = StoredDatabase {
            page,
            schema,
            next_number: 1,
            source: Some(source),
        };
        let mut state = DatabaseState::new(stored);
        state.rows = RowsState::Ready;
        self.databases.insert(page, state);
        self.write(cx, move |database| {
            database.link_database(page, source, &views, false)
        });
        if let Some(title) = title {
            self.set_title(page, title, cx);
        }
        self.refresh_schemas(Some(cx));
        self.load_rows(page, cx);
        cx.notify();
    }

    /// Makes a database from lines of text. The first of each is the title.
    pub(crate) fn fill_database(
        &mut self,
        page: PageId,
        names: &[String],
        lines: Vec<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        let mut schema = Schema::new(Layout::Table);
        schema.properties.truncate(1);
        let mut columns = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let name = name.trim();
            if index == 0 {
                if let Some(title) = schema.properties.first_mut()
                    && !name.is_empty()
                {
                    title.name = name.into();
                }
                continue;
            }
            let id = schema.add_property(PropertyType::Text);
            if !name.is_empty() {
                let name = schema.free_name(name);
                if let Some(property) = schema.property_mut(id) {
                    property.name = name;
                }
            }
            columns.push(id);
        }
        self.turn_into_database(page, schema, cx);
        let rows = lines.into_iter().map(|line| {
            let mut line = line.into_iter();
            let title = line.next().unwrap_or_default();
            let cells = columns
                .iter()
                .zip(line)
                .filter(|(_, text)| !text.trim().is_empty())
                .map(|(id, text)| (*id, Value::Text(text.into())))
                .collect();
            (title, cells)
        });
        self.insert_rows(page, rows.collect(), None, cx);
    }

    /// Adds rows at the end, or at a place in the order without sorting.
    pub(super) fn insert_rows(
        &mut self,
        page: PageId,
        new: Vec<(String, Cells)>,
        beside: Option<(PageId, bool)>,
        cx: &mut Context<Self>,
    ) -> Vec<PageId> {
        self.insert_as(page, new, beside, false, cx)
    }

    fn insert_as(
        &mut self,
        page: PageId,
        new: Vec<(String, Cells)>,
        beside: Option<(PageId, bool)>,
        is_template: bool,
        cx: &mut Context<Self>,
    ) -> Vec<PageId> {
        let page = self.source_of(page);
        let mut order = Vec::new();
        if beside.is_some() {
            order = self.manual_order(page);
        }
        let last_template = self
            .databases
            .get(&page)
            .and_then(|one| one.table.rows.values().map(|row| row.number).max())
            .unwrap_or_default()
            .max(TEMPLATE_NUMBERS);
        let Some(database) = self
            .databases
            .get_mut(&page)
            .filter(|database| database.rows == RowsState::Ready)
        else {
            return Vec::new();
        };
        let schema = database.table.schema.clone();
        let is_relation = |id: &PropertyId| {
            let property = schema.property(*id);
            property.is_some_and(|property| property.kind.relation().is_some())
        };
        let mut position = database.table.next_position();
        let mut number = if is_template {
            last_template + 1
        } else {
            database.next_number
        };
        let mut rows: Vec<_> = Vec::with_capacity(new.len());
        let mut links = Vec::new();
        for (title, mut cells) in new {
            let note = NoteSummary {
                title,
                parent: Some(page),
                is_template,
                ..NoteSummary::new(None)
            };
            // Links are made afterwards, as the other side has to know of them.
            // Nothing leads to a template, so its own are only stored.
            if !is_template {
                let found = cells.extract_if(.., |id, _| is_relation(id));
                links.extend(found.map(|(property, value)| CellChange {
                    row: note.id,
                    property,
                    value: Some(value),
                }));
            }
            let values = RowValues {
                number,
                position,
                is_template,
                cells,
            };
            number += 1;
            position += 1.;
            rows.push((note, values));
        }
        if !is_template {
            database.next_number = number;
        }
        let ids: Vec<_> = rows.iter().map(|(note, _)| note.id).collect();
        let mut moved = Vec::new();
        if let Some((beside, after)) = beside
            && let Some(index) = order.iter().position(|(row, _)| *row == beside)
        {
            moved = position_between(&order, index + usize::from(after), &ids);
        }
        database.version += 1;
        for (note, values) in &rows {
            let values = Arc::new(values.clone());
            database.table.rows.insert(note.id, values);
            self.notes.insert(note.id, note.clone());
        }
        self.write(cx, move |database| database.add_rows(page, &rows));
        let edit = Edit {
            cells: links,
            positions: moved,
            ..Edit::default()
        };
        if !edit.is_empty() {
            self.apply_edit(page, &edit, cx);
        }
        cx.notify();
        ids
    }

    /// Every row that is not deleted, in the order without sorting.
    pub(crate) fn manual_order(&self, database: PageId) -> Vec<(PageId, f64)> {
        let mut order: Vec<_> = self
            .rows(database)
            .into_iter()
            .map(|row| (row.page, row.values.position))
            .collect();
        order.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        order
    }

    /// Adds a row that the view shows, in the groups where it was made.
    pub(crate) fn add_row(
        &mut self,
        page: PageId,
        view: ViewId,
        new: NewRow<'_>,
        cx: &mut Context<Self>,
    ) -> Option<PageId> {
        let (title, mut cells) = new_row_values(self.schema(page)?, view, new.groups, &clock());
        let mut title = title.map(|title| title.to_string()).unwrap_or_default();
        let template = match new.template {
            Template::Usual => self.usual_template(page, view),
            Template::Blank => None,
            Template::Is(template) => Some(template),
        };
        if let Some(template) = template.and_then(|template| self.row(template)) {
            if title.is_empty() {
                title = template.title.to_string();
            }
            // What the view needs comes first, or the row would not be in it.
            for (property, value) in &template.values.cells {
                cells.entry(*property).or_insert_with(|| value.clone());
            }
        }
        cells.extend(new.cells);
        if !new.title.is_empty() {
            title = new.title;
        }
        let added = self.insert_rows(page, vec![(title, cells)], new.beside, cx);
        self.can_undo_adding(page, &added);
        let row = added.first().copied()?;
        if let Some(template) = template {
            self.copy_page(template, row, cx);
        }
        self.row_changed(row, true, None, cx);
        Some(row)
    }

    /// Adds an empty template for rows, or one that is a copy of a row.
    pub(crate) fn add_template(
        &mut self,
        database: PageId,
        like: Option<PageId>,
        cx: &mut Context<Self>,
    ) -> Option<PageId> {
        let row = like.and_then(|row| self.row(row));
        let (title, cells) = row.map_or_else(Default::default, |row| {
            (row.title.to_string(), row.values.cells.clone())
        });
        let added = self.insert_as(database, vec![(title, cells)], None, true, cx);
        let template = added.first().copied()?;
        if let Some(like) = like {
            self.copy_page(like, template, cx);
        }
        Some(template)
    }

    /// Rows with everything that goes with them when they are deleted.
    pub(crate) fn rows_with_sub_items(&self, rows: &[PageId]) -> Vec<PageId> {
        let mut found: Vec<PageId> = Vec::new();
        for row in rows {
            let table = self
                .database_of(*row)
                .and_then(|database| self.databases.get(&database))
                .map(|database| &database.table);
            let all = table.map_or_else(|| vec![*row], |table| with_sub_items(table, *row));
            for row in all {
                let is_there = self.note(row).is_some_and(|note| note.deleted_at.is_none());
                if is_there && !found.contains(&row) {
                    found.push(row);
                }
            }
        }
        found
    }

    pub(super) fn can_undo_adding(&mut self, page: PageId, rows: &[PageId]) {
        let page = self.source_of(page);
        if let Some(database) = self.databases.get_mut(&page)
            && !rows.is_empty()
        {
            database.redo.clear();
            database.undo.push(Edit {
                trash: rows.to_vec(),
                ..Edit::default()
            });
        }
    }

    /// Copies a row with its values, its page and its sub-items, right below it.
    pub(crate) fn duplicate_row(&mut self, row: PageId, cx: &mut Context<Self>) -> Option<PageId> {
        let page = self.database_of(row)?;
        if self.note(row)?.is_template {
            return self.add_template(page, Some(row), cx);
        }
        let schema = self.schema(page)?.clone();
        let items = schema.sub_items();
        let schemas = self.schemas();
        // A link that the other side can have only once would leave the original.
        let can_copy = |id: PropertyId| {
            // A property that was deleted should not come back with the copy only.
            let Some(property) = schema.property(id) else {
                return false;
            };
            let relation = property.kind.relation();
            let other = relation.and_then(|one| schemas.get(&one.database?)?.property(one.other?));
            !other.is_some_and(|other| other.kind.relation().is_some_and(|one| one.one))
        };
        let rows = self.rows_with_sub_items(&[row]);
        let mut copies: HashMap<PageId, PageId> = HashMap::new();
        for old in &rows {
            let stored = self.row(*old)?;
            let mut cells = stored.values.cells.clone();
            cells.retain(|id, _| can_copy(*id));
            if let Some(items) = items
                && let Some(Value::Pages(parents)) = cells.get_mut(&items.parent)
            {
                for parent in parents {
                    *parent = copies.get(parent).copied().unwrap_or(*parent);
                }
            }
            let new = vec![(stored.title.to_string(), cells)];
            let added = self.insert_rows(page, new, Some((*rows.last()?, true)), cx);
            let copy = *added.first()?;
            self.copy_page(*old, copy, cx);
            copies.insert(*old, copy);
        }
        let added: Vec<_> = rows.iter().map(|row| copies[row]).collect();
        self.can_undo_adding(page, &added);
        added.first().copied()
    }

    /// Copies the properties, views and rows of a database to a new page.
    pub(super) fn copy_database(&mut self, from: PageId, to: PageId, cx: &mut Context<Self>) {
        let Some(old) = self.schema(from).cloned() else {
            return;
        };
        if self.is_linked(from) {
            self.link_database(to, from, cx);
            self.change_schema(to, cx, |schema| {
                schema.views.clone_from(&old.views);
                for view in &mut schema.views {
                    view.id = ViewId::new();
                }
            });
            return;
        }
        let (schema, ids) = old.copied(from, to);
        self.turn_into_database(to, schema, cx);
        let is_ready = self.databases.get(&from).map(|one| one.rows) == Some(RowsState::Ready);
        if !is_ready {
            // Its values are still on the disk, so they are read first.
            let rows = self.store.run(move |database| database.rows(from));
            cx.spawn(async move |this, cx| {
                let rows = rows.await;
                // An error here only means the app is closing.
                this.update(cx, |this, cx| match rows {
                    Ok(rows) => this.copy_rows(from, to, &rows, &ids, cx),
                    Err(error) => Self::save_failed(&error, cx),
                })
                .ok();
            })
            .detach();
            return;
        }
        let rows = self.databases.get(&from).map(|one| one.table.rows.clone());
        self.copy_rows(from, to, &rows.unwrap_or_default(), &ids, cx);
    }

    fn copy_rows(
        &mut self,
        from: PageId,
        to: PageId,
        rows: &HashMap<PageId, Arc<RowValues>>,
        ids: &HashMap<PropertyId, PropertyId>,
        cx: &mut Context<Self>,
    ) {
        let mut old: Vec<_> = rows
            .iter()
            .filter_map(|(page, values)| Some((self.notes.get(page)?, values)))
            .filter(|(note, values)| {
                let is_there = note.parent == Some(from) && note.deleted_at.is_none();
                is_there && !values.is_template
            })
            .collect();
        old.sort_by(|(_, a), (_, b)| a.position.total_cmp(&b.position));
        let pages: Vec<_> = old.iter().map(|(note, _)| note.id).collect();
        let new = old.into_iter().map(|(note, values)| {
            let cells = values.cells.iter();
            let cells = cells.filter_map(|(id, value)| Some((*ids.get(id)?, value.clone())));
            (note.title.clone(), cells.collect::<Cells>())
        });
        let mut new: Vec<_> = new.collect();
        // Links between the rows are made when their copies are there.
        let schema = self.schema(to).cloned().unwrap_or_default();
        let is_own = |id: &PropertyId| {
            let property = schema.property(*id);
            let relation = property.and_then(|property| property.kind.relation());
            relation.is_some_and(|relation| relation.database == Some(to))
        };
        let links: Vec<Vec<_>> = new
            .iter_mut()
            .map(|(_, cells)| cells.extract_if(.., |id, _| is_own(id)).collect())
            .collect();
        let copies = self.insert_rows(to, new, None, cx);
        let copy_of: HashMap<_, _> = pages.iter().copied().zip(copies.iter().copied()).collect();
        let mut edit = Edit::default();
        for (row, links) in copies.iter().zip(links) {
            for (property, value) in links {
                let Value::Pages(old) = value else {
                    continue;
                };
                let new = old.iter().filter_map(|page| copy_of.get(page).copied());
                edit.cells.push(CellChange {
                    row: *row,
                    property,
                    value: Some(Value::Pages(new.collect())),
                });
            }
        }
        if !edit.is_empty() {
            self.apply_edit(to, &edit, cx);
        }
        for (page, copy) in copy_of {
            self.copy_page(page, copy, cx);
        }
    }

    /// Works out what changing the kind of a property would do.
    pub(crate) fn conversion(
        &self,
        database: PageId,
        property: PropertyId,
        to: PropertyType,
    ) -> Option<Conversion> {
        let database = self.source_of(database);
        let schema = self.schema(database)?;
        // Deleted rows can come back, so they change too.
        let rows: Vec<_> = self
            .databases
            .get(&database)?
            .table
            .rows
            .iter()
            .filter_map(|(page, values)| Some(Self::row_of(self.notes.get(page)?, values)))
            .collect();
        convert(schema, &rows, property, to, &clock())
    }

    // Relations

    /// Changes where a relation leads and whether the other database shows it
    /// too. `name` is what it is called there.
    pub(crate) fn set_relation(
        &mut self,
        page: PageId,
        id: PropertyId,
        target: PageId,
        both_ways: bool,
        one: bool,
        cx: &mut Context<Self>,
    ) {
        let page = self.source_of(page);
        let old = self.schema(page).and_then(|schema| schema.property(id));
        let Some(old) = old.and_then(|property| property.kind.relation()).cloned() else {
            return;
        };
        let is_moved = old.database != Some(target);
        let is_own = target == page;
        let had_other = old.other.filter(|other| *other != id && !is_moved);
        let other = match (is_own, both_ways) {
            // One property that works in both directions.
            (true, false) => Some(id),
            (false, false) => None,
            (_, true) => Some(had_other.unwrap_or_else(PropertyId::new)),
        };
        let name = self.note(page).map(|note| note.display_title().to_owned());
        let mut changes = Vec::new();
        if is_moved {
            // The old links lead to rows of another database.
            let table = self.databases.get(&page).map(|one| &one.table);
            let rows = table.into_iter().flat_map(|table| &table.rows);
            let rows = rows.filter(|(_, values)| values.cells.contains_key(&id));
            changes.extend(rows.map(|(row, _)| CellChange {
                row: *row,
                property: id,
                value: None,
            }));
        }
        if !changes.is_empty() {
            let edit = Edit {
                cells: changes,
                ..Edit::default()
            };
            self.edit_database(page, edit, cx);
        }
        // The property that is not wanted on the other side any more.
        let gone = old
            .other
            .filter(|gone| *gone != id && Some(*gone) != other)
            .zip(old.database);
        if let Some((gone, database)) = gone {
            self.change_schema(database, cx, |schema| schema.delete_property(gone, now()));
        }
        let new = Relation {
            database: Some(target),
            other,
            one,
        };
        let back = other.filter(|other| *other != id && had_other.is_none());
        let add_back = |schema: &mut Schema| {
            if let Some(back) = back {
                let name = name.as_deref().filter(|_| !is_own);
                let kind = PropertyKind::Relation(Relation {
                    database: Some(page),
                    other: Some(id),
                    one: false,
                });
                let name = schema.free_name(name.unwrap_or("Related to this"));
                let mut property = Property::new(name, kind);
                property.id = back;
                schema.insert(property);
            }
        };
        if back.is_some() && !is_own {
            self.change_schema(target, cx, add_back);
        }
        self.change_schema(page, cx, |schema| {
            if let Some(property) = schema.property_mut(id) {
                property.kind = PropertyKind::Relation(new);
            }
            if is_own {
                add_back(schema);
            }
        });
        // Links that were already there show up on the other side.
        if let Some(back) = back {
            self.sync_relation(target, back, cx);
        }
    }

    /// Brings one side of a relation in line with the other.
    pub(crate) fn sync_relation(
        &mut self,
        page: PageId,
        property: PropertyId,
        cx: &mut Context<Self>,
    ) {
        let page = self.source_of(page);
        let ready = self
            .databases
            .values()
            .filter(|one| one.rows == RowsState::Ready);
        let tables: Vec<_> = ready.map(|one| &one.table).collect();
        let cells = links_from_other_side(&tables, property);
        if !cells.is_empty() {
            let edit = Edit {
                cells,
                ..Edit::default()
            };
            self.apply_edit(page, &edit, cx);
        }
    }

    pub(crate) fn restore_property(
        &mut self,
        page: PageId,
        property: PropertyId,
        cx: &mut Context<Self>,
    ) {
        self.change_schema(page, cx, |schema| schema.restore_property(property));
        self.sync_relation(page, property, cx);
    }

    /// Fits a formula to the names that its properties have now.
    pub(crate) fn shown_formula(&self, stored: &str) -> String {
        shown_source(stored, &self.schemas())
    }
}
