//! Databases: their properties, views, rows and values.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use rusqlite::{Connection, params, types::ValueRef};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tars_core::{NoteSummary, PageId, PropertyId};
use tars_data::{
    Automation, CellChange, Dependencies, Edit, Layout, OnPage, Property, PropertyKind,
    RepeatingTemplate, RowValues, Schema, SubItems, Value, View,
};

use crate::{
    Database, Result,
    database::{read_id, read_time, write_content, write_note},
    times::add_reminder,
};

/// Of the JSON in this file. Anything that this version can't read needs a new
/// migration too, so that older apps refuse the whole database.
const VERSION: u32 = 1;

/// A database without its rows.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredDatabase {
    pub page: PageId,
    pub schema: Schema,
    /// The unique ID of the next row.
    pub next_number: u64,
    /// The database whose properties and rows it shows. It only has views then.
    pub source: Option<PageId>,
}

/// What belongs to a whole database.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    sub_items: Option<SubItems>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dependencies: Option<Dependencies>,
    #[serde(skip_serializing_if = "Option::is_none")]
    template: Option<PageId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    repeats: Vec<RepeatingTemplate>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    automations: Vec<Automation>,
}

impl Settings {
    fn of(schema: &Schema) -> Self {
        Self {
            sub_items: schema.sub_items,
            dependencies: schema.dependencies,
            template: schema.template,
            repeats: schema.repeats.clone(),
            automations: schema.automations.clone(),
        }
    }
}

#[derive(Serialize)]
struct Versioned<'a, T> {
    v: u32,
    #[serde(flatten)]
    data: &'a T,
}

#[derive(Deserialize)]
struct ReadVersioned<T> {
    #[serde(flatten)]
    data: T,
}

fn to_json<T: Serialize>(data: &T) -> Result<String> {
    Ok(serde_json::to_string(&Versioned { v: VERSION, data })?)
}

/// `None` if it is damaged, which must not keep the other notes from opening.
fn from_json<T: DeserializeOwned>(json: &str, what: &'static str) -> Option<T> {
    match serde_json::from_str::<ReadVersioned<T>>(json) {
        Ok(read) => Some(read.data),
        Err(error) => {
            // The message can have a value in it, so only its place is logged.
            tracing::warn!(what, column = error.column(), "skipped damaged data");
            None
        }
    }
}

const fn on_page_name(on_page: OnPage) -> &'static str {
    match on_page {
        OnPage::Always => "always",
        OnPage::HideWhenEmpty => "hide_when_empty",
        OnPage::Never => "never",
    }
}

const fn integer(number: u64) -> i64 {
    if number > i64::MAX as u64 {
        i64::MAX
    } else {
        number as i64
    }
}

