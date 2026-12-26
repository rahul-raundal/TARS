//! Which rows a view shows.

use std::sync::Arc;

use jiff::{ToSpan as _, civil::Date};
use serde::{Deserialize, Serialize};
use tars_core::{OptionId, PageId, PropertyId};

use crate::{Property, PropertyType, Value, rich::plain};

/// A rule about one property. It does nothing until it has a value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub property: PropertyId,
    pub operator: Operator,
    #[serde(default)]
    pub value: FilterValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operator {
    Is,
    IsNot,
    Contains,
    DoesNotContain,
    StartsWith,
    EndsWith,
    /// Also after a day.
    Greater,
    /// Also before a day.
    Less,
    AtLeast,
    AtMost,
    /// A day in a period around today.
    Within,
    IsEmpty,
    IsNotEmpty,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterValue {
    #[default]
    None,
    Text(Arc<str>),
    Number(f64),
    /// Any of these.
    Choices(Vec<OptionId>),
    Checked(bool),
    Day(Day),
    Period(Period),
    /// Any of these.
    Pages(Vec<PageId>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Day {
    Today,
    Tomorrow,
    Yesterday,
    WeekAgo,
    WeekFromNow,
    MonthAgo,
    MonthFromNow,
    Exact(Date),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    PastWeek,
    PastMonth,
    PastYear,
    ThisWeek,
    NextWeek,
    NextMonth,
    NextYear,
}

impl Day {
    /// The days that move along with today.
    pub const RELATIVE: [Self; 7] = [
        Self::Today,
        Self::Tomorrow,
        Self::Yesterday,
        Self::WeekAgo,
        Self::WeekFromNow,
        Self::MonthAgo,
        Self::MonthFromNow,
    ];

    pub fn label(self) -> String {
        match self {
            Self::Today => "Today".into(),
            Self::Tomorrow => "Tomorrow".into(),
            Self::Yesterday => "Yesterday".into(),
            Self::WeekAgo => "One week ago".into(),
            Self::WeekFromNow => "One week from now".into(),
            Self::MonthAgo => "One month ago".into(),
            Self::MonthFromNow => "One month from now".into(),
            Self::Exact(date) => date.strftime("%-d %b %Y").to_string(),
        }
    }

    /// `None` if the calendar doesn't go that far.
    pub fn date(self, today: Date) -> Option<Date> {
        let moved = |span| today.checked_add(span).ok();
        match self {
            Self::Today => Some(today),
            Self::Tomorrow => moved(1.day()),
            Self::Yesterday => moved(-1.day()),
            Self::WeekAgo => moved(-1.week()),
            Self::WeekFromNow => moved(1.week()),
            Self::MonthAgo => moved(-1.month()),
            Self::MonthFromNow => moved(1.month()),
            Self::Exact(date) => Some(date),
        }
    }
}

impl Period {
    pub const ALL: [Self; 7] = [
        Self::PastWeek,
        Self::PastMonth,
        Self::PastYear,
        Self::ThisWeek,
        Self::NextWeek,
        Self::NextMonth,
        Self::NextYear,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::PastWeek => "The past week",
            Self::PastMonth => "The past month",
            Self::PastYear => "The past year",
            Self::ThisWeek => "This week",
            Self::NextWeek => "The next week",
            Self::NextMonth => "The next month",
            Self::NextYear => "The next year",
        }
    }

    fn contains(self, date: Date, today: Date) -> bool {
        let moved = |span| today.checked_add(span).ok();
        let days = match self {
            Self::PastWeek => moved(-1.week()).map(|first| (first, today)),
            Self::PastMonth => moved(-1.month()).map(|first| (first, today)),
            Self::PastYear => moved(-1.year()).map(|first| (first, today)),
            Self::ThisWeek => {
                let monday = moved(-i64::from(today.weekday().to_monday_zero_offset()).days());
                monday.and_then(|first| Some((first, first.checked_add(6.days()).ok()?)))
            }
            Self::NextWeek => moved(1.week()).map(|last| (today, last)),
            Self::NextMonth => moved(1.month()).map(|last| (today, last)),
            Self::NextYear => moved(1.year()).map(|last| (today, last)),
        };
        days.is_some_and(|(first, last)| (first..=last).contains(&date))
    }
}

impl Operator {
    /// The operators that make sense for a kind of property. The first is the
    /// one that a new filter starts with.
    pub const fn for_type(kind: PropertyType) -> &'static [Self] {
        match kind {
            PropertyType::Title
            | PropertyType::Text
            | PropertyType::Url
            | PropertyType::Email
            | PropertyType::Phone
            | PropertyType::Place => &[
                Self::Contains,
                Self::DoesNotContain,
                Self::Is,
                Self::IsNot,
                Self::StartsWith,
                Self::EndsWith,
                Self::IsEmpty,
                Self::IsNotEmpty,
            ],
            PropertyType::Number | PropertyType::UniqueId => &[
                Self::Is,
                Self::IsNot,
                Self::Greater,
                Self::Less,
                Self::AtLeast,
                Self::AtMost,
                Self::IsEmpty,
                Self::IsNotEmpty,
            ],
            PropertyType::Select | PropertyType::Status => {
                &[Self::Is, Self::IsNot, Self::IsEmpty, Self::IsNotEmpty]
            }
            PropertyType::MultiSelect | PropertyType::Relation => &[
                Self::Contains,
                Self::DoesNotContain,
                Self::IsEmpty,
                Self::IsNotEmpty,
            ],
            PropertyType::Date | PropertyType::CreatedTime | PropertyType::EditedTime => &[
                Self::Is,
                Self::Less,
                Self::Greater,
                Self::AtMost,
                Self::AtLeast,
                Self::Within,
                Self::IsEmpty,
                Self::IsNotEmpty,
            ],
            PropertyType::Checkbox => &[Self::Is],
            PropertyType::Files | PropertyType::Rollup | PropertyType::Formula => {
                &[Self::IsEmpty, Self::IsNotEmpty]
            }
            // Nothing to compare.
            PropertyType::Button => &[],
        }
    }

    pub const fn label(self, kind: PropertyType) -> &'static str {
        match self {
            Self::Is if matches!(kind, PropertyType::Number | PropertyType::UniqueId) => "=",
            Self::IsNot if matches!(kind, PropertyType::Number | PropertyType::UniqueId) => "≠",
            Self::Is => "is",
            Self::IsNot => "is not",
            Self::Contains => "contains",
            Self::DoesNotContain => "does not contain",
            Self::StartsWith => "starts with",
            Self::EndsWith => "ends with",
            Self::Greater if kind.is_date() => "is after",
            Self::Less if kind.is_date() => "is before",
            Self::AtLeast if kind.is_date() => "is on or after",
            Self::AtMost if kind.is_date() => "is on or before",
            Self::Greater => ">",
            Self::Less => "<",
            Self::AtLeast => "≥",
            Self::AtMost => "≤",
            Self::Within => "is within",
            Self::IsEmpty => "is empty",
            Self::IsNotEmpty => "is not empty",
        }
    }

    pub const fn needs_value(self) -> bool {
        !matches!(self, Self::IsEmpty | Self::IsNotEmpty)
    }
}

