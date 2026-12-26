//! Databases: pages whose rows are pages too.

use std::{
    collections::{BTreeMap, HashMap},
    mem,
    sync::Arc,
};

use gpui::Context;
use jiff::tz::TimeZone;
use tars_core::{NoteSummary, PageId, now};
use tars_data::{
    Clock, Conversion, Edit, GroupKey, Layout, PropertyType, Row, RowValues, Schema, Table, Value,
    convert, new_row_values, position_between,
};
use tars_store::StoredDatabase;

use super::Library;
use crate::dates;

/// The most changes that can be undone in one database.
const UNDO_STEPS: usize = 200;

pub(super) struct DatabaseState {
    table: Table,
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
            rows: RowsState::NotLoaded,
            next_number: stored.next_number,
            version: 0,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub(super) const fn changed(&mut self) {
        self.version += 1;
    }
}

pub(crate) fn clock() -> Clock {
    Clock {
        today: dates::today(),
        zone: TimeZone::system(),
    }
}

impl Library {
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

    pub(crate) fn rows_state(&self, database: PageId) -> RowsState {
        self.databases
            .get(&database)
            .map_or(RowsState::Failed, |database| database.rows)
    }

    pub(crate) fn database_version(&self, database: PageId) -> u64 {
        self.databases
            .get(&database)
            .map_or(0, |database| database.version)
    }

    /// Notes that something about a page changed, which its database shows.
    pub(super) fn touch_database_of(&mut self, page: PageId) {
        let parent = self.notes.get(&page).and_then(|note| note.parent);
        if let Some(database) = parent.and_then(|parent| self.databases.get_mut(&parent)) {
            database.changed();
        }
    }

