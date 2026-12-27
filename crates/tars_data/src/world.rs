//! Works out what rollups, formulas and relations show. They can depend on
//! rows of other databases, so all of those have to be here.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use jiff::Timestamp;
use regex::{Regex, RegexBuilder};
use tars_core::{PageId, PropertyId};

use crate::{
    Clock, Data, DateValue, Kind, Mistake, Moment, NumberFormat, PageLink, Piece, Problem, Program,
    Property, PropertyKind, PropertyType, Rollup, RollupHow, Row, Schema, Total, Value,
    formula::{Compiler, DATES, DEEPEST, Evaluator},
    total::Figure,
    value::unique_id,
};

/// How much work one cell may take, so that a formula can't run forever.
const MOST_WORK: usize = 200_000;
/// A larger pattern is not read.
const LARGEST_PATTERN: usize = 1 << 20;

/// Some databases with their rows, at one moment.
pub struct World {
    schemas: HashMap<PageId, Arc<Schema>>,
    rows: HashMap<PageId, (PageId, Row)>,
    programs: HashMap<PropertyId, Result<Arc<Program>, Problem>>,
    clock: Clock,
    known: RefCell<HashMap<(PageId, PropertyId), Result<Data, Problem>>>,
    busy: RefCell<HashSet<(PageId, PropertyId)>>,
    patterns: RefCell<HashMap<String, Result<Regex, Problem>>>,
    work: Cell<usize>,
}

/// A database whose rows can be looked at.
pub struct WorldTable {
    pub database: PageId,
    pub schema: Arc<Schema>,
    pub rows: Vec<Row>,
}

/// The databases that a database needs to work out its values, itself first.
pub fn needed_databases(database: PageId, schemas: &HashMap<PageId, Arc<Schema>>) -> Vec<PageId> {
    let mut found = vec![database];
    let mut next = 0;
    while let Some(database) = found.get(next).copied() {
        next += 1;
        let Some(schema) = schemas.get(&database) else {
            continue;
        };
        for property in schema.live() {
            if let Some(other) = property.kind.relation().and_then(|one| one.database)
                && schemas.contains_key(&other)
                && !found.contains(&other)
            {
                found.push(other);
            }
        }
    }
    found
}

impl World {
    pub fn new(tables: Vec<WorldTable>, clock: Clock) -> Self {
        let mut schemas = HashMap::new();
        let mut rows = HashMap::new();
        for table in tables {
            schemas.insert(table.database, table.schema);
            rows.extend(
                table
                    .rows
                    .into_iter()
                    .map(|row| (row.page, (table.database, row))),
            );
        }
        let mut compiler = Compiler::new(&schemas);
        for (database, schema) in &schemas {
            for property in schema.live() {
                // A problem is kept for when the property is needed.
                let _ = compiler.kind_of(*database, property);
            }
        }
        let programs = compiler.into_programs();
        Self {
            schemas,
            rows,
            programs,
            clock,
            known: RefCell::default(),
            busy: RefCell::default(),
            patterns: RefCell::default(),
            work: Cell::new(0),
        }
    }

    pub const fn clock(&self) -> &Clock {
        &self.clock
    }

    pub const fn schemas(&self) -> &HashMap<PageId, Arc<Schema>> {
        &self.schemas
    }

    /// The rows of a database with everything that is worked out, in no order.
    pub fn rows_of(&self, database: PageId) -> Vec<Row> {
        let rows = self.rows.values();
        rows.filter(|(of, _)| *of == database)
            .map(|(_, row)| self.complete(database, row))
            .collect()
    }

    /// The oldest row of a database, as an example.
    pub fn first_row(&self, database: PageId) -> Option<PageId> {
        let rows = self.rows.values().filter(|(of, _)| *of == database);
        let first = rows.min_by_key(|(_, row)| (row.values.number, row.page));
        first.map(|(_, row)| row.page)
    }

    pub fn row(&self, page: PageId) -> Option<Row> {
        let (database, row) = self.rows.get(&page)?;
        Some(self.complete(*database, row))
    }

    fn complete(&self, database: PageId, row: &Row) -> Row {
        let mut worked_out = BTreeMap::new();
        if let Some(schema) = self.schemas.get(&database) {
            for property in schema.live() {
                if let Some(value) = self.work_out(row, property) {
                    worked_out.insert(property.id, value);
                }
            }
        }
        Row {
            worked_out: Arc::new(worked_out),
            ..row.clone()
        }
    }