impl Filter {
    pub fn new(property: &Property) -> Self {
        let kind = property.kind.acts_as();
        let first = Operator::for_type(kind).first();
        Self {
            property: property.id,
            operator: first.copied().unwrap_or(Operator::IsNotEmpty),
            value: if kind == PropertyType::Checkbox {
                FilterValue::Checked(true)
            } else {
                FilterValue::None
            },
        }
    }

    /// Whether it makes sense for properties of a type.
    pub(crate) fn suits(&self, kind: PropertyType) -> bool {
        let has_value = match &self.value {
            FilterValue::None => true,
            FilterValue::Text(_) => kind.is_text(),
            FilterValue::Number(_) => {
                matches!(kind, PropertyType::Number | PropertyType::UniqueId)
            }
            FilterValue::Choices(_) => matches!(
                kind,
                PropertyType::Select | PropertyType::MultiSelect | PropertyType::Status
            ),
            FilterValue::Checked(_) => kind == PropertyType::Checkbox,
            FilterValue::Day(_) | FilterValue::Period(_) => kind.is_date(),
            FilterValue::Pages(_) => kind == PropertyType::Relation,
        };
        Operator::for_type(kind).contains(&self.operator)
            && (has_value || !self.operator.needs_value())
    }

    /// Changes the operator, and drops a value that no longer fits it.
    pub fn set_operator(&mut self, operator: Operator) {
        let is_period = matches!(self.value, FilterValue::Period(_));
        if is_period != (operator == Operator::Within) {
            self.value = FilterValue::None;
        }
        self.operator = operator;
    }