pub(crate) fn read_all(connection: &Connection) -> Result<Vec<StoredDatabase>> {
    let mut databases: BTreeMap<PageId, StoredDatabase> = connection
        .prepare(
            "SELECT page_id, next_number, locked, views_locked, settings, source_id
             FROM databases",
        )?
        .query_map([], |row| {
            let page = read_id(row, 0)?;
            let settings: Settings =
                from_json(&row.get::<_, String>(4)?, "database").unwrap_or_default();
            let database = StoredDatabase {
                page,
                next_number: row.get::<_, i64>(1)?.unsigned_abs(),
                schema: Schema {
                    locked: row.get(2)?,
                    views_locked: row.get(3)?,
                    sub_items: settings.sub_items,
                    dependencies: settings.dependencies,
                    template: settings.template,
                    repeats: settings.repeats,
                    automations: settings.automations,
                    ..Schema::default()
                },
                source: match row.get_ref(5)? {
                    ValueRef::Null => None,
                    _ => Some(read_id(row, 5)?),
                },
            };
            Ok((page, database))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut statement = connection.prepare(
        "SELECT database_id, id, name, settings, on_page, deleted_at, kind
         FROM properties ORDER BY position",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let on_page: String = row.get(4)?;
        let property = Property {
            id: read_id(row, 1)?,
            name: row.get(2)?,
            // As text it can still be read, and nothing is saved over it.
            kind: from_json(&row.get::<_, String>(3)?, "property").unwrap_or(PropertyKind::Text),
            on_page: OnPage::ALL
                .into_iter()
                .find(|one| on_page_name(*one) == on_page)
                .unwrap_or_default(),
            deleted_at: match row.get::<_, Option<i64>>(5)? {
                Some(_) => Some(read_time(row, 5)?),
                None => None,
            },
        };
        if let Some(database) = databases.get_mut(&read_id(row, 0)?) {
            database.schema.properties.push(property);
        }
    }
    let mut statement = connection
        .prepare("SELECT database_id, id, name, layout, settings FROM views ORDER BY position")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let layout: String = row.get(3)?;
        let layout = Layout::ALL
            .into_iter()
            .find(|one| one.name() == layout)
            .unwrap_or_default();
        let settings: Option<View> = from_json(&row.get::<_, String>(4)?, "view");
        let view = View {
            id: read_id(row, 1)?,
            name: row.get(2)?,
            layout,
            ..settings.unwrap_or_else(|| View::new("", layout))
        };
        if let Some(database) = databases.get_mut(&read_id(row, 0)?) {
            database.schema.views.push(view);
        }
    }
    let databases = databases.into_values().map(|database| StoredDatabase {
        schema: match database.source {
            None => database.schema.repaired(),
            Some(_) => database.schema,
        },
        ..database
    });
    Ok(databases.collect())
}

/// Saves the properties and views that are not the same as `before`.
fn write_schema(
    connection: &Connection,
    page: PageId,
    before: &Schema,
    schema: &Schema,
) -> Result<()> {
    write_views(connection, page, &before.views, &schema.views)?;
    let page = page.to_string();
    if Settings::of(before) != Settings::of(schema) {
        connection.execute(
            "UPDATE databases SET settings = ?2 WHERE page_id = ?1",
            params![page, to_json(&Settings::of(schema))?],
        )?;
    }
    if (before.locked, before.views_locked) != (schema.locked, schema.views_locked) {
        connection.execute(
            "UPDATE databases SET locked = ?2, views_locked = ?3 WHERE page_id = ?1",
            params![page, schema.locked, schema.views_locked],
        )?;
    }
    for old in &before.properties {
        if !schema.properties.iter().any(|new| new.id == old.id) {
            connection.execute("DELETE FROM properties WHERE id = ?1", [old.id.to_string()])?;
        }
    }
    for (index, property) in schema.properties.iter().enumerate() {
        if before.properties.get(index) == Some(property) {
            continue;
        }
        connection
            .prepare_cached(
                "INSERT INTO properties
                     (id, database_id, position, name, kind, settings, on_page, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (id) DO UPDATE SET
                     position = excluded.position,
                     name = excluded.name,
                     kind = excluded.kind,
                     settings = excluded.settings,
                     on_page = excluded.on_page,
                     deleted_at = excluded.deleted_at",
            )?
            .execute(params![
                property.id.to_string(),
                page,
                integer(index as u64),
                &*property.name,
                property.kind.kind().name(),
                to_json(&property.kind)?,
                on_page_name(property.on_page),
                property.deleted_at.map(|time| time.as_millisecond()),
            ])?;
    }
    Ok(())
}

fn write_views(
    connection: &Connection,
    page: PageId,
    before: &[View],
    views: &[View],
) -> Result<()> {
    let page = page.to_string();
    for old in before {
        if !views.iter().any(|new| new.id == old.id) {
            connection.execute("DELETE FROM views WHERE id = ?1", [old.id.to_string()])?;
        }
    }
    for (index, view) in views.iter().enumerate() {
        if before.get(index) == Some(view) {
            continue;
        }
        connection
            .prepare_cached(
                "INSERT INTO views (id, database_id, position, name, layout, settings)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (id) DO UPDATE SET
                     position = excluded.position,
                     name = excluded.name,
                     layout = excluded.layout,
                     settings = excluded.settings",
            )?
            .execute(params![
                view.id.to_string(),
                page,
                integer(index as u64),
                &*view.name,
                view.layout.name(),
                to_json(view)?,
            ])?;
    }
    Ok(())
}

fn write_cells(connection: &Connection, cells: &[CellChange]) -> Result<()> {
    // The row or property may have been deleted for good meanwhile.
    let mut save = connection.prepare_cached(
        "INSERT INTO property_values (page_id, property_id, value)
         SELECT page_id, id, ?3 FROM database_rows, properties
         WHERE page_id = ?1 AND id = ?2
         ON CONFLICT (page_id, property_id) DO UPDATE SET value = excluded.value",
    )?;
    let mut remove = connection
        .prepare_cached("DELETE FROM property_values WHERE page_id = ?1 AND property_id = ?2")?;
    let mut forget =
        connection.prepare_cached("DELETE FROM reminders WHERE page_id = ?1 AND source_id = ?2")?;
    for cell in cells {
        let row = cell.row.to_string();
        let property = cell.property.to_string();
        match &cell.value {
            Some(value) => save.execute(params![row, property, to_json(value)?])?,
            None => remove.execute([&row, &property])?,
        };
        forget.execute([&row, &property])?;
        if let Some(Value::Date(date)) = &cell.value
            && let Some(at) = date.reminder()
        {
            add_reminder(connection, &row, &property, at)?;
        }
    }
    Ok(())
}

impl Database {
    /// Turns a page into a database.
    pub fn create_database(&mut self, page: PageId, schema: &Schema) -> Result<()> {
        let transaction = self.connection.transaction()?;
        write_database(&transaction, page, schema)?;
        transaction.commit()?;
        Ok(())
    }

    /// Makes a page show the rows of another database.
    pub fn link_database(
        &mut self,
        page: PageId,
        source: PageId,
        views: &[View],
        views_locked: bool,
    ) -> Result<()> {
        let transaction = self.connection.transaction()?;
        transaction.execute(
            "INSERT INTO databases (page_id, next_number, views_locked, source_id)
             VALUES (?1, 1, ?3, ?2) ON CONFLICT (page_id) DO NOTHING",
            params![page.to_string(), source.to_string(), views_locked],
        )?;
        write_views(&transaction, page, &[], views)?;
        transaction.commit()?;
        Ok(())
    }

    /// Where the relations of all rows lead, for the graph.
    pub fn related_pages(&self) -> Result<Vec<(PageId, Vec<PageId>)>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT page_id, value FROM properties
             JOIN property_values ON property_id = properties.id
             WHERE kind = 'relation' AND deleted_at IS NULL
             ORDER BY page_id, property_id",
        )?;
        let mut rows = statement.query([])?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            let json: String = row.get(1)?;
            if let Some(Value::Pages(pages)) = from_json(&json, "value") {
                found.push((read_id(row, 0)?, pages));
            }
        }
        Ok(found)
    }

    /// Every row of a database with its values, also deleted ones.
    pub fn rows(&self, database: PageId) -> Result<HashMap<PageId, Arc<RowValues>>> {
        let database = database.to_string();
        let mut found: HashMap<PageId, RowValues> = self
            .connection
            .prepare_cached(
                "SELECT page_id, number, database_rows.position, is_template
                 FROM database_rows JOIN pages ON pages.id = page_id WHERE database_id = ?1",
            )?
            .query_map([&database], |row| {
                let values = RowValues {
                    number: row.get::<_, i64>(1)?.unsigned_abs(),
                    position: row.get(2)?,
                    is_template: row.get(3)?,
                    cells: BTreeMap::new(),
                };
                Ok((read_id(row, 0)?, values))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut statement = self.connection.prepare_cached(
            "SELECT page_id, property_id, value
             FROM database_rows JOIN property_values USING (page_id)
             WHERE database_id = ?1",
        )?;
        let mut rows = statement.query([&database])?;
        while let Some(row) = rows.next()? {
            let json = row.get_ref(2)?;
            let json = json.as_str().map_err(rusqlite::Error::from)?;
            let value: Option<Value> = from_json(json, "value");
            let property: PropertyId = read_id(row, 1)?;
            if let (Some(values), Some(value)) = (found.get_mut(&read_id(row, 0)?), value) {
                values.cells.insert(property, value);
            }
        }
        let rows = found.into_iter();
        Ok(rows.map(|(page, row)| (page, Arc::new(row))).collect())
    }

    /// Adds empty pages as rows. Either all are added or none.
    pub fn add_rows(&mut self, database: PageId, rows: &[(NoteSummary, RowValues)]) -> Result<()> {
        let transaction = self.connection.transaction()?;
        for (note, values) in rows {
            write_note(&transaction, note)?;
            write_content(&transaction, &self.keys, note.id, &note.title, &[])?;
            write_row(&transaction, database, note.id, values)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Makes a page that is already stored a row.
    pub fn add_row(&mut self, database: PageId, page: PageId, values: &RowValues) -> Result<()> {
        let transaction = self.connection.transaction()?;
        write_row(&transaction, database, page, values)?;
        transaction.commit()?;
        Ok(())
    }

    /// Forgets what a database knows about a page, which is not its row any more.
    pub fn remove_row(&mut self, page: PageId) -> Result<()> {
        self.connection.execute(
            "DELETE FROM database_rows WHERE page_id = ?1",
            [page.to_string()],
        )?;
        Ok(())
    }

    /// Saves a change. `before` is what the properties and views were, and
    /// `notes` are the pages of rows with a new title or date.
    pub fn save_edit(
        &mut self,
        database: PageId,
        before: &Schema,
        edit: &Edit,
        notes: &[NoteSummary],
    ) -> Result<()> {
        let transaction = self.connection.transaction()?;
        if let Some(schema) = &edit.schema {
            write_schema(&transaction, database, before, schema)?;
        }
        if let Some(linked) = &edit.linked {
            let page = linked.database.to_string();
            transaction.execute(
                "UPDATE databases SET views_locked = ?2 WHERE page_id = ?1",
                params![page, linked.views_locked],
            )?;
            let old = transaction
                .prepare_cached("SELECT id FROM views WHERE database_id = ?1")?
                .query_map([page], |row| {
                    let mut view = View::new("", Layout::Table);
                    view.id = read_id(row, 0)?;
                    Ok(view)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            write_views(&transaction, linked.database, &old, &linked.views)?;
        }
        write_cells(&transaction, &edit.cells)?;
        for (row, position) in &edit.positions {
            transaction
                .prepare_cached("UPDATE database_rows SET position = ?2 WHERE page_id = ?1")?
                .execute(params![row.to_string(), position])?;
        }
        for note in notes {
            write_note(&transaction, note)?;
            transaction
                .prepare_cached(
                    "UPDATE page_text SET title = ?2 WHERE page_id = ?1 AND title <> ?2",
                )?
                .execute([&note.id.to_string(), &note.title])?;
        }
        transaction.commit()?;
        Ok(())
    }
}

pub(crate) fn write_database(connection: &Connection, page: PageId, schema: &Schema) -> Result<()> {
    connection.execute(
        "INSERT INTO databases (page_id, next_number) VALUES (?1, 1)
         ON CONFLICT (page_id) DO NOTHING",
        [page.to_string()],
    )?;
    write_schema(connection, page, &Schema::default(), schema)
}

pub(crate) fn write_row(
    connection: &Connection,
    database: PageId,
    page: PageId,
    values: &RowValues,
) -> Result<()> {
    let number = integer(values.number);
    connection
        .prepare_cached(
            "INSERT INTO database_rows (page_id, database_id, number, position)
             VALUES (?1, ?2, ?3, ?4)",
        )?
        .execute(params![
            page.to_string(),
            database.to_string(),
            number,
            values.position
        ])?;
    // Templates have numbers of their own, which must not use up any.
    if !values.is_template {
        connection
            .prepare_cached(
                "UPDATE databases SET next_number = max(next_number, ?2 + 1)
                 WHERE page_id = ?1",
            )?
            .execute(params![database.to_string(), number])?;
    }
    let cells: Vec<_> = values
        .cells
        .iter()
        .map(|(property, value)| CellChange {
            row: page,
            property: *property,
            value: Some(value.clone()),
        })
        .collect();
    write_cells(connection, &cells)
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use tars_core::{Block, FileHash, StoredFile};
    use tars_data::{CellFile, DateValue, LinkedEdit, Moment, PropertyType, Total};

    use super::*;
    use crate::Files;

    struct Fixture {
        database: Database,
        page: PageId,
        schema: Schema,
    }

    fn fixture() -> Fixture {
        let mut database = Database::in_memory();
        let note = NoteSummary::new(None);
        database.save_note(&note, &[]).unwrap();
        let mut schema = Schema::new(Layout::Table);
        for kind in PropertyType::NEW {
            schema.add_property(kind);
        }
        database.create_database(note.id, &schema).unwrap();
        Fixture {
            database,
            page: note.id,
            schema,
        }
    }

    impl Fixture {
        fn id(&self, kind: PropertyType) -> PropertyId {
            let mut live = self.schema.live();
            live.find(|property| property.kind.kind() == kind)
                .unwrap()
                .id
        }

        fn row(&mut self, number: u64, cells: &[(PropertyType, Value)]) -> NoteSummary {
            let note = NoteSummary {
                title: format!("Row {number}"),
                parent: Some(self.page),
                ..NoteSummary::new(None)
            };
            let values = RowValues {
                number,
                position: number as f64 + 0.5,
                is_template: false,
                cells: cells
                    .iter()
                    .map(|(kind, value)| (self.id(*kind), value.clone()))
                    .collect(),
            };
            let row = (note.clone(), values);
            self.database.add_rows(self.page, &[row]).unwrap();
            note
        }

        fn stored(&self) -> StoredDatabase {
            read_all(&self.database.connection).unwrap().remove(0)
        }
    }

    fn file() -> StoredFile {
        StoredFile {
            hash: "a".repeat(64).parse::<FileHash>().unwrap(),
            name: "नोट.png".into(),
            size: 3,
        }
    }

    #[test]
    fn every_kind_of_value_survives_saving() {
        let mut fixture = fixture();
        let status = fixture.id(PropertyType::Status);
        let choice = fixture.schema.property(status).unwrap().kind.choices()[1].id;
        let moment = Moment {
            date: jiff::civil::date(2026, 12, 26),
            time: Some(jiff::civil::time(9, 30, 0, 0)),
        };
        let cells = [
            (PropertyType::Text, Value::Text("नोट 🙂\n\"x\"".into())),
            (PropertyType::Number, Value::Number(-0.1)),
            (PropertyType::Status, Value::Choice(choice)),
            (PropertyType::MultiSelect, Value::Choices(vec![choice])),
            (
                PropertyType::Date,
                Value::Date(DateValue {
                    start: moment,
                    end: Some(moment.date.into()),
                    remind: None,
                }),
            ),
            (PropertyType::Checkbox, Value::Checked),
            (
                PropertyType::Files,
                Value::Files(vec![
                    CellFile::Stored(file()),
                    CellFile::Link("https://example.com".into()),
                ]),
            ),
        ];
        let row = fixture.row(4, &cells);
        let rows = fixture.database.rows(fixture.page).unwrap();
        let values = &rows[&row.id];
        assert_eq!((values.number, values.cells.len()), (4, cells.len()));
        for (kind, value) in &cells {
            assert_eq!(values.cells.get(&fixture.id(*kind)), Some(value));
        }
        let stored = fixture.stored();
        assert_eq!(stored.next_number, 5);
        assert_eq!(stored.schema, fixture.schema);
    }

    #[test]
    fn edits_change_properties_views_values_and_titles_together() {
        let mut fixture = fixture();
        let number = fixture.id(PropertyType::Number);
        let row = fixture.row(1, &[(PropertyType::Number, Value::Number(1.))]);
        let mut schema = fixture.schema.clone();
        schema.views_locked = true;
        schema.delete_property(number, Timestamp::UNIX_EPOCH);
        let new = schema.add_property(PropertyType::Text);
        schema.views[0].totals.insert(new, Total::CountAll);
        schema.duplicate_view(schema.views[0].id);
        let edit = Edit {
            schema: Some(Arc::new(schema.clone())),
            cells: vec![CellChange {
                row: row.id,
                property: new,
                value: Some(Value::Text("x".into())),
            }],
            positions: vec![(row.id, 0.25)],
            ..Edit::default()
        };
        let renamed = NoteSummary {
            title: "Renamed".into(),
            ..row.clone()
        };
        let before = fixture.schema.clone();
        fixture
            .database
            .save_edit(fixture.page, &before, &edit, &[renamed])
            .unwrap();
        assert_eq!(fixture.stored().schema, schema);
        let rows = fixture.database.rows(fixture.page).unwrap();
        let values = &rows[&row.id];
        assert!((values.position - 0.25).abs() < f64::EPSILON);
        // A deleted property keeps its values.
        assert_eq!(values.cells.len(), 2);
        assert_eq!(fixture.database.pages_with("renamed").unwrap(), [row.id]);

        // Back again: the new property is gone with its values, and the view.
        let undo = Edit {
            schema: Some(Arc::new(before.clone())),
            ..Edit::default()
        };
        fixture
            .database
            .save_edit(fixture.page, &schema, &undo, &[])
            .unwrap();
        assert_eq!(fixture.stored().schema, before);
        assert_eq!(
            fixture.database.rows(fixture.page).unwrap()[&row.id]
                .cells
                .len(),
            1
        );
    }

    #[test]
    fn a_linked_database_only_has_views() {
        let mut fixture = fixture();
        let page = NoteSummary::new(None);
        fixture.database.save_note(&page, &[]).unwrap();
        let mut views = vec![View::new("Mine", Layout::Board)];
        fixture
            .database
            .link_database(page.id, fixture.page, &views, true)
            .unwrap();
        let linked = |fixture: &Fixture| {
            let mut all = read_all(&fixture.database.connection).unwrap().into_iter();
            all.find(|database| database.page == page.id)
        };
        let stored = linked(&fixture).unwrap();
        assert_eq!(stored.source, Some(fixture.page));
        assert_eq!(stored.schema.views, views);
        assert!(stored.schema.properties.is_empty() && stored.schema.views_locked);

        views.insert(0, View::new("New", Layout::Calendar));
        views.pop();
        let edit = Edit {
            linked: Some(LinkedEdit {
                database: page.id,
                views: views.clone().into(),
                views_locked: false,
            }),
            ..Edit::default()
        };
        let schema = fixture.schema.clone();
        fixture
            .database
            .save_edit(fixture.page, &schema, &edit, &[])
            .unwrap();
        let stored = linked(&fixture).unwrap();
        assert_eq!(stored.schema.views, views);
        assert!(!stored.schema.views_locked);
        fixture.database.delete_note(fixture.page).unwrap();
        assert_eq!(linked(&fixture), None);
    }

    #[test]
    fn templates_use_up_no_numbers() {
        let mut fixture = fixture();
        fixture.row(1, &[]);
        let note = NoteSummary {
            parent: Some(fixture.page),
            is_template: true,
            ..NoteSummary::new(None)
        };
        let values = RowValues {
            number: 1 << 40,
            is_template: true,
            ..RowValues::default()
        };
        fixture
            .database
            .add_rows(fixture.page, &[(note.clone(), values)])
            .unwrap();
        assert_eq!(fixture.stored().next_number, 2);
        assert!(fixture.database.rows(fixture.page).unwrap()[&note.id].is_template);
        let library = fixture.database.library().unwrap();
        assert_eq!(
            library.notes.iter().filter(|one| one.is_template).count(),
            1
        );
    }

    #[test]
    fn settings_of_a_database_and_its_relations_survive_saving() {
        let mut fixture = fixture();
        let mut schema = fixture.schema.clone();
        schema.turn_on_sub_items(fixture.page);
        schema.turn_on_dependencies(fixture.page);
        schema.template = Some(PageId::new());
        let edit = Edit {
            schema: Some(Arc::new(schema.clone())),
            ..Edit::default()
        };
        let before = fixture.schema.clone();
        fixture
            .database
            .save_edit(fixture.page, &before, &edit, &[])
            .unwrap();
        assert_eq!(fixture.stored().schema, schema);
        let parent = schema.sub_items().unwrap().parent;
        let (a, b) = (fixture.row(1, &[]), fixture.row(2, &[]));
        let edit = Edit::cell(b.id, parent, Some(Value::Pages(vec![a.id])));
        fixture
            .database
            .save_edit(fixture.page, &schema, &edit, &[])
            .unwrap();
        assert_eq!(
            fixture.database.related_pages().unwrap(),
            [(b.id, vec![a.id])]
        );
    }

    #[test]
    fn values_for_rows_that_are_gone_are_skipped() {
        let mut fixture = fixture();
        let edit = Edit::cell(
            PageId::new(),
            fixture.id(PropertyType::Number),
            Some(Value::Number(1.)),
        );
        let before = fixture.schema.clone();
        let saved = fixture
            .database
            .save_edit(fixture.page, &before, &edit, &[]);
        assert!(saved.is_ok());
    }

    #[test]
    fn deleting_a_database_or_a_row_for_good_leaves_nothing_behind() {
        let mut fixture = fixture();
        let first = fixture.row(1, &[(PropertyType::Checkbox, Value::Checked)]);
        fixture.row(2, &[(PropertyType::Checkbox, Value::Checked)]);
        fixture.database.delete_note(first.id).unwrap();
        assert_eq!(fixture.database.rows(fixture.page).unwrap().len(), 1);
        // Its number is not used again.
        assert_eq!(fixture.stored().next_number, 3);
        fixture.database.delete_note(fixture.page).unwrap();
        for table in [
            "databases",
            "properties",
            "views",
            "database_rows",
            "property_values",
        ] {
            let count: i64 = fixture
                .database
                .connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0, "{table}");
        }
    }

    #[test]
    fn damaged_settings_do_not_stop_the_database_from_opening() {
        let mut fixture = fixture();
        let row = fixture.row(1, &[(PropertyType::Number, Value::Number(1.))]);
        fixture
            .database
            .connection
            .execute_batch(
                r#"UPDATE properties SET settings = '{"v":1,"hologram":{}}' WHERE kind = 'number';
                UPDATE views SET settings = '[]';
                UPDATE property_values SET value = '{"v":1,"number":"x"}';"#,
            )
            .unwrap();
        let stored = fixture.stored();
        assert_eq!(stored.schema.views.len(), 1);
        assert_eq!(
            stored.schema.properties.len(),
            fixture.schema.properties.len()
        );
        let rows = fixture.database.rows(fixture.page).unwrap();
        assert!(rows[&row.id].cells.is_empty());
    }

    #[test]
    fn files_in_cells_are_not_removed_as_unused() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::new(folder.path());
        let mut fixture = fixture();
        fixture.database.add_attachment(&file()).unwrap();
        let row = fixture.row(
            1,
            &[(
                PropertyType::Files,
                Value::Files(vec![
                    CellFile::Link("https://example.com".into()),
                    CellFile::Stored(file()),
                ]),
            )],
        );
        let unused = |fixture: &mut Fixture| -> i64 {
            fixture
                .database
                .remove_unused_files(&files, Timestamp::now())
                .unwrap();
            fixture
                .database
                .connection
                .query_row(
                    "SELECT count(*) FROM attachments WHERE unused_since IS NOT NULL",
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        };
        assert_eq!(unused(&mut fixture), 0);
        fixture.database.delete_note(row.id).unwrap();
        assert_eq!(unused(&mut fixture), 1);
    }

    /// The exit check of Phase 7 for the disk.
    #[test]
    fn ten_thousand_rows_are_added_and_read_in_a_moment() {
        let mut fixture = fixture();
        let number = fixture.id(PropertyType::Number);
        let text = fixture.id(PropertyType::Text);
        let rows: Vec<_> = (1..=10_000_u64)
            .map(|index| {
                let note = NoteSummary {
                    parent: Some(fixture.page),
                    ..NoteSummary::new(None)
                };
                let cells = [
                    (number, Value::Number(index as f64)),
                    (text, Value::Text("some text".into())),
                ];
                let values = RowValues {
                    number: index,
                    position: index as f64,
                    is_template: false,
                    cells: cells.into(),
                };
                (note, values)
            })
            .collect();
        fixture.database.add_rows(fixture.page, &rows).unwrap();
        let start = std::time::Instant::now();
        assert_eq!(fixture.database.rows(fixture.page).unwrap().len(), 10_000);
        // Around 60 ms in a debug build.
        assert!(start.elapsed().as_secs() < 3, "{:?}", start.elapsed());
        let blocks = fixture.database.blocks(rows[0].0.id).unwrap();
        assert_eq!(blocks, Vec::<Block>::new());
    }
}
