//! Works out what a view shows. It can take a while with many rows, so call it
//! off the main thread.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use tars_core::{PageId, PropertyId, ViewId};

use crate::{
    Clock, GroupKey, Grouping, Layout, Moment, Property, PropertyKind, Row, Schema, Total, Value,
    View,
};

/// Everything that decides what a view shows, apart from the rows.
#[derive(Debug, Clone)]
pub struct Query {
    pub schema: Arc<Schema>,
    pub view: ViewId,
    /// What was typed in the search box.
    pub search: String,
    pub clock: Clock,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShownRows {
    /// Only one, without a key, if the view is not grouped.
    pub groups: Vec<ShownGroup>,
    /// Groups that the user hid, with how many rows they have.
    pub hidden: Vec<(GroupKey, usize)>,
    /// How many different rows are shown.
    pub count: usize,
    pub totals: Vec<(PropertyId, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShownGroup {
    pub key: Option<GroupKey>,
    pub rows: Vec<PageId>,
    /// Beside the heading.
    pub total: String,
    /// Under the columns of a table.
    pub totals: Vec<(PropertyId, String)>,
}

/// Something to compare rows by. Empty cells come last in both directions.
#[derive(Debug, PartialEq)]
enum SortKey {
    Text(String),
    Number(f64),
    /// The place of an option in its list, or a time in milliseconds.
    Place(i64),
    Moment(Moment),
}

impl SortKey {
    fn new(row: &Row, property: &Property, query: &Query) -> Option<Self> {
        match &property.kind {
            // To the millisecond, not the minute that is shown.
            PropertyKind::CreatedTime(_) => {
                return Some(Self::Place(row.created_at.as_millisecond()));
            }
            PropertyKind::EditedTime(_) => {
                return Some(Self::Place(row.edited_at.as_millisecond()));
            }
            PropertyKind::Checkbox => {
                let is_checked = row.cell(property, &query.clock.zone).is_some();
                return Some(Self::Place(is_checked.into()));
            }
            PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Number(_)
            | PropertyKind::Select(_)
            | PropertyKind::MultiSelect(_)
            | PropertyKind::Status(_)
            | PropertyKind::Date(_)
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::Files
            | PropertyKind::UniqueId { .. } => {}
        }
        let place = |id| {
            let place = property
                .kind
                .choices()
                .iter()
                .position(|one| one.id == id)?;
            i64::try_from(place).ok().map(Self::Place)
        };
        match &*row.cell(property, &query.clock.zone)? {
            Value::Text(text) => Some(Self::Text(text.to_lowercase())),
            Value::Number(number) => Some(Self::Number(*number)),
            Value::Choice(id) => place(*id),
            Value::Choices(ids) => ids.iter().find_map(|id| place(*id)),
            Value::Date(date) => Some(Self::Moment(date.start)),
            Value::Checked => Some(Self::Place(1)),
            Value::Files(files) => Some(Self::Text(files.first()?.name().to_lowercase())),
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Place(a), Self::Place(b)) => a.cmp(b),
            (Self::Moment(a), Self::Moment(b)) => a.at().cmp(&b.at()),
            // Keys of one property are all of the same kind.
            _ => Ordering::Equal,
        }
    }
}

impl Query {
    fn view(&self) -> Option<&View> {
        self.schema.view(self.view)
    }

    pub fn run(&self, rows: &[Row]) -> ShownRows {
        let Some(view) = self.view() else {
            return ShownRows::default();
        };
        let rows = self.sorted(view, self.fitting(view, rows));
        let grouping = view
            .grouping
            .as_ref()
            .and_then(|grouping| Some((grouping, self.schema.property(grouping.property)?)));
        let totals: Vec<_> = match view.layout {
            Layout::Table => view
                .totals
                .iter()
                .filter_map(|(id, total)| Some((self.schema.property(*id)?, *total)))
                .collect(),
            Layout::Board | Layout::List | Layout::Gallery => Vec::new(),
        };
        let mut shown = ShownRows {
            count: rows.len(),
            totals: self.totals(&totals, &rows),
            ..ShownRows::default()
        };
        let Some((grouping, property)) = grouping else {
            shown.groups.push(ShownGroup {
                rows: rows.iter().map(|row| row.page).collect(),
                ..ShownGroup::default()
            });
            return shown;
        };
        for (key, rows) in self.groups(grouping, property, &rows) {
            if grouping.hidden.contains(&key) {
                shown.hidden.push((key, rows.len()));
                continue;
            }
            if rows.is_empty() && grouping.hide_empty {
                continue;
            }
            let total = grouping
                .total
                .and_then(|(id, total)| Some(self.total(self.schema.property(id)?, total, &rows)))
                .unwrap_or_else(|| rows.len().to_string());
            shown.groups.push(ShownGroup {
                key: Some(key),
                total,
                totals: self.totals(&totals, &rows),
                rows: rows.iter().map(|row| row.page).collect(),
            });
        }
        shown
    }

    /// The rows that pass every filter and the search.
    fn fitting<'a>(&self, view: &View, rows: &'a [Row]) -> Vec<&'a Row> {
        let filters: Vec<_> = view
            .filters
            .iter()
            .filter(|filter| filter.is_ready())
            .filter_map(|filter| Some((filter, self.schema.property(filter.property)?)))
            .collect();
        let search = self.search.trim().to_lowercase();
        let today = self.clock.today;
        rows.iter()
            .filter(|row| {
                filters.iter().all(|(filter, property)| {
                    let value = row.cell(property, &self.clock.zone);
                    filter.fits(value.as_deref(), today)
                })
            })
            .filter(|row| {
                search.is_empty()
                    || row.title.to_lowercase().contains(&search)
                    || self.schema.live().any(|property| {
                        !property.is_title()
                            && property.kind != PropertyKind::Checkbox
                            && row.cell(property, &self.clock.zone).is_some_and(|value| {
                                let text = property.text(&value, today);
                                text.to_lowercase().contains(&search)
                            })
                    })
            })
            .collect()
    }

