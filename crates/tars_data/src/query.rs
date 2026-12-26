//! Works out what a view shows. It can take a while with many rows, so call it
//! off the main thread.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use tars_core::{PageId, PropertyId, ViewId};

use crate::{
    ChartData, Clock, ColorRule, GroupKey, Grouping, Layout, Moment, Nesting, Property,
    PropertyKind, PropertyType, Row, RowColors, Rule, Schema, Total, Value, View, rich::plain,
    tasks::nested,
};

type Children<'a> = HashMap<PageId, Vec<&'a Row>>;

fn pages_of(children: Children<'_>) -> HashMap<PageId, Vec<PageId>> {
    children
        .into_iter()
        .map(|(parent, rows)| (parent, rows.iter().map(|row| row.page).collect()))
        .collect()
}

fn with_children<'a>(rows: &[&'a Row], children: &Children<'a>) -> Vec<&'a Row> {
    let mut all = rows.to_vec();
    let mut next = 0;
    while let Some(row) = all.get(next) {
        next += 1;
        if let Some(children) = children.get(&row.page) {
            all.extend(children);
        }
    }
    all
}

/// The title of the page that a group is about, which its rows know.
pub(crate) fn title_of(
    key: &GroupKey,
    property: Option<&Property>,
    rows: &[&Row],
) -> Option<Arc<str>> {
    let GroupKey::Page(page) = key else {
        return None;
    };
    let value = rows.first()?.worked_out.get(&property?.id)?;
    let Value::Links(links) = value else {
        return None;
    };
    let link = links.iter().find(|link| link.page == *page)?;
    Some(link.label().into())
}

