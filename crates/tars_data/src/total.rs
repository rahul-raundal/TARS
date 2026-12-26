//! A number about a whole column.

use std::collections::HashSet;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::{Moment, NumberFormat, Property, PropertyType, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Total {
    CountAll,
    CountValues,
    CountUnique,
    CountEmpty,
    CountNotEmpty,
    PercentEmpty,
    PercentNotEmpty,
    Checked,
    Unchecked,
    PercentChecked,
    PercentUnchecked,
    Sum,
    Average,
    Median,
    Min,
    Max,
    Range,
    Earliest,
    Latest,
    DateRange,
}

const COUNTS: [Total; 7] = [
    Total::CountAll,
    Total::CountValues,
    Total::CountUnique,
    Total::CountEmpty,
    Total::CountNotEmpty,
    Total::PercentEmpty,
    Total::PercentNotEmpty,
];

/// A total before it is written down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Figure {
    Count(usize),
    /// A part of all rows, from 0 to 1.
    Percent(f64),
    Number(f64),
    Date(Moment),
    Dates(Moment, Moment),
}

impl Total {
    pub fn for_type(kind: PropertyType) -> Vec<Self> {
        let own: &[Self] = match kind {
            PropertyType::Number => &[
                Self::Sum,
                Self::Average,
                Self::Median,
                Self::Min,
                Self::Max,
                Self::Range,
            ],
            PropertyType::Date | PropertyType::CreatedTime | PropertyType::EditedTime => {
                &[Self::Earliest, Self::Latest, Self::DateRange]
            }
            PropertyType::Checkbox => {
                return vec![
                    Self::CountAll,
                    Self::Checked,
                    Self::Unchecked,
                    Self::PercentChecked,
                    Self::PercentUnchecked,
                ];
            }
            PropertyType::Title
            | PropertyType::Text
            | PropertyType::Select
            | PropertyType::MultiSelect
            | PropertyType::Status
            | PropertyType::Url
            | PropertyType::Email
            | PropertyType::Phone
            | PropertyType::Files
            | PropertyType::UniqueId
            | PropertyType::Relation
            | PropertyType::Rollup
            | PropertyType::Formula
            | PropertyType::Button
            | PropertyType::Place => &[],
        };
        COUNTS.iter().chain(own).copied().collect()
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::CountAll => "Count all",
            Self::CountValues => "Count values",
            Self::CountUnique => "Count unique values",
            Self::CountEmpty => "Count empty",
            Self::CountNotEmpty => "Count not empty",
            Self::PercentEmpty => "Percent empty",
            Self::PercentNotEmpty => "Percent not empty",
            Self::Checked => "Checked",
            Self::Unchecked => "Unchecked",
            Self::PercentChecked => "Percent checked",
            Self::PercentUnchecked => "Percent unchecked",
            Self::Sum => "Sum",
            Self::Average => "Average",
            Self::Median => "Median",
            Self::Min => "Min",
            Self::Max => "Max",
            Self::Range => "Range",
            Self::Earliest => "Earliest date",
            Self::Latest => "Latest date",
            Self::DateRange => "Date range",
        }
    }

    /// The word in front of the result.
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::CountAll => "Count",
            Self::CountValues => "Values",
            Self::CountUnique => "Unique",
            Self::CountEmpty | Self::PercentEmpty => "Empty",
            Self::CountNotEmpty | Self::PercentNotEmpty => "Not empty",
            Self::Checked | Self::PercentChecked => "Checked",
            Self::Unchecked | Self::PercentUnchecked => "Unchecked",
            Self::Earliest => "Earliest",
            Self::Latest => "Latest",
            Self::Sum
            | Self::Average
            | Self::Median
            | Self::Min
            | Self::Max
            | Self::Range
            | Self::DateRange => self.label(),
        }
    }

    pub const fn is_percent(self) -> bool {
        matches!(
            self,
            Self::PercentEmpty
                | Self::PercentNotEmpty
                | Self::PercentChecked
                | Self::PercentUnchecked
        )
    }

    /// Works out the total of a column. `None` if there is nothing to work
    /// with, such as the average of no numbers.
    pub(crate) fn figure(
        self,
        property: &Property,
        cells: &[Option<Value>],
        today: Date,
    ) -> Option<Figure> {
        let all = cells.len();
        let values = || cells.iter().flatten();
        let filled = values().count();
        let percent = |part: usize| {
            if all == 0 {
                return Some(Figure::Percent(0.));
            }
            // One decimal is enough for a part of the rows.
            Some(Figure::Percent(rounded(part as f64 / all as f64, 1e3)))
        };
        let count = |number: usize| Some(Figure::Count(number));
        match self {
            Self::CountAll => count(all),
            Self::CountValues => count(
                values()
                    .map(|value| match value {
                        Value::Choices(ids) => ids.len(),
                        Value::Files(files) => files.len(),
                        Value::Pages(pages) => pages.len(),
                        Value::Links(links) => links.len(),
                        Value::Text(_)
                        | Value::Number(_)
                        | Value::Choice(_)
                        | Value::Date(_)
                        | Value::Checked
                        | Value::Rich(_)
                        | Value::Problem(_) => 1,
                    })
                    .sum(),
            ),
            Self::CountUnique => {
                let mut seen = HashSet::new();
                for value in values() {
                    match value {
                        Value::Choices(ids) => seen.extend(ids.iter().map(ToString::to_string)),
                        Value::Files(files) => {
                            seen.extend(files.iter().map(|file| file.name().to_string()));
                        }
                        Value::Choice(id) => _ = seen.insert(id.to_string()),
                        Value::Pages(pages) => seen.extend(pages.iter().map(ToString::to_string)),
                        Value::Links(links) => {
                            seen.extend(links.iter().map(|link| link.page.to_string()));
                        }
                        Value::Text(_)
                        | Value::Number(_)
                        | Value::Date(_)
                        | Value::Checked
                        | Value::Rich(_)
                        | Value::Problem(_) => {
                            seen.insert(property.text(value, today));
                        }
                    }
                }
                count(seen.len())
            }
            Self::CountEmpty | Self::Unchecked => count(all - filled),
            Self::CountNotEmpty | Self::Checked => count(filled),
            Self::PercentEmpty | Self::PercentUnchecked => percent(all - filled),
            Self::PercentNotEmpty | Self::PercentChecked => percent(filled),
            Self::Sum | Self::Average | Self::Median | Self::Min | Self::Max | Self::Range => {
                let mut numbers: Vec<f64> = values()
                    .filter_map(|value| {
                        if let Value::Number(number) = value {
                            Some(*number)
                        } else {
                            None
                        }
                    })
                    .collect();
                let number = self.of_numbers(&mut numbers)?;
                // An average such as 3.3333333333 is only noise after a while.
                let digits = if self == Self::Average { 1e4 } else { 1e8 };
                Some(Figure::Number(rounded(number, digits)))
            }
            Self::Earliest | Self::Latest | Self::DateRange => {
                let dates = || {
                    values().filter_map(|value| {
                        if let Value::Date(date) = value {
                            Some(date)
                        } else {
                            None
                        }
                    })
                };
                let first = dates().map(|date| date.start).min()?;
                let last = dates().map(crate::DateValue::last).max()?;
                Some(if self == Self::Earliest {
                    Figure::Date(first)
                } else if self == Self::Latest {
                    Figure::Date(last)
                } else {
                    Figure::Dates(first, last)
                })
            }
        }
    }

    /// The total of a column as text, which is empty if there is none.
    pub(crate) fn of(self, property: &Property, cells: &[Option<Value>], today: Date) -> String {
        let date = |moment: Moment| {
            let format = property.kind.date_format().unwrap_or_default();
            moment.text(format, today)
        };
        match self.figure(property, cells, today) {
            None => String::new(),
            Some(Figure::Count(number)) => number.to_string(),
            Some(Figure::Percent(part)) => {
                let format = NumberFormat {
                    style: crate::NumberStyle::Percent,
                    ..NumberFormat::default()
                };
                format.text(part)
            }
            Some(Figure::Number(number)) => property.number_format().text(number),
            Some(Figure::Date(moment)) => date(moment),
            Some(Figure::Dates(first, last)) => {
                let days = (last.date - first.date).get_days();
                let plural = if days == 1 { "" } else { "s" };
                format!("{days} day{plural}")
            }
        }
    }

    fn of_numbers(self, numbers: &mut [f64]) -> Option<f64> {
        if numbers.is_empty() {
            return None;
        }
        numbers.sort_unstable_by(f64::total_cmp);
        let first = *numbers.first()?;
        let last = *numbers.last()?;
        let sum: f64 = numbers.iter().sum();
        let middle = numbers.len() / 2;
        Some(match self {
            Self::Average => sum / numbers.len() as f64,
            Self::Median if numbers.len().is_multiple_of(2) => {
                f64::midpoint(numbers[middle - 1], numbers[middle])
            }
            Self::Median => numbers[middle],
            Self::Min => first,
            Self::Max => last,
            Self::Range => last - first,
            Self::CountAll
            | Self::CountValues
            | Self::CountUnique
            | Self::CountEmpty
            | Self::CountNotEmpty
            | Self::PercentEmpty
            | Self::PercentNotEmpty
            | Self::Checked
            | Self::Unchecked
            | Self::PercentChecked
            | Self::PercentUnchecked
            | Self::Sum
            | Self::Earliest
            | Self::Latest
            | Self::DateRange => sum,
        })
    }
}

fn rounded(number: f64, digits: f64) -> f64 {
    let scaled = number * digits;
    if scaled.is_finite() {
        scaled.round() / digits
    } else {
        number
    }
}