    /// What a cell shows if it isn't stored like that.
    fn work_out(&self, row: &Row, property: &Property) -> Option<Value> {
        match property.kind.kind() {
            PropertyType::Relation => {
                let Some(Value::Pages(pages)) = row.values.cells.get(&property.id) else {
                    return None;
                };
                Some(Value::Links(
                    pages.iter().filter_map(|page| self.link(*page)).collect(),
                ))
            }
            PropertyType::Rollup | PropertyType::Formula => {
                let data = match self.data(row.page, property.id) {
                    Ok(data) => data,
                    Err(problem) => return Some(Value::Problem(problem)),
                };
                self.value_of(&data, property.kind.acts_as())
            }
            PropertyType::Title
            | PropertyType::Text
            | PropertyType::Number
            | PropertyType::Select
            | PropertyType::MultiSelect
            | PropertyType::Status
            | PropertyType::Date
            | PropertyType::Checkbox
            | PropertyType::Url
            | PropertyType::Email
            | PropertyType::Phone
            | PropertyType::Files
            | PropertyType::CreatedTime
            | PropertyType::EditedTime
            | PropertyType::UniqueId
            | PropertyType::Button
            | PropertyType::Place => None,
        }
    }

    fn link(&self, page: PageId) -> Option<PageLink> {
        let (_, row) = self.rows.get(&page)?;
        Some(PageLink {
            page,
            title: row.title.clone(),
        })
    }

    /// The value that a property of some kind shows for what a formula gave.
    fn value_of(&self, data: &Data, kind: PropertyType) -> Option<Value> {
        if data.is_empty() {
            return None;
        }
        match (kind, data) {
            (PropertyType::Number, Data::Number(number)) => Some(Value::Number(*number)),
            (PropertyType::Checkbox, data) => data.is_true().then_some(Value::Checked),
            (PropertyType::Date, Data::Date(date)) => Some(Value::Date(*date)),
            (PropertyType::Relation, Data::Page(page)) => {
                Some(Value::Links([self.link(*page)?].into()))
            }
            (PropertyType::Relation, Data::List(items)) => {
                let links: Arc<[_]> = items
                    .iter()
                    .filter_map(|item| match item {
                        Data::Page(page) => self.link(*page),
                        _ => None,
                    })
                    .collect();
                (!links.is_empty()).then_some(Value::Links(links))
            }
            (PropertyType::Number | PropertyType::Date | PropertyType::Relation, _) => None,
            (_, Data::Text(pieces)) => Some(if pieces.iter().all(|piece| piece.look.is_plain()) {
                Value::Text(crate::rich::plain(pieces).into())
            } else {
                Value::Rich(pieces.clone())
            }),
            (_, Data::List(items)) => {
                let mut pieces: Vec<Piece> = Vec::new();
                for item in items.iter().filter(|item| !item.is_empty()) {
                    if !pieces.is_empty() {
                        pieces.push(Piece {
                            text: ", ".into(),
                            ..Piece::default()
                        });
                    }
                    match item {
                        Data::Text(text) => pieces.extend(text.iter().cloned()),
                        item => pieces.push(Piece {
                            text: self.text_of(item).into(),
                            ..Piece::default()
                        }),
                    }
                }
                (!pieces.is_empty()).then(|| Value::Rich(pieces.into()))
            }
            (_, data) => Some(Value::Text(self.text_of(data).into())),
        }
    }

    // What formulas need

    /// Counts work. Fails when one cell takes too much of it.
    pub(crate) fn spend(&self, work: usize) -> Result<(), Problem> {
        let total = self.work.get().saturating_add(work);
        self.work.set(total);
        if total > MOST_WORK {
            return Err(Problem::TooLong);
        }
        Ok(())
    }

    pub(crate) fn now(&self) -> Moment {
        self.moment(self.clock.now).start
    }

    /// Formulas know nothing smaller than a minute.
    pub(crate) fn moment(&self, time: Timestamp) -> DateValue {
        let mut date = DateValue::of_time(time, &self.clock.zone);
        date.start.time = date
            .start
            .time
            .and_then(|time| jiff::civil::Time::new(time.hour(), time.minute(), 0, 0).ok());
        date
    }

