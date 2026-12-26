//! The rows of a database, and changes that can be undone.

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    mem,
    sync::Arc,
};

use jiff::{Timestamp, tz::TimeZone};
use tars_core::{PageId, PropertyId};

use crate::{DateValue, Property, PropertyKind, Schema, Value, View};

/// What a database knows about a row, apart from its page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowValues {
    /// Given to the row once and never used again.
    pub number: u64,
    /// Whether it is not a row, but what new rows can start with.
    pub is_template: bool,
    /// Rows are in this order unless the view sorts them.
    pub position: f64,
    pub cells: BTreeMap<PropertyId, Value>,
}

/// A row with the parts of its page that views use.
#[derive(Debug, Clone)]
pub struct Row {
    pub page: PageId,
    pub title: Arc<str>,
    pub created_at: Timestamp,
    pub edited_at: Timestamp,
    pub values: Arc<RowValues>,
    /// What rollups, formulas and relations show. See [`crate::World`].
    pub worked_out: Arc<BTreeMap<PropertyId, Value>>,
}

impl Row {
    /// What a cell shows. `None` if it is empty.
    pub fn cell(&self, property: &Property, zone: &TimeZone) -> Option<Cow<'_, Value>> {
        let time = |time| Some(Cow::Owned(Value::Date(DateValue::of_time(time, zone))));
        match &property.kind {
            PropertyKind::Title => {
                let is_empty = self.title.trim().is_empty();
                (!is_empty).then(|| Cow::Owned(Value::Text(self.title.clone())))
            }
            PropertyKind::CreatedTime(_) => time(self.created_at),
            PropertyKind::EditedTime(_) => time(self.edited_at),
            // Numbers stay far below the point where a float skips some.
            PropertyKind::UniqueId { .. } if self.values.is_template => None,
            PropertyKind::UniqueId { .. } => {
                Some(Cow::Owned(Value::Number(self.values.number as f64)))
            }
            PropertyKind::Status(_) => {
                let own = self.values.cells.get(&property.id);
                let is_known = |value: &&Value| matches!(value, Value::Choice(id) if property.kind.choice(*id).is_some());
                own.filter(is_known).map(Cow::Borrowed).or_else(|| {
                    let first = property.kind.default_choice()?;
                    Some(Cow::Owned(Value::Choice(first)))
                })
            }
            // An option that was deleted leaves the cell empty.
            PropertyKind::Select(_) | PropertyKind::MultiSelect(_) => {
                let value = self.values.cells.get(&property.id)?;
                let is_known = match value {
                    Value::Choice(id) => property.kind.choice(*id).is_some(),
                    Value::Choices(ids) => ids.iter().any(|id| property.kind.choice(*id).is_some()),
                    Value::Text(_)
                    | Value::Number(_)
                    | Value::Date(_)
                    | Value::Checked
                    | Value::Files(_)
                    | Value::Pages(_)
                    | Value::Links(_)
                    | Value::Rich(_)
                    | Value::Problem(_) => false,
                };
                is_known.then_some(Cow::Borrowed(value))
            }
            PropertyKind::Text
            | PropertyKind::Number(_)
            | PropertyKind::Date(_)
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::Files
            | PropertyKind::Place => self.values.cells.get(&property.id).map(Cow::Borrowed),
            PropertyKind::Relation(_) => {
                let known = self.worked_out.get(&property.id);
                let value = known.or_else(|| self.values.cells.get(&property.id))?;
                let is_empty = matches!(value, Value::Links(links) if links.is_empty());
                (!is_empty).then_some(Cow::Borrowed(value))
            }
            PropertyKind::Rollup(_) | PropertyKind::Formula(_) => {
                self.worked_out.get(&property.id).map(Cow::Borrowed)
            }
            PropertyKind::Button(_) => None,
        }
    }
}

/// The new value of a cell, or `None` to empty it.
#[derive(Debug, Clone, PartialEq)]
pub struct CellChange {
    pub row: PageId,
    pub property: PropertyId,
    pub value: Option<Value>,
}

/// A change to a database. Doing one gives back the change that undoes it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Edit {
    /// The properties and views, if any of them change.
    pub schema: Option<Arc<Schema>>,
    /// The views of a database that shows this one, if those change.
    pub linked: Option<LinkedEdit>,
    pub cells: Vec<CellChange>,
    pub positions: Vec<(PageId, f64)>,
    pub titles: Vec<(PageId, Arc<str>)>,
    /// Rows that go to Recently Deleted.
    pub trash: Vec<PageId>,
    /// Rows that come back from there.
    pub restore: Vec<PageId>,
}

