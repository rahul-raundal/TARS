//! Sub-items and dependencies, which are relations of a database to itself
//! with a meaning.

use std::collections::{HashMap, HashSet, VecDeque};

use jiff::{SignedDuration, ToSpan as _, civil::Weekday};
use serde::{Deserialize, Serialize};
use tars_core::{PageId, PropertyId};

use crate::{
    CellChange, DateValue, Moment, Property, PropertyKind, PropertyType, Relation, Row, Schema,
    Table, Value,
};

/// The two sides of the relation between items and their sub-items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubItems {
    pub parent: PropertyId,
    pub children: PropertyId,
}

/// Which items a view shows, and how.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Nesting {
    /// Sub-items are under their parent and can be hidden there.
    #[default]
    Nested,
    /// All items look the same.
    Flat,
    ParentsOnly,
    SubItemsOnly,
}

impl Nesting {
    pub const ALL: [Self; 4] = [
        Self::Nested,
        Self::Flat,
        Self::ParentsOnly,
        Self::SubItemsOnly,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Nested => "Nested in toggle",
            Self::Flat => "Flattened list",
            Self::ParentsOnly => "Parents only",
            Self::SubItemsOnly => "Sub-items only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dependencies {
    pub blocked_by: PropertyId,
    pub blocking: PropertyId,
    pub date: PropertyId,
    #[serde(default)]
    pub shift: Shift,
    #[serde(default)]
    pub avoid_weekends: bool,
}

/// What happens to the dates of blocked items when a date changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shift {
    #[default]
    WhenOverlapping,
    KeepGap,
    Never,
}

impl Shift {
    pub const ALL: [Self; 3] = [Self::WhenOverlapping, Self::KeepGap, Self::Never];

    pub const fn label(self) -> &'static str {
        match self {
            Self::WhenOverlapping => "Shift only when dates overlap",
            Self::KeepGap => "Shift & maintain time between items",
            Self::Never => "Do not automatically shift",
        }
    }
}

impl Schema {
    /// Adds both sides of a relation of a database to itself.
    fn add_pair(
        &mut self,
        database: PageId,
        first: (&str, bool),
        second: (&str, bool),
    ) -> (PropertyId, PropertyId) {
        let new = |schema: &Self, (name, one): (&str, bool)| {
            let relation = Relation {
                database: Some(database),
                other: None,
                one,
            };
            Property::new(schema.free_name(name), PropertyKind::Relation(relation))
        };
        let mut a = new(self, first);
        let mut b = new(self, second);
        let (a_id, b_id) = (a.id, b.id);
        for (property, other) in [(&mut a, b_id), (&mut b, a_id)] {
            if let PropertyKind::Relation(relation) = &mut property.kind {
                relation.other = Some(other);
            }
        }
        self.insert(a);
        self.insert(b);
        (a_id, b_id)
    }

    /// Whether both sides of a relation are still there.
    fn has_pair(&self, a: PropertyId, b: PropertyId) -> bool {
        let is_there = |id| {
            let property = self.property(id);
            property.is_some_and(|property| property.kind.relation().is_some())
        };
        is_there(a) && is_there(b)
    }

    /// `None` if they are off, or their properties were deleted.
    pub fn sub_items(&self) -> Option<SubItems> {
        self.sub_items
            .filter(|items| self.has_pair(items.parent, items.children))
    }

    pub fn dependencies(&self) -> Option<Dependencies> {
        self.dependencies.filter(|dependencies| {
            let is_date = |property: &Property| property.kind.kind() == PropertyType::Date;
            self.has_pair(dependencies.blocked_by, dependencies.blocking)
                && self.property(dependencies.date).is_some_and(is_date)
        })
    }

    pub fn turn_on_sub_items(&mut self, database: PageId) {
        if self.sub_items().is_none() {
            let (parent, children) =
                self.add_pair(database, ("Parent item", true), ("Sub-item", false));
            self.sub_items = Some(SubItems { parent, children });
        }
    }

    /// Needs a date, so one is added if the database has none.
    pub fn turn_on_dependencies(&mut self, database: PageId) {
        if self.dependencies().is_some() {
            return;
        }
        let date = self
            .live()
            .find(|property| property.kind.kind() == PropertyType::Date)
            .map(|property| property.id);
        let date = date.unwrap_or_else(|| self.add_property(PropertyType::Date));
        let (blocked_by, blocking) =
            self.add_pair(database, ("Blocked by", false), ("Blocking", false));
        self.dependencies = Some(Dependencies {
            blocked_by,
            blocking,
            date,
            shift: Shift::default(),
            avoid_weekends: false,
        });
    }
}

fn pages(value: Option<&Value>) -> &[PageId] {
    match value {
        Some(Value::Pages(pages)) => pages,
        _ => &[],
    }
}

/// Sub-items by their parent, only of rows that are shown. Returns the rows
/// that are not under another one, and all children. Every row is in one of
/// them exactly once, even if parents go round in a circle.
pub(crate) fn nested(
    rows: &[&Row],
    items: SubItems,
) -> (HashSet<PageId>, HashMap<PageId, Vec<PageId>>) {
    let shown: HashMap<_, _> = rows.iter().map(|row| (row.page, *row)).collect();
    let parent = |page: PageId| {
        let row = shown.get(&page)?;
        let parent = *pages(row.values.cells.get(&items.parent)).first()?;
        shown.contains_key(&parent).then_some(parent)
    };
    let mut tops = HashSet::new();
    let mut children: HashMap<PageId, Vec<PageId>> = HashMap::new();
    // Rows that surely have a top above them.
    let mut settled: HashSet<PageId> = HashSet::new();
    for row in rows {
        let mut path = vec![row.page];
        let mut at = row.page;
        while !settled.contains(&at) {
            match parent(at) {
                Some(above) if !path.contains(&above) => {
                    path.push(above);
                    at = above;
                }
                // The circle is cut here.
                _ => {
                    tops.insert(at);
                    break;
                }
            }
        }
        settled.extend(path);
    }
    for row in rows {
        if !tops.contains(&row.page)
            && let Some(above) = parent(row.page)
        {
            children.entry(above).or_default().push(row.page);
        }
    }
    (tops, children)
}