    pub(crate) fn milliseconds(&self, moment: Moment) -> Data {
        let time = self.clock.zone.to_timestamp(moment.at());
        time.map_or(Data::Empty, |time| {
            Data::Number(time.as_millisecond() as f64)
        })
    }

    pub(crate) fn pattern(&self, pattern: &str) -> Result<Regex, Problem> {
        if let Some(known) = self.patterns.borrow().get(pattern) {
            return known.clone();
        }
        // Reading a pattern is far slower than using it.
        self.spend(200)?;
        let read = RegexBuilder::new(pattern)
            .size_limit(LARGEST_PATTERN)
            .build()
            .map_err(|_| Problem::Mistake(format!("“{pattern}” is not a pattern").into()));
        let mut patterns = self.patterns.borrow_mut();
        patterns.insert(pattern.to_owned(), read.clone());
        read
    }

    /// A value as text inside a formula.
    pub(crate) fn text_of(&self, data: &Data) -> String {
        match data {
            Data::Empty => String::new(),
            Data::Text(pieces) => crate::rich::plain(pieces),
            Data::Number(number) => NumberFormat::default().text(*number),
            Data::Truth(truth) => truth.to_string(),
            Data::Date(date) => date.text(DATES, self.clock.today),
            Data::Page(page) => self
                .link(*page)
                .map_or_else(String::new, |link| link.label().to_owned()),
            Data::List(items) => {
                let texts: Vec<_> = items.iter().map(|item| self.text_of(item)).collect();
                texts.join(", ")
            }
        }
    }

    /// A value as it would be written in a formula, to show what one gives.
    pub fn describe(&self, data: &Data) -> String {
        match data {
            data if data.is_empty() && !matches!(data, Data::List(_)) => "empty".into(),
            Data::Text(pieces) => format!("\"{}\"", crate::rich::plain(pieces)),
            Data::List(items) => {
                let texts: Vec<_> = items.iter().map(|item| self.describe(item)).collect();
                format!("[{}]", texts.join(", "))
            }
            Data::Empty | Data::Number(_) | Data::Truth(_) | Data::Date(_) | Data::Page(_) => {
                self.text_of(data)
            }
        }
    }

    /// The value of a property of a page. It is only worked out once.
    pub(crate) fn data(&self, page: PageId, property: PropertyId) -> Result<Data, Problem> {
        let Some((database, row)) = self.rows.get(&page) else {
            return Ok(Data::Empty);
        };
        let schema = self.schemas.get(database);
        let Some(property) = schema.and_then(|schema| schema.property(property)) else {
            return Err(Problem::Deleted);
        };
        if !matches!(
            property.kind,
            PropertyKind::Rollup(_) | PropertyKind::Formula(_)
        ) {
            return Ok(self.stored(row, property));
        }
        if let Some(Err(problem)) = self.programs.get(&property.id) {
            return Err(problem.clone());
        }
        let key = (page, property.id);
        if let Some(known) = self.known.borrow().get(&key) {
            return known.clone();
        }
        if self.busy.borrow().contains(&key) {
            return Err(Problem::Circular);
        }
        if self.busy.borrow().len() >= DEEPEST {
            return Err(Problem::TooDeep);
        }
        self.busy.borrow_mut().insert(key);
        // Every cell has its own share of work.
        let before = self.work.replace(0);
        let data = match &property.kind {
            PropertyKind::Rollup(rollup) => self.roll_up(row, schema, rollup),
            PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Number(_)
            | PropertyKind::Select(_)
            | PropertyKind::MultiSelect(_)
            | PropertyKind::Status(_)
            | PropertyKind::Date(_)
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::Files
            | PropertyKind::CreatedTime(_)
            | PropertyKind::EditedTime(_)
            | PropertyKind::UniqueId { .. }
            | PropertyKind::Relation(_)
            | PropertyKind::Formula(_)
            | PropertyKind::Button(_)
            | PropertyKind::Place => match self.programs.get(&property.id) {
                Some(Ok(program)) => Evaluator::new(self, Some(page), Vec::new()).run(program),
                Some(Err(problem)) => Err(problem.clone()),
                None => Err(Problem::NotSetUp),
            },
        };
        self.work.set(before);
        self.busy.borrow_mut().remove(&key);
        // Being too deep depends on where it started.
        if data != Err(Problem::TooDeep) {
            self.known.borrow_mut().insert(key, data.clone());
        }
        data
    }

