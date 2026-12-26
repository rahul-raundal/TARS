//! The numbers behind a chart.

use std::sync::Arc;

use tars_core::{Color, PageId};

use super::{Chart, ChartAxis, ChartKind, ChartSort};
use crate::{
    GroupKey, Grouping, NumberFormat, Property, Query, Row, Total, query::title_of, total::Figure,
};

/// The most that a chart shows, as in Notion.
const MOST_PARTS: usize = 200;
const MOST_SPLITS: usize = 50;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartData {
    pub parts: Vec<ChartPart>,
    /// Only one without a name if the parts are not split.
    pub splits: Vec<ChartSplit>,
    /// Everything together.
    pub total: f64,
    pub rows: Vec<PageId>,
    pub format: NumberFormat,
    /// What the parts and their size are, for the names of the axes.
    pub by_name: Arc<str>,
    pub value_name: Arc<str>,
    /// The groups that the user hid, with their names.
    pub hidden: Vec<(GroupKey, Arc<str>)>,
    /// How many parts there were no room for.
    pub left_out: usize,
}

/// A bar, a point or a slice.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartPart {
    pub key: GroupKey,
    pub name: Arc<str>,
    pub color: Option<Color>,
    /// One for each split.
    pub values: Vec<f64>,
    pub rows: Vec<Vec<PageId>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartSplit {
    pub key: Option<GroupKey>,
    pub name: Arc<str>,
    pub color: Option<Color>,
}

impl ChartPart {
    pub fn sum(&self) -> f64 {
        self.values.iter().sum()
    }
}

impl ChartAxis {
    fn grouping(&self) -> Grouping {
        Grouping {
            property: self.property,
            unit: self.unit,
            hide_empty: false,
            descending: false,
            order: Vec::new(),
            hidden: Vec::new(),
            closed: Vec::new(),
            total: None,
        }
    }
}