    /// What the filter compares with, for its button.
    pub fn value_label(&self, property: &Property) -> String {
        match &self.value {
            FilterValue::None => String::new(),
            FilterValue::Text(text) => text.to_string(),
            FilterValue::Number(number) => property.text(
                &Value::Number(*number),
                // Only dates are read differently each day.
                Date::default(),
            ),
            FilterValue::Choices(ids) => {
                let names: Vec<_> = ids
                    .iter()
                    .filter_map(|id| property.kind.choice(*id))
                    .map(|choice| &*choice.name)
                    .collect();
                names.join(", ")
            }
            FilterValue::Checked(checked) => if *checked { "Checked" } else { "Unchecked" }.into(),
            FilterValue::Day(day) => day.label(),
            FilterValue::Period(period) => period.label().into(),
            // Their titles are not known here.
            FilterValue::Pages(pages) if pages.len() == 1 => "1 page".into(),
            FilterValue::Pages(pages) => format!("{} pages", pages.len()),
        }
    }

    /// Whether the filter changes what is shown.
    pub fn is_ready(&self) -> bool {
        if !self.operator.needs_value() {
            return true;
        }
        match &self.value {
            FilterValue::None => false,
            FilterValue::Text(text) => !text.trim().is_empty(),
            FilterValue::Choices(ids) => !ids.is_empty(),
            FilterValue::Pages(pages) => !pages.is_empty(),
            FilterValue::Number(_)
            | FilterValue::Checked(_)
            | FilterValue::Day(_)
            | FilterValue::Period(_) => true,
        }
    }