    fn stored(&self, row: &Row, property: &Property) -> Data {
        let zone = &self.clock.zone;
        let value = row.cell(property, zone);
        let name = |id| {
            let choice = property.kind.choice(id);
            choice.map(|choice| Data::text(choice.name.clone()))
        };
        match value.map(Cow::into_owned) {
            None if property.kind.kind() == PropertyType::Checkbox => Data::Truth(false),
            None => Data::Empty,
            Some(Value::Text(text)) => Data::text(text),
            Some(Value::Number(number)) => match &property.kind {
                PropertyKind::UniqueId { prefix } => Data::text(unique_id(prefix, number)),
                PropertyKind::Title
                | PropertyKind::Text
                | PropertyKind::Number(_)
                | PropertyKind::Select(_)
                | PropertyKind::MultiSelect(_)
                | PropertyKind::Status(_)
                | PropertyKind::Date(_)
                | PropertyKind::Checkbox
                | PropertyKind::Url
                | PropertyKind::Email
                | PropertyKind::Phone
                | PropertyKind::Files
                | PropertyKind::CreatedTime(_)
                | PropertyKind::EditedTime(_)
                | PropertyKind::Relation(_)
                | PropertyKind::Rollup(_)
                | PropertyKind::Formula(_)
                | PropertyKind::Button(_)
                | PropertyKind::Place => Data::Number(number),
            },
            Some(Value::Choice(id)) => name(id).unwrap_or_default(),
            Some(Value::Choices(ids)) => Data::List(ids.into_iter().filter_map(name).collect()),
            Some(Value::Date(date)) => {
                let is_automatic = property.kind.kind().is_automatic();
                Data::Date(match property.kind {
                    PropertyKind::CreatedTime(_) => self.moment(row.created_at),
                    PropertyKind::EditedTime(_) if is_automatic => self.moment(row.edited_at),
                    PropertyKind::Title
                    | PropertyKind::Text
                    | PropertyKind::Number(_)
                    | PropertyKind::Select(_)
                    | PropertyKind::MultiSelect(_)
                    | PropertyKind::Status(_)
                    | PropertyKind::Date(_)
                    | PropertyKind::Checkbox
                    | PropertyKind::Url
                    | PropertyKind::Email
                    | PropertyKind::Phone
                    | PropertyKind::Files
                    | PropertyKind::EditedTime(_)
                    | PropertyKind::UniqueId { .. }
                    | PropertyKind::Relation(_)
                    | PropertyKind::Rollup(_)
                    | PropertyKind::Formula(_)
                    | PropertyKind::Button(_)
                    | PropertyKind::Place => date,
                })
            }
            Some(Value::Checked) => Data::Truth(true),
            Some(Value::Files(files)) => Data::List(
                files
                    .iter()
                    .map(|file| Data::text(file.name().clone()))
                    .collect(),
            ),
            Some(Value::Pages(pages)) => {
                let known = pages
                    .into_iter()
                    .filter(|page| self.rows.contains_key(page));
                Data::List(known.map(Data::Page).collect())
            }
            Some(Value::Links(links)) => {
                Data::List(links.iter().map(|link| Data::Page(link.page)).collect())
            }
            Some(Value::Rich(pieces)) => Data::Text(pieces),
            Some(Value::Problem(_)) => Data::Empty,
        }
    }