/// A row with every row below it, without going round in circles.
pub fn with_sub_items(table: &Table, row: PageId) -> Vec<PageId> {
    let mut found = vec![row];
    let Some(items) = table.schema.sub_items() else {
        return found;
    };
    let mut next = 0;
    while let Some(row) = found.get(next).copied() {
        next += 1;
        let values = table.rows.get(&row);
        for child in pages(values.and_then(|values| values.cells.get(&items.children))) {
            if !found.contains(child) && table.rows.contains_key(child) {
                found.push(*child);
            }
        }
    }
    found
}

fn is_weekend(moment: Moment) -> bool {
    matches!(moment.date.weekday(), Weekday::Saturday | Weekday::Sunday)
}

fn moved(moment: Moment, by: SignedDuration) -> Option<Moment> {
    let time = moment.at().checked_add(by).ok()?;
    Some(Moment {
        date: time.date(),
        time: moment.time.map(|_| time.time()),
    })
}

/// Goes on to Monday, or back to Friday.
fn off_weekend(moment: Moment, forward: bool) -> Option<Moment> {
    let mut moment = moment;
    while is_weekend(moment) {
        let step = if forward { 1.day() } else { -1.day() };
        moment.date = moment.date.checked_add(step).ok()?;
    }
    Some(moment)
}

/// When an item is over. An item without a time takes the whole day.
fn over(date: DateValue) -> Option<Moment> {
    let last = date.last();
    if last.time.is_some() {
        return Some(last);
    }
    Some(last.date.checked_add(1.day()).ok()?.into())
}

fn shifted(date: DateValue, by: SignedDuration, avoid_weekends: bool) -> Option<DateValue> {
    let mut start = moved(date.start, by)?;
    let mut end = match date.end {
        Some(end) => Some(moved(end, by)?),
        None => None,
    };
    if avoid_weekends {
        let forward = !by.is_negative();
        let on_weekday = off_weekend(start, forward)?;
        let extra = on_weekday.at().duration_since(start.at());
        start = on_weekday;
        if let Some(old) = end {
            // An end that has to leave the weekend leaves it forward, so that
            // it is never before the start.
            end = Some(off_weekend(moved(old, extra)?, true)?);
        }
    }
    Some(DateValue { start, end, ..date })
}

/// The new dates of everything that waits for an item whose date changed.
pub fn shift_blocked(
    table: &Table,
    row: PageId,
    old: Option<DateValue>,
    new: Option<DateValue>,
) -> Vec<CellChange> {
    let Some(dependencies) = table.schema.dependencies() else {
        return Vec::new();
    };
    let (Some(old), Some(new)) = (old, new) else {
        return Vec::new();
    };
    if dependencies.shift == Shift::Never || old == new {
        return Vec::new();
    }
    let cell = |row: PageId, property| table.rows.get(&row)?.cells.get(&property);
    let blocked = |row| pages(cell(row, dependencies.blocking));
    let date = |row| match cell(row, dependencies.date) {
        Some(Value::Date(date)) => Some(*date),
        _ => None,
    };

    // Everything after the item, and how many of its blockers are there too.
    let mut waits: HashMap<PageId, usize> = HashMap::new();
    let mut queue = VecDeque::from([row]);
    let mut seen = HashSet::from([row]);
    while let Some(at) = queue.pop_front() {
        for next in blocked(at) {
            if *next == row {
                continue;
            }
            *waits.entry(*next).or_default() += 1;
            if seen.insert(*next) {
                queue.push_back(*next);
            }
        }
    }

    // An item is only moved when all its blockers are done. Items that wait
    // for each other are never reached, so this always ends.
    let by = over(new)
        .zip(over(old))
        .map(|(new, old)| new.at().duration_since(old.at()));
    let mut dates = HashMap::from([(row, new)]);
    let mut changes = Vec::new();
    queue.push_back(row);
    while let Some(at) = queue.pop_front() {
        for next in blocked(at) {
            let Some(count) = waits.get_mut(next) else {
                continue;
            };
            *count = count.saturating_sub(1);
            if *count > 0 {
                continue;
            }
            waits.remove(next);
            queue.push_back(*next);
            let Some(own) = date(*next) else {
                continue;
            };
            let by = match dependencies.shift {
                Shift::KeepGap => by,
                Shift::WhenOverlapping | Shift::Never => {
                    let blockers = pages(cell(*next, dependencies.blocked_by)).iter();
                    let free = blockers
                        .filter_map(|blocker| over(*dates.get(blocker)?))
                        .max_by_key(|free| free.at());
                    free.filter(|free| free.at() > own.start.at())
                        .map(|free| free.at().duration_since(own.start.at()))
                }
            };
            let moved = by.and_then(|by| shifted(own, by, dependencies.avoid_weekends));
            let Some(moved) = moved.filter(|moved| *moved != own) else {
                continue;
            };
            dates.insert(*next, moved);
            changes.push(CellChange {
                row: *next,
                property: dependencies.date,
                value: Some(Value::Date(moved)),
            });
        }
    }
    changes
}
