//! A number about a whole column.

use std::collections::HashSet;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::{NumberFormat, Property, PropertyKind, PropertyType, Value};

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
            | PropertyType::UniqueId => &[],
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

    /// Works out the total of a column. The text is empty if there is nothing
    /// to work with, such as the average of no numbers.
    pub(crate) fn of(self, property: &Property, cells: &[Option<Value>], today: Date) -> String {
        let all = cells.len();
        let values = || cells.iter().flatten();
        let filled = values().count();
        let percent = |part: usize| {
            if all == 0 {
                return "0%".into();
            }
            let format = NumberFormat {
                style: crate::NumberStyle::Percent,
                ..NumberFormat::default()
            };
            // One decimal is enough for a part of the rows.
            format.text(rounded(part as f64 / all as f64, 1e3))
        };
        let count = |number: usize| number.to_string();
        match self {
            Self::CountAll => count(all),
            Self::CountValues => count(
                values()
                    .map(|value| match value {
                        Value::Choices(ids) => ids.len(),
                        Value::Files(files) => files.len(),
                        Value::Text(_)
                        | Value::Number(_)
                        | Value::Choice(_)
                        | Value::Date(_)
                        | Value::Checked => 1,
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
                        Value::Text(_) | Value::Number(_) | Value::Date(_) | Value::Checked => {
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
                    .filter_map(|value| match value {
                        Value::Number(number) => Some(*number),
                        Value::Text(_)
                        | Value::Choice(_)
                        | Value::Choices(_)
                        | Value::Date(_)
                        | Value::Checked
                        | Value::Files(_) => None,
                    })
                    .collect();
                let Some(number) = self.of_numbers(&mut numbers) else {
                    return String::new();
                };
                // An average such as 3.3333333333 is only noise after a while.
                let digits = if self == Self::Average { 1e4 } else { 1e8 };
                let number = rounded(number, digits);
                match &property.kind {
                    PropertyKind::Number(format) => format.text(number),
                    PropertyKind::Title
                    | PropertyKind::Text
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
                    | PropertyKind::UniqueId { .. } => NumberFormat::default().text(number),
                }
            }
            Self::Earliest | Self::Latest | Self::DateRange => {
                let dates = || {
                    values().filter_map(|value| match value {
                        Value::Date(date) => Some(date),
                        Value::Text(_)
                        | Value::Number(_)
                        | Value::Choice(_)
                        | Value::Choices(_)
                        | Value::Checked
                        | Value::Files(_) => None,
                    })
                };
                let first = dates().map(|date| date.start).min();
                let last = dates().map(crate::DateValue::last).max();
                let (Some(first), Some(last)) = (first, last) else {
                    return String::new();
                };
                let format = property.kind.date_format().unwrap_or_default();
                match self {
                    Self::Earliest => first.text(format, today),
                    Self::Latest => last.text(format, today),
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
                    | Self::Average
                    | Self::Median
                    | Self::Min
                    | Self::Max
                    | Self::Range
                    | Self::DateRange => {
                        let days = (last.date - first.date).get_days();
                        let plural = if days == 1 { "" } else { "s" };
                        format!("{days} day{plural}")
                    }
                }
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