    fn roll_up(
        &self,
        row: &Row,
        schema: Option<&Arc<Schema>>,
        rollup: &Rollup,
    ) -> Result<Data, Problem> {
        let (Some(relation), Some(target)) = (rollup.relation, rollup.property) else {
            return Err(Problem::NotSetUp);
        };
        let relation = schema
            .and_then(|schema| schema.property(relation))
            .ok_or(Problem::Deleted)?;
        let other = relation.kind.relation().and_then(|one| one.database);
        let schema = other.and_then(|other| self.schemas.get(&other));
        let target = schema
            .ok_or(Problem::NoDatabase)?
            .property(target)
            .ok_or(Problem::Deleted)?;
        if target.kind.kind() == PropertyType::Rollup {
            return Err(Problem::RollupOfRollup);
        }
        let Data::List(pages) = self.stored(row, relation) else {
            return match rollup.how {
                RollupHow::Original | RollupHow::Unique => Ok(Data::Empty),
                RollupHow::Total(total) => Ok(self.total(total, target, &[])),
            };
        };
        self.spend(pages.len())?;
        let pages = pages.iter().filter_map(|page| match page {
            Data::Page(page) => Some(*page),
            _ => None,
        });
        if let RollupHow::Total(total) = rollup.how {
            let mut cells = Vec::new();
            for page in pages {
                let data = self.data(page, target.id)?;
                cells.push(self.cell_for_total(&data, page, target));
            }
            return Ok(self.total(total, target, &cells));
        }
        let mut items: Vec<Data> = Vec::new();
        for page in pages {
            match self.data(page, target.id)? {
                Data::List(inside) => items.extend(inside.iter().cloned()),
                data if data.is_empty() => {}
                Data::Text(text) => items.push(self.colored(page, target, Data::Text(text))),
                data => items.push(data),
            }
        }
        if rollup.how == RollupHow::Unique {
            let mut seen = HashSet::new();
            items.retain(|item| seen.insert(self.describe(item)));
        }
        Ok(Data::List(items.into()))
    }

    /// An option keeps its colour in a rollup.
    fn colored(&self, page: PageId, property: &Property, data: Data) -> Data {
        let row = self.rows.get(&page).map(|(_, row)| row);
        let value = row.and_then(|row| row.cell(property, &self.clock.zone));
        let Some(Value::Choice(id)) = value.as_deref() else {
            return data;
        };
        let Some(choice) = property.kind.choice(*id) else {
            return data;
        };
        let mut piece = Piece {
            text: choice.name.clone(),
            ..Piece::default()
        };
        piece.look.background = Some(choice.color);
        Data::Text([piece].into())
    }

    fn cell_for_total(&self, data: &Data, page: PageId, property: &Property) -> Option<Value> {
        // Stored cells count options and files one by one.
        let row = self.rows.get(&page).map(|(_, row)| row)?;
        if property.kind.kind().is_automatic() {
            self.value_of(data, property.kind.acts_as())
        } else {
            row.cell(property, &self.clock.zone).map(Cow::into_owned)
        }
    }

    fn total(&self, total: Total, property: &Property, cells: &[Option<Value>]) -> Data {
        match total.figure(property, cells, self.clock.today) {
            None => Data::Empty,
            Some(Figure::Count(count)) => Data::Number(count as f64),
            Some(Figure::Percent(number) | Figure::Number(number)) => Data::Number(number),
            Some(Figure::Date(date)) => Data::Date(DateValue::on(date)),
            Some(Figure::Dates(start, end)) => Data::Date(DateValue {
                start,
                end: (start != end).then_some(end),
                remind: None,
            }),
        }
    }

    // Formulas that are not in a property

    /// Reads a formula of a database. `names` are other values it can use.
    pub fn read(
        &self,
        source: &str,
        database: PageId,
        names: &[(Arc<str>, Kind)],
    ) -> Result<Program, Mistake> {
        crate::read_formula(source, database, &self.schemas, names)
    }

    pub fn run(
        &self,
        program: &Program,
        page: Option<PageId>,
        names: Vec<(Arc<str>, Data)>,
    ) -> Result<Data, Problem> {
        self.work.set(0);
        Evaluator::new(self, page, names).run(program)
    }

    /// The value that a cell stores for what a formula gave, such as the
    /// option with that name. `None` if it doesn't fit.
    pub fn storable(&self, data: &Data, property: &Property) -> Option<Value> {
        if data.is_empty() {
            return None;
        }
        match (property.kind.kind(), data) {
            (PropertyType::Number, Data::Number(_)) => self.value_of(data, PropertyType::Number),
            (PropertyType::Checkbox, _) => data.is_true().then_some(Value::Checked),
            (PropertyType::Date, Data::Date(date)) => Some(Value::Date(*date)),
            (PropertyType::Relation, Data::Page(page)) => Some(Value::Pages(vec![*page])),
            (PropertyType::Relation, Data::List(items)) => {
                let pages = items.iter().filter_map(|item| match item {
                    Data::Page(page) => Some(*page),
                    _ => None,
                });
                let pages: Vec<_> = pages.collect();
                (!pages.is_empty()).then_some(Value::Pages(pages))
            }
            (PropertyType::Relation, _) => None,
            _ => property.parse(&self.text_of(data), self.clock.today),
        }
    }
}