    fn sorted<'a>(&self, view: &View, rows: Vec<&'a Row>) -> Vec<&'a Row> {
        let sorts: Vec<_> = view
            .sorts
            .iter()
            .filter_map(|sort| Some((self.schema.property(sort.property)?, sort.descending)))
            .collect();
        // Reading a cell costs more than comparing, so it is done once.
        let mut keyed: Vec<_> = rows
            .into_iter()
            .map(|row| {
                let keys: Vec<_> = sorts
                    .iter()
                    .map(|(property, _)| SortKey::new(row, property, self))
                    .collect();
                (keys, row)
            })
            .collect();
        keyed.sort_by(|(a, row_a), (b, row_b)| {
            for ((a, b), (_, descending)) in a.iter().zip(b).zip(&sorts) {
                let order = match (a, b) {
                    (Some(a), Some(b)) if *descending => b.compare(a),
                    (Some(a), Some(b)) => a.compare(b),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                };
                if order.is_ne() {
                    return order;
                }
            }
            let by_hand = row_a.values.position.total_cmp(&row_b.values.position);
            by_hand.then_with(|| row_a.page.cmp(&row_b.page))
        });
        keyed.into_iter().map(|(_, row)| row).collect()
    }

    /// Every group in order, with its rows in the order they came.
    fn groups<'a>(
        &self,
        grouping: &Grouping,
        property: &Property,
        rows: &[&'a Row],
    ) -> Vec<(GroupKey, Vec<&'a Row>)> {
        let mut groups: Vec<(GroupKey, Vec<&Row>)> = grouping
            .fixed_keys(property)
            .into_iter()
            .map(|key| (key, Vec::new()))
            .collect();
        let fixed = groups.len();
        let mut places: HashMap<GroupKey, usize> = groups
            .iter()
            .enumerate()
            .map(|(place, (key, _))| (key.clone(), place))
            .collect();
        for row in rows {
            let value = row.cell(property, &self.clock.zone);
            for key in grouping.keys(property, value.as_deref()) {
                let place = *places.entry(key).or_insert_with_key(|key| {
                    groups.push((key.clone(), Vec::new()));
                    groups.len() - 1
                });
                groups[place].1.push(row);
            }
        }
        // Groups made from values are in the order of those values.
        groups[fixed..].sort_by(|(a, _), (b, _)| match (a, b) {
            (GroupKey::Empty, GroupKey::Empty) => Ordering::Equal,
            (GroupKey::Empty, _) => Ordering::Less,
            (_, GroupKey::Empty) => Ordering::Greater,
            (GroupKey::Text(a), GroupKey::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
            (GroupKey::Number(a), GroupKey::Number(b)) => a.0.total_cmp(&b.0),
            (GroupKey::Day(a), GroupKey::Day(b)) => a.cmp(b),
            _ => Ordering::Equal,
        });
        if grouping.descending {
            groups.reverse();
        }
        if !grouping.order.is_empty() {
            let place = |key: &GroupKey| {
                let place = grouping.order.iter().position(|other| other == key);
                place.unwrap_or(usize::MAX)
            };
            groups.sort_by_key(|(key, _)| place(key));
        }
        groups
    }

    fn total(&self, property: &Property, total: Total, rows: &[&Row]) -> String {
        let cells: Vec<_> = rows
            .iter()
            .map(|row| {
                let value = row.cell(property, &self.clock.zone)?;
                Some(value.into_owned())
            })
            .collect();
        total.of(property, &cells, self.clock.today)
    }

    fn totals(&self, totals: &[(&Property, Total)], rows: &[&Row]) -> Vec<(PropertyId, String)> {
        totals
            .iter()
            .map(|(property, total)| (property.id, self.total(property, *total, rows)))
            .collect()
    }
}

/// What a new row needs so that the view shows it, in the group where it was
/// made. The title comes apart, as it belongs to the page.
pub fn new_row_values(
    schema: &Schema,
    view: ViewId,
    group: Option<&GroupKey>,
    clock: &Clock,
) -> (Option<Arc<str>>, BTreeMap<PropertyId, Value>) {
    let mut cells = BTreeMap::new();
    let Some(view) = schema.view(view) else {
        return (None, cells);
    };
    let mut filled = HashSet::new();
    for filter in &view.filters {
        let Some(property) = schema.property(filter.property) else {
            continue;
        };
        if filled.insert(property.id)
            && let Some(value) = filter.value_for_new_row(property, clock.today)
        {
            cells.insert(property.id, value);
        }
    }
    if let (Some(key), Some(grouping)) = (group, &view.grouping)
        && let Some(property) = schema.property(grouping.property)
    {
        match grouping.value_in(key, property, cells.get(&property.id), None) {
            Some(Some(value)) => _ = cells.insert(property.id, value),
            Some(None) => _ = cells.remove(&property.id),
            None => {}
        }
    }
    let title = schema.title().and_then(|title| cells.remove(&title.id));
    let title = match title {
        Some(Value::Text(text)) => Some(text),
        _ => None,
    };
    (title, cells)
}