    pub(crate) fn fits(&self, value: Option<&Value>, today: Date) -> bool {
        if !self.is_ready() {
            return true;
        }
        match self.operator {
            Operator::IsEmpty => return value.is_none(),
            Operator::IsNotEmpty => return value.is_some(),
            Operator::Is
            | Operator::IsNot
            | Operator::Contains
            | Operator::DoesNotContain
            | Operator::StartsWith
            | Operator::EndsWith
            | Operator::Greater
            | Operator::Less
            | Operator::AtLeast
            | Operator::AtMost
            | Operator::Within => {}
        }
        match &self.value {
            FilterValue::None => true,
            FilterValue::Text(wanted) => {
                let text = match value {
                    Some(Value::Text(text)) => text.to_lowercase(),
                    Some(Value::Rich(pieces)) => plain(pieces).to_lowercase(),
                    _ => String::new(),
                };
                self.fits_text(&text, &wanted.trim().to_lowercase())
            }
            FilterValue::Number(wanted) => {
                let number = match value {
                    Some(Value::Number(number)) => *number,
                    _ => return self.operator == Operator::IsNot,
                };
                // Written numbers are compared, so 0.1 + 0.2 is 0.3.
                let is_same = (number - wanted).abs() < 1e-9 * wanted.abs().max(1.);
                match self.operator {
                    Operator::IsNot => !is_same,
                    Operator::Greater => number > *wanted && !is_same,
                    Operator::Less => number < *wanted && !is_same,
                    Operator::AtLeast => number > *wanted || is_same,
                    Operator::AtMost => number < *wanted || is_same,
                    Operator::Is
                    | Operator::Contains
                    | Operator::DoesNotContain
                    | Operator::StartsWith
                    | Operator::EndsWith
                    | Operator::Within
                    | Operator::IsEmpty
                    | Operator::IsNotEmpty => is_same,
                }
            }
            FilterValue::Choices(wanted) => {
                let has_one = match value {
                    Some(Value::Choice(id)) => wanted.contains(id),
                    Some(Value::Choices(ids)) => ids.iter().any(|id| wanted.contains(id)),
                    _ => false,
                };
                let is_wanted =
                    !matches!(self.operator, Operator::IsNot | Operator::DoesNotContain);
                has_one == is_wanted
            }
            FilterValue::Pages(wanted) => {
                let has_one = match value {
                    Some(Value::Pages(pages)) => pages.iter().any(|page| wanted.contains(page)),
                    Some(Value::Links(links)) => {
                        links.iter().any(|link| wanted.contains(&link.page))
                    }
                    _ => false,
                };
                has_one == (self.operator != Operator::DoesNotContain)
            }
            FilterValue::Checked(wanted) => value.is_some() == *wanted,
            FilterValue::Day(wanted) => {
                let (Some(Value::Date(date)), Some(wanted)) = (value, wanted.date(today)) else {
                    return false;
                };
                let date = date.start.date;
                match self.operator {
                    Operator::Greater => date > wanted,
                    Operator::Less => date < wanted,
                    Operator::AtLeast => date >= wanted,
                    Operator::AtMost => date <= wanted,
                    Operator::IsNot => date != wanted,
                    Operator::Is
                    | Operator::Contains
                    | Operator::DoesNotContain
                    | Operator::StartsWith
                    | Operator::EndsWith
                    | Operator::Within
                    | Operator::IsEmpty
                    | Operator::IsNotEmpty => date == wanted,
                }
            }
            FilterValue::Period(period) => {
                matches!(value, Some(Value::Date(date)) if period.contains(date.start.date, today))
            }
        }
    }

    fn fits_text(&self, text: &str, wanted: &str) -> bool {
        match self.operator {
            Operator::Is => text == wanted,
            Operator::IsNot => text != wanted,
            Operator::DoesNotContain => !text.contains(wanted),
            Operator::StartsWith => text.starts_with(wanted),
            Operator::EndsWith => text.ends_with(wanted),
            Operator::Contains
            | Operator::Greater
            | Operator::Less
            | Operator::AtLeast
            | Operator::AtMost
            | Operator::Within
            | Operator::IsEmpty
            | Operator::IsNotEmpty => text.contains(wanted),
        }
    }

    /// The value that a new row needs so that this filter lets it through.
    pub(crate) fn value_for_new_row(&self, property: &Property, today: Date) -> Option<Value> {
        let is_wanted = matches!(self.operator, Operator::Is | Operator::Contains);
        if !is_wanted || !self.is_ready() || property.kind.kind().is_automatic() {
            return None;
        }
        match &self.value {
            FilterValue::Text(text) if self.operator == Operator::Is => {
                Some(Value::Text(text.clone()))
            }
            FilterValue::Number(number) => Some(Value::Number(*number)),
            FilterValue::Choices(ids) => {
                let id = *ids.first()?;
                Some(if property.kind.kind() == PropertyType::MultiSelect {
                    Value::Choices(vec![id])
                } else {
                    Value::Choice(id)
                })
            }
            FilterValue::Pages(pages) => Some(Value::Pages(vec![*pages.first()?])),
            FilterValue::Checked(true) => Some(Value::Checked),
            FilterValue::Day(day) => {
                let day = day.date(today)?;
                Some(Value::Date(crate::DateValue::on(day.into())))
            }
            FilterValue::None
            | FilterValue::Text(_)
            | FilterValue::Checked(false)
            | FilterValue::Period(_) => None,
        }
    }
}
