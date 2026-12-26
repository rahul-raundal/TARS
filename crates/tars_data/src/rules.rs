//! Filters inside each other, and colours by rule.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tars_core::{Color, PropertyId};

use crate::{Clock, Filter, Property, Row, Schema};

/// Filters that all have to fit, or only one of them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilterGroup {
    /// Whether one is enough.
    pub any: bool,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    One(Filter),
    Group(FilterGroup),
}

/// A rule with everything it needs, so that it can be asked about many rows.
enum Ready<'a> {
    One(&'a Filter, &'a Property),
    Group(bool, Vec<Self>),
}

impl Ready<'_> {
    fn fits(&self, row: &Row, clock: &Clock) -> bool {
        match self {
            Self::One(filter, property) => {
                filter.fits(row.cell(property, &clock.zone).as_deref(), clock.today)
            }
            Self::Group(true, rules) => rules.iter().any(|rule| rule.fits(row, clock)),
            Self::Group(false, rules) => rules.iter().all(|rule| rule.fits(row, clock)),
        }
    }
}

impl FilterGroup {
    /// How many groups can be inside each other, with the outer one.
    pub const DEEPEST: usize = 3;

    pub fn is_empty(&self) -> bool {
        self.rules.iter().all(|rule| match rule {
            Rule::One(_) => false,
            Rule::Group(group) => group.is_empty(),
        })
    }

    /// How many filters are in it.
    pub fn count(&self) -> usize {
        self.rules
            .iter()
            .map(|rule| match rule {
                Rule::One(_) => 1,
                Rule::Group(group) => group.count(),
            })
            .sum()
    }

    /// The group at a place, where each number is a rule of the one before.
    pub fn group_at(&mut self, path: &[usize]) -> Option<&mut Self> {
        let Some((first, rest)) = path.split_first() else {
            return Some(self);
        };
        match self.rules.get_mut(*first)? {
            Rule::Group(group) => group.group_at(rest),
            Rule::One(_) => None,
        }
    }

    /// Drops filters that `keep` says no to, and groups that end up empty.
    pub(crate) fn retain(&mut self, keep: &mut impl FnMut(&mut Filter) -> bool) {
        self.rules.retain_mut(|rule| match rule {
            Rule::One(filter) => keep(filter),
            Rule::Group(group) => {
                group.retain(keep);
                !group.rules.is_empty()
            }
        });
    }

    /// Rules without a value, or about a deleted property, say nothing.
    fn ready<'a>(&'a self, schema: &'a Schema) -> Option<Ready<'a>> {
        let rules: Vec<_> = self
            .rules
            .iter()
            .filter_map(|rule| match rule {
                Rule::One(filter) if filter.is_ready() => {
                    Some(Ready::One(filter, schema.property(filter.property)?))
                }
                Rule::One(_) => None,
                Rule::Group(group) => group.ready(schema),
            })
            .collect();
        (!rules.is_empty()).then_some(Ready::Group(self.any, rules))
    }

    /// Keeps the rows that fit.
    pub fn fitting<'a>(&self, schema: &Schema, clock: &Clock, rows: Vec<&'a Row>) -> Vec<&'a Row> {
        let Some(ready) = self.ready(schema) else {
            return rows;
        };
        let fits = |row: &&Row| ready.fits(row, clock);
        rows.into_iter().filter(fits).collect()
    }
}

/// Colours rows, or one of their cells, when a filter fits. The first rule
/// that fits wins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorRule {
    pub filter: Filter,
    pub color: Color,
    /// The cell to colour. The whole row if there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<PropertyId>,
}

/// The colours of one row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowColors {
    pub row: Option<Color>,
    pub cells: Vec<(PropertyId, Color)>,
}

impl ColorRule {
    /// `None` if no rule fits.
    pub(crate) fn colors(
        rules: &[(&Self, &Property)],
        row: &Row,
        clock: &Clock,
    ) -> Option<Arc<RowColors>> {
        let mut colors = RowColors::default();
        for (rule, property) in rules {
            let is_done = match rule.cell {
                None => colors.row.is_some(),
                Some(cell) => colors.cells.iter().any(|(other, _)| *other == cell),
            };
            let value = || row.cell(property, &clock.zone);
            if is_done || !rule.filter.fits(value().as_deref(), clock.today) {
                continue;
            }
            match rule.cell {
                None => colors.row = Some(rule.color),
                Some(cell) => colors.cells.push((cell, rule.color)),
            }
        }
        (colors != RowColors::default()).then(|| Arc::new(colors))
    }
}