impl Edit {
    pub fn is_empty(&self) -> bool {
        self.schema.is_none()
            && self.linked.is_none()
            && self.cells.is_empty()
            && self.positions.is_empty()
            && self.titles.is_empty()
            && self.trash.is_empty()
            && self.restore.is_empty()
    }

    pub fn cell(row: PageId, property: PropertyId, value: Option<Value>) -> Self {
        Self {
            cells: vec![CellChange {
                row,
                property,
                value,
            }],
            ..Self::default()
        }
    }
}

/// New views of a database that shows the rows of another one.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkedEdit {
    pub database: PageId,
    pub views: Arc<[View]>,
    pub views_locked: bool,
}

/// A database with all its rows in memory.
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub schema: Arc<Schema>,
    pub rows: HashMap<PageId, Arc<RowValues>>,
}

impl Table {
    /// Makes a change and returns how to undo it. Titles and deleted rows
    /// belong to the pages, so those parts are left to the caller. So are the
    /// cells, which may be in other databases too: see [`crate::set_cells`].
    pub fn apply(&mut self, edit: &Edit) -> Edit {
        let mut undo = Edit::default();
        if let Some(schema) = &edit.schema {
            let schema = self.with_properties_in_use(schema);
            undo.schema = Some(mem::replace(&mut self.schema, schema));
        }
        for (row, position) in &edit.positions {
            let Some(values) = self.rows.get_mut(row).map(Arc::make_mut) else {
                continue;
            };
            undo.positions
                .push((*row, mem::replace(&mut values.position, *position)));
        }
        undo.positions.reverse();
        undo
    }

    /// Adding a property can be undone after its cells were filled. It is then
    /// deleted like any other, so that nothing the user typed is lost.
    fn with_properties_in_use(&self, schema: &Arc<Schema>) -> Arc<Schema> {
        let is_missing = |property: &&Property| {
            schema.properties.iter().all(|new| new.id != property.id)
                && self
                    .rows
                    .values()
                    .any(|row| row.cells.contains_key(&property.id))
        };
        let missing: Vec<_> = self.schema.properties.iter().filter(is_missing).collect();
        if missing.is_empty() {
            return schema.clone();
        }
        let mut schema = Schema::clone(schema);
        schema
            .properties
            .extend(missing.into_iter().map(|property| Property {
                deleted_at: property.deleted_at.or_else(|| Some(tars_core::now())),
                ..property.clone()
            }));
        Arc::new(schema)
    }

    /// Returns the old value, or `None` if there is no such row.
    pub(crate) fn set_cell(
        &mut self,
        row: PageId,
        property: PropertyId,
        value: Option<Value>,
    ) -> Option<Option<Value>> {
        let values = Arc::make_mut(self.rows.get_mut(&row)?);
        Some(match value {
            Some(value) => values.cells.insert(property, value),
            None => values.cells.remove(&property),
        })
    }

    /// The position of a new row at the end.
    pub fn next_position(&self) -> f64 {
        let last = self.rows.values().map(|row| row.position);
        last.max_by(f64::total_cmp)
            .map_or(0., |last| last.floor() + 1.)
    }
}

/// Positions that put `moved` between two rows of the whole order, which is the
/// order without them. Other rows only move when there is no room left.
pub fn position_between(
    order: &[(PageId, f64)],
    index: usize,
    moved: &[PageId],
) -> Vec<(PageId, f64)> {
    let before = index
        .checked_sub(1)
        .and_then(|before| order.get(before))
        .map(|(_, position)| *position);
    let after = order.get(index).map(|(_, position)| *position);
    let count = moved.len() as f64;
    let (start, step) = match (before, after) {
        (Some(before), Some(after)) => (before, (after - before) / (count + 1.)),
        (Some(before), None) => (before, 1.),
        (None, Some(after)) => (after - count - 1., 1.),
        (None, None) => (0., 1.),
    };
    let new: Vec<_> = (1..)
        .zip(moved)
        .map(|(place, row)| (*row, start + step * f64::from(place)))
        .collect();
    let mut last = before;
    let mut has_room = true;
    for position in new
        .iter()
        .map(|(_, position)| Some(*position))
        .chain([after])
    {
        has_room &= position.is_none() || last.is_none_or(|last| position > Some(last));
        last = position;
    }
    if has_room {
        return new;
    }
    let (first, rest) = order.split_at(index.min(order.len()));
    let first = first.iter().map(|(row, _)| *row);
    let rest = rest.iter().map(|(row, _)| *row);
    let all = first.chain(moved.iter().copied()).chain(rest);
    all.zip((0..).map(f64::from)).collect()
}