/// Everything that decides what a view shows, apart from the rows.
#[derive(Debug, Clone)]
pub struct Query {
    pub schema: Arc<Schema>,
    pub view: ViewId,
    /// What was typed in the search box.
    pub search: String,
    pub clock: Clock,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShownRows {
    /// Only one, without a key, if the view is not grouped.
    pub groups: Vec<ShownGroup>,
    /// Groups that the user hid, with how many rows they have.
    pub hidden: Vec<(GroupKey, usize)>,
    /// How many different rows are shown.
    pub count: usize,
    pub totals: Vec<(PropertyId, String)>,
    /// The sub-items of each row that has some. They are in no group.
    pub children: HashMap<PageId, Vec<PageId>>,
    pub colors: HashMap<PageId, Arc<RowColors>>,
    /// Only if the view is a chart.
    pub chart: Option<ChartData>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShownGroup {
    pub key: Option<GroupKey>,
    /// The title of the page that the key is about.
    pub title: Option<Arc<str>>,
    pub rows: Vec<PageId>,
    /// The same rows in smaller groups, if the view has them.
    pub inner: Vec<Self>,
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
        // To the millisecond, not the minute that is shown.
        if let PropertyKind::CreatedTime(_) = property.kind {
            return Some(Self::Place(row.created_at.as_millisecond()));
        }
        if let PropertyKind::EditedTime(_) = property.kind {
            return Some(Self::Place(row.edited_at.as_millisecond()));
        }
        if property.kind.acts_as() == PropertyType::Checkbox {
            let is_checked = row.cell(property, &query.clock.zone).is_some();
            return Some(Self::Place(is_checked.into()));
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
            Value::Links(links) => Some(Self::Text(links.first()?.label().to_lowercase())),
            Value::Rich(pieces) => Some(Self::Text(plain(pieces).to_lowercase())),
            Value::Pages(_) | Value::Problem(_) => None,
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
        let (rows, children) = self.nested(view, rows);
        let mut shown = ShownRows {
            count: rows.len() + children.values().map(Vec::len).sum::<usize>(),
            colors: self.colors(view, &rows, &children),
            ..ShownRows::default()
        };
        if view.layout == Layout::Chart {
            shown.chart = Some(self.chart(&view.chart, &rows));
        }
        let totals: Vec<_> = match view.layout {
            Layout::Table | Layout::Timeline => view
                .totals
                .iter()
                .filter_map(|(id, total)| Some((self.schema.property(*id)?, *total)))
                .collect(),
            Layout::Board
            | Layout::List
            | Layout::Gallery
            | Layout::Calendar
            | Layout::Chart
            | Layout::Form => Vec::new(),
        };
        // Totals are about sub-items too.
        if !totals.is_empty() {
            shown.totals = self.totals(&totals, &with_children(&rows, &children));
        }
        let property = |grouping: &Grouping| self.schema.property(grouping.property);
        // These layouts have no headings.
        let can_group = !matches!(view.layout, Layout::Calendar | Layout::Chart | Layout::Form);
        let grouping = view.grouping.as_ref().filter(|_| can_group);
        let Some((grouping, by)) = grouping.and_then(|one| Some((one, property(one)?))) else {
            shown.groups.push(ShownGroup {
                rows: rows.iter().map(|row| row.page).collect(),
                ..ShownGroup::default()
            });
            shown.children = pages_of(children);
            return shown;
        };
        let inner = view
            .sub_grouping
            .as_ref()
            .filter(|inner| inner.property != grouping.property)
            .and_then(|inner| Some((inner, property(inner)?)));
        let group = |grouping: &Grouping, key: GroupKey, rows: &[&Row]| {
            let total = grouping
                .total
                .and_then(|(id, total)| Some(self.total(self.schema.property(id)?, total, rows)))
                .unwrap_or_else(|| rows.len().to_string());
            ShownGroup {
                title: title_of(&key, self.schema.property(grouping.property), rows),
                key: Some(key),
                total,
                totals: if totals.is_empty() {
                    Vec::new()
                } else {
                    self.totals(&totals, &with_children(rows, &children))
                },
                rows: rows.iter().map(|row| row.page).collect(),
                inner: Vec::new(),
            }
        };
        for (key, rows) in self.groups(grouping, by, &rows) {
            if grouping.hidden.contains(&key) {
                shown.hidden.push((key, rows.len()));
                continue;
            }
            if rows.is_empty() && grouping.hide_empty {
                continue;
            }
            let mut one = group(grouping, key, &rows);
            if let Some((inner, by)) = inner {
                for (key, rows) in self.groups(inner, by, &rows) {
                    // Every column of a board needs the same groups.
                    let is_empty =
                        rows.is_empty() && (inner.hide_empty || view.layout != Layout::Board);
                    if !inner.hidden.contains(&key) && !is_empty {
                        one.inner.push(group(inner, key, &rows));
                    }
                }
            }
            shown.groups.push(one);
        }
        shown.children = pages_of(children);
        shown
    }

    /// The rows that are not under others, and those that are.
    fn nested<'a>(&self, view: &View, rows: Vec<&'a Row>) -> (Vec<&'a Row>, Children<'a>) {
        let Some(items) = self.schema.sub_items() else {
            return (rows, Children::new());
        };
        let has_parent = |row: &&Row| row.values.cells.contains_key(&items.parent);
        match view.nesting {
            Nesting::Nested => {}
            Nesting::Flat => return (rows, Children::new()),
            Nesting::ParentsOnly => {
                let parents = rows.into_iter().filter(|row| !has_parent(row));
                return (parents.collect(), Children::new());
            }
            Nesting::SubItemsOnly => {
                return (
                    rows.into_iter().filter(has_parent).collect(),
                    Children::new(),
                );
            }
        }
        let can_nest = match view.layout {
            Layout::Table | Layout::Board | Layout::List | Layout::Gallery | Layout::Timeline => {
                true
            }
            // Every item has a day of its own.
            Layout::Calendar | Layout::Chart | Layout::Form => false,
        };
        // What was searched for has to be found wherever it is.
        if !can_nest || !self.search.trim().is_empty() {
            return (rows, Children::new());
        }
        let (tops, mut below) = nested(&rows, items);
        let by_page: HashMap<_, _> = rows.iter().map(|row| (row.page, *row)).collect();
        let children = below.drain().map(|(parent, children)| {
            let children = children.iter().filter_map(|child| by_page.get(child));
            (parent, children.copied().collect())
        });
        let children = children.collect();
        let tops = rows.into_iter().filter(|row| tops.contains(&row.page));
        (tops.collect(), children)
    }

    fn colors(
        &self,
        view: &View,
        rows: &[&Row],
        children: &Children<'_>,
    ) -> HashMap<PageId, Arc<RowColors>> {
        let rules: Vec<_> = view
            .colors
            .iter()
            .filter(|rule| rule.filter.is_ready())
            .filter_map(|rule| Some((rule, self.schema.property(rule.filter.property)?)))
            .collect();
        if rules.is_empty() {
            return HashMap::new();
        }
        let all = rows.iter().chain(children.values().flatten());
        all.filter_map(|row| Some((row.page, ColorRule::colors(&rules, row, &self.clock)?)))
            .collect()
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
        let rows = rows
            .iter()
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
                            && property.kind.acts_as() != PropertyType::Checkbox
                            && row.cell(property, &self.clock.zone).is_some_and(|value| {
                                let text = property.text(&value, today);
                                text.to_lowercase().contains(&search)
                            })
                    })
            })
            .collect();
        view.advanced.fitting(&self.schema, &self.clock, rows)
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
    pub(crate) fn groups<'a>(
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
            // Pages are in the order in which the rows lead to them.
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
/// made: the outer group, and the one inside it. The title comes apart, as it belongs to the page.
pub fn new_row_values(
    schema: &Schema,
    view: ViewId,
    groups: &[GroupKey],
    clock: &Clock,
) -> (Option<Arc<str>>, BTreeMap<PropertyId, Value>) {
    let mut cells = BTreeMap::new();
    let Some(view) = schema.view(view) else {
        return (None, cells);
    };
    let mut filled = HashSet::new();
    let needed = view.advanced.rules.iter().filter_map(|rule| match rule {
        // If one of several is enough, there is no telling which.
        Rule::One(filter) if !view.advanced.any => Some(filter),
        Rule::One(_) | Rule::Group(_) => None,
    });
    for filter in view.filters.iter().chain(needed) {
        let Some(property) = schema.property(filter.property) else {
            continue;
        };
        if filled.insert(property.id)
            && let Some(value) = filter.value_for_new_row(property, clock.today)
        {
            cells.insert(property.id, value);
        }
    }
    let groupings = [&view.grouping, &view.sub_grouping].into_iter().flatten();
    for (key, grouping) in groups.iter().zip(groupings) {
        let Some(property) = schema.property(grouping.property) else {
            continue;
        };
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