impl Query {
    fn chart_axis<'a>(&'a self, axis: &ChartAxis) -> Option<(Grouping, &'a Property)> {
        Some((axis.grouping(), self.schema.property(axis.property)?))
    }

    fn chart_value(&self, chart: &Chart, rows: &[&Row]) -> f64 {
        let value = chart
            .value
            .and_then(|(id, total)| Some((self.schema.property(id)?, total)));
        let Some((property, total)) = value else {
            return rows.len() as f64;
        };
        let cells: Vec<_> = rows
            .iter()
            .map(|row| {
                let value = row.cell(property, &self.clock.zone)?;
                Some(value.into_owned())
            })
            .collect();
        match total.figure(property, &cells, self.clock.today) {
            Some(Figure::Count(count)) => count as f64,
            Some(Figure::Percent(number) | Figure::Number(number)) => number,
            Some(Figure::Date(_) | Figure::Dates(..)) | None => 0.,
        }
    }

    /// The axis that a chart uses: the chosen one, or the first that works.
    pub fn chart_by(&self, chart: &Chart) -> Option<ChartAxis> {
        let chosen = chart.by.clone();
        chosen
            .filter(|axis| self.schema.property(axis.property).is_some())
            .or_else(|| {
                let has_choices = |property: &&Property| !property.kind.choices().is_empty();
                let first = self.schema.live().find(has_choices);
                first
                    .or_else(|| self.schema.live().find(|one| ChartAxis::new(one).is_some()))
                    .and_then(ChartAxis::new)
            })
    }

    pub(crate) fn chart(&self, chart: &Chart, rows: &[&Row]) -> ChartData {
        let mut data = ChartData {
            total: self.chart_value(chart, rows),
            rows: rows.iter().map(|row| row.page).collect(),
            value_name: "Count".into(),
            ..ChartData::default()
        };
        if let Some((property, total)) = chart
            .value
            .and_then(|(id, total)| Some((self.schema.property(id)?, total)))
        {
            data.value_name = format!("{} of {}", total.label(), property.name).into();
            data.format = property.number_format();
            if total.is_percent() {
                data.format.style = crate::NumberStyle::Percent;
            } else if !matches!(
                total,
                Total::Sum
                    | Total::Average
                    | Total::Median
                    | Total::Min
                    | Total::Max
                    | Total::Range
            ) {
                data.format = NumberFormat::default();
            }
        }
        if chart.kind == ChartKind::Number {
            return data;
        }
        let Some(axis) = self.chart_by(chart) else {
            return data;
        };
        let Some((by, property)) = self.chart_axis(&axis) else {
            return data;
        };
        data.by_name = property.name.clone();
        let can_split = chart.kind != ChartKind::Donut;
        let split = chart
            .split
            .as_ref()
            .filter(|split| can_split && split.property != axis.property);
        let split = split.and_then(|split| Some((split, self.chart_axis(split)?)));
        let name = |grouping: &Grouping, property: &Property, key: &GroupKey, rows: &[&Row]| {
            title_of(key, Some(property), rows)
                .unwrap_or_else(|| grouping.label(key, property, self.clock.today).into())
        };
        if let Some((split, (grouping, property))) = &split {
            for (key, rows) in self.groups(grouping, property, rows) {
                if !rows.is_empty()
                    && !split.hidden.contains(&key)
                    && data.splits.len() < MOST_SPLITS
                {
                    data.splits.push(ChartSplit {
                        name: name(grouping, property, &key, &rows),
                        color: grouping.color(&key, property),
                        key: Some(key),
                    });
                }
            }
        } else {
            data.splits.push(ChartSplit::default());
        }
        for (key, rows) in self.groups(&by, property, rows) {
            let label = name(&by, property, &key, &rows);
            if axis.hidden.contains(&key) {
                data.hidden.push((key, label));
                continue;
            }
            let rows: Vec<Vec<&Row>> = match &split {
                None => vec![rows],
                Some((_, (grouping, property))) => {
                    let mut groups = self.groups(grouping, property, &rows);
                    data.splits
                        .iter()
                        .map(|split| {
                            let place = groups
                                .iter()
                                .position(|(key, _)| Some(key) == split.key.as_ref());
                            place.map_or_else(Vec::new, |place| groups.swap_remove(place).1)
                        })
                        .collect()
                }
            };
            data.parts.push(ChartPart {
                name: label,
                color: by.color(&key, property),
                values: rows
                    .iter()
                    .map(|rows| self.chart_value(chart, rows))
                    .collect(),
                rows: rows
                    .iter()
                    .map(|rows| rows.iter().map(|row| row.page).collect())
                    .collect(),
                key,
            });
        }
        if chart.omit_zero || chart.kind == ChartKind::Donut {
            data.parts
                .retain(|part| part.values.iter().any(|value| *value != 0.));
        }
        match chart.sort {
            ChartSort::Order => {}
            ChartSort::OrderBack => data.parts.reverse(),
            ChartSort::Smallest => data.parts.sort_by(|a, b| a.sum().total_cmp(&b.sum())),
            ChartSort::Largest => data.parts.sort_by(|a, b| b.sum().total_cmp(&a.sum())),
        }
        data.left_out = data.parts.len().saturating_sub(MOST_PARTS);
        data.parts.truncate(MOST_PARTS);
        if chart.can_run() && chart.running {
            for index in 1..data.parts.len() {
                let (before, after) = data.parts.split_at_mut(index);
                for (value, before) in after[0].values.iter_mut().zip(&before[index - 1].values) {
                    *value += before;
                }
            }
        }
        data
    }
}

impl Chart {
    /// Whether the parts of something add up to all of it.
    pub const fn adds_up(&self) -> bool {
        matches!(
            self.value,
            None | Some((
                _,
                Total::Sum
                    | Total::CountAll
                    | Total::CountValues
                    | Total::CountEmpty
                    | Total::CountNotEmpty
            ))
        )
    }

    /// Whether each point can also have everything before it: only counts and
    /// sums can be added up, and only in order.
    pub const fn can_run(&self) -> bool {
        let is_sum = self.adds_up();
        let has_order = matches!(
            self.kind,
            ChartKind::Bars | ChartKind::SideBars | ChartKind::Line
        );
        is_sum && has_order && matches!(self.sort, ChartSort::Order)
    }
}