    /// Reads the values of a database's rows if that hasn't happened yet.
    pub(crate) fn load_rows(&mut self, page: PageId, cx: &mut Context<Self>) {
        let Some(database) = self.databases.get_mut(&page) else {
            return;
        };
        if matches!(database.rows, RowsState::Loading | RowsState::Ready) {
            return;
        }
        database.rows = RowsState::Loading;
        let rows = self.store.run(move |database| database.rows(page));
        cx.spawn(async move |this, cx| {
            let rows = rows.await;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| {
                let Some(database) = this.databases.get_mut(&page) else {
                    return;
                };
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
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn row_of(note: &NoteSummary, values: &Arc<RowValues>) -> Row {
        Row {
            page: note.id,
            title: note.title.as_str().into(),
            created_at: note.created_at,
            edited_at: note.edited_at,
            values: values.clone(),
        }
    }

    /// The rows that are not deleted, in no order.
    pub(crate) fn rows(&self, database: PageId) -> Vec<Row> {
        let Some(table) = self.databases.get(&database).map(|one| &one.table) else {
            return Vec::new();
        };
        table
            .rows
            .iter()
            .filter_map(|(page, values)| Some((self.notes.get(page)?, values)))
            .filter(|(note, _)| note.parent == Some(database) && note.deleted_at.is_none())
            .map(|(note, values)| Self::row_of(note, values))
            .collect()
    }

    pub(crate) fn row(&self, page: PageId) -> Option<Row> {
        let note = self.note(page)?;
        let database = self.databases.get(&note.parent?)?;
        Some(Self::row_of(note, database.table.rows.get(&page)?))
    }

    // Changes

    /// Makes a change that can be undone.
    pub(crate) fn edit_database(&mut self, page: PageId, edit: Edit, cx: &mut Context<Self>) {
        if edit.is_empty() {
            return;
        }
        let Some(undo) = self.apply_edit(page, &edit, cx) else {
            return;
        };
        if let Some(database) = self.databases.get_mut(&page) {
            database.redo.clear();
            database.undo.push(undo);
            if database.undo.len() > UNDO_STEPS {
                database.undo.remove(0);
            }
        }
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
        let stored = Edit {
            // Not always the one in `edit`: see `Table::apply`.
            schema: undo.schema.is_some().then(|| database.table.schema.clone()),
            cells: edit.cells.clone(),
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

    /// Renames a page without opening it.
    pub(crate) fn set_title(&mut self, page: PageId, title: String, cx: &mut Context<Self>) {
        if self.note(page).is_some_and(|note| note.title != title) {
            self.change_note(page, cx, |note| {
                note.title = title;
                note.edited_at = now();
            });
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
        };
        let mut state = DatabaseState::new(stored);
        state.rows = RowsState::Ready;
        self.databases.insert(page, state);
        self.write(cx, move |database| database.create_database(page, &schema));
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
    fn insert_rows(
        &mut self,
        page: PageId,
        new: Vec<(String, BTreeMap<tars_core::PropertyId, Value>)>,
        beside: Option<(PageId, bool)>,
        cx: &mut Context<Self>,
    ) -> Vec<PageId> {
        let mut order = Vec::new();
        if beside.is_some() {
            order = self.manual_order(page);
        }
        let Some(database) = self
            .databases
            .get_mut(&page)
            .filter(|database| database.rows == RowsState::Ready)
        else {
            return Vec::new();
        };
        let mut position = database.table.next_position();
        let mut rows: Vec<_> = Vec::with_capacity(new.len());
        for (title, cells) in new {
            let note = NoteSummary {
                title,
                parent: Some(page),
                ..NoteSummary::new(None)
            };
            let values = RowValues {
                number: database.next_number,
                position,
                cells,
            };
            database.next_number += 1;
            position += 1.;
            rows.push((note, values));
        }
        let ids: Vec<_> = rows.iter().map(|(note, _)| note.id).collect();
        let mut moved = Vec::new();
        if let Some((beside, after)) = beside
            && let Some(index) = order.iter().position(|(row, _)| *row == beside)
        {
            moved = position_between(&order, index + usize::from(after), &ids);
        }
        for (note, values) in &rows {
            let values = Arc::new(values.clone());
            database.table.rows.insert(note.id, values);
            self.notes.insert(note.id, note.clone());
        }
        self.write(cx, move |database| database.add_rows(page, &rows));
        if moved.is_empty() {
            if let Some(database) = self.databases.get_mut(&page) {
                database.version += 1;
            }
        } else {
            let edit = Edit {
                positions: moved,
                ..Edit::default()
            };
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

    /// Adds a row that the view shows, in the group where it was made.
    pub(crate) fn add_row(
        &mut self,
        page: PageId,
        view: tars_core::ViewId,
        group: Option<&GroupKey>,
        beside: Option<(PageId, bool)>,
        cx: &mut Context<Self>,
    ) -> Option<PageId> {
        let (title, cells) = new_row_values(self.schema(page)?, view, group, &clock());
        let title = title.map(|title| title.to_string()).unwrap_or_default();
        let added = self.insert_rows(page, vec![(title, cells)], beside, cx);
        self.can_undo_adding(page, &added);
        added.first().copied()
    }

    fn can_undo_adding(&mut self, page: PageId, rows: &[PageId]) {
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

    /// Copies a row with its values and its page, right below it.
    pub(crate) fn duplicate_row(&mut self, row: PageId, cx: &mut Context<Self>) -> Option<PageId> {
        let page = self.database_of(row)?;
        let mut cells = self.row(row)?.values.cells.clone();
        // A property that was deleted should not come back with the copy only.
        let schema = self.schema(page)?.clone();
        cells.retain(|property, _| schema.property(*property).is_some());
        let title = self.note(row)?.title.clone();
        let added = self.insert_rows(page, vec![(title, cells)], Some((row, true)), cx);
        self.can_undo_adding(page, &added);
        let copy = *added.first()?;
        self.copy_page(row, copy, cx);
        Some(copy)
    }

    /// Copies the properties, views and rows of a database to a new page.
    pub(super) fn copy_database(&mut self, from: PageId, to: PageId, cx: &mut Context<Self>) {
        let Some(old) = self.schema(from).cloned() else {
            return;
        };
        let (schema, ids) = old.copied();
        self.turn_into_database(to, schema, cx);
        if self.rows_state(from) != RowsState::Ready {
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
        ids: &HashMap<tars_core::PropertyId, tars_core::PropertyId>,
        cx: &mut Context<Self>,
    ) {
        let mut old: Vec<_> = rows
            .iter()
            .filter_map(|(page, values)| Some((self.notes.get(page)?, values)))
            .filter(|(note, _)| note.parent == Some(from) && note.deleted_at.is_none())
            .collect();
        old.sort_by(|(_, a), (_, b)| a.position.total_cmp(&b.position));
        let pages: Vec<_> = old.iter().map(|(note, _)| note.id).collect();
        let new = old
            .into_iter()
            .map(|(note, values)| {
                let cells = values.cells.iter();
                let cells = cells.filter_map(|(id, value)| Some((*ids.get(id)?, value.clone())));
                (note.title.clone(), cells.collect())
            })
            .collect();
        let copies = self.insert_rows(to, new, None, cx);
        for (page, copy) in pages.into_iter().zip(copies) {
            self.copy_page(page, copy, cx);
        }
    }

    /// Works out what changing the kind of a property would do.
    pub(crate) fn conversion(
        &self,
        database: PageId,
        property: tars_core::PropertyId,
        to: PropertyType,
    ) -> Option<Conversion> {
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
}
