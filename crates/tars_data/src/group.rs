//! Rows put together by the value of a property.

use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

use jiff::{ToSpan as _, civil::Date};
use serde::{Deserialize, Serialize};
use tars_core::{Color, OptionId, PageId, PropertyId};

use crate::{
    DateFormat, DateValue, Moment, Property, PropertyKind, PropertyType, StatusGroup, Total, Value,
    rich::plain,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grouping {
    pub property: PropertyId,
    #[serde(default)]
    pub unit: GroupUnit,
    #[serde(default)]
    pub hide_empty: bool,
    #[serde(default)]
    pub descending: bool,
    /// Groups that the user moved, in their order. The others follow.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<GroupKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<GroupKey>,
    /// Groups that only show their heading.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closed: Vec<GroupKey>,
    /// Beside each heading. The number of rows if there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<(PropertyId, Total)>,
}

/// How values that are not the same still end up in one group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupUnit {
    #[default]
    Exact,
    FirstLetter,
    StatusGroup,
    Day,
    Week,
    Month,
    Year,
}

/// What the rows of a group have in common.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKey {
    /// Rows without a value.
    Empty,
    Choice(OptionId),
    Status(StatusGroup),
    Checked(bool),
    Text(Arc<str>),
    Number(ExactNumber),
    /// The first day of the group.
    Day(Date),
    /// A row that a relation leads to.
    Page(PageId),
}

/// A number that is only equal to itself, bit by bit.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ExactNumber(pub f64);

impl PartialEq for ExactNumber {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for ExactNumber {}

impl Hash for ExactNumber {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}

impl GroupUnit {
    /// The units for a kind of property. The first is the usual one.
    pub const fn for_type(kind: PropertyType) -> &'static [Self] {
        match kind {
            PropertyType::Title
            | PropertyType::Text
            | PropertyType::Url
            | PropertyType::Email
            | PropertyType::Phone
            | PropertyType::Place => &[Self::Exact, Self::FirstLetter],
            PropertyType::Status => &[Self::Exact, Self::StatusGroup],
            PropertyType::Date | PropertyType::CreatedTime | PropertyType::EditedTime => {
                &[Self::Month, Self::Day, Self::Week, Self::Year]
            }
            PropertyType::Number
            | PropertyType::Select
            | PropertyType::MultiSelect
            | PropertyType::Checkbox
            | PropertyType::Relation => &[Self::Exact],
            PropertyType::Files
            | PropertyType::UniqueId
            | PropertyType::Rollup
            | PropertyType::Formula
            | PropertyType::Button => &[],
        }
    }

    pub const fn label(self, kind: PropertyType) -> &'static str {
        match self {
            Self::Exact if matches!(kind, PropertyType::Status) => "Option",
            Self::Exact => "Exact value",
            Self::FirstLetter => "First letter",
            Self::StatusGroup => "Status group",
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Year => "Year",
        }
    }
}

impl Grouping {
    /// `None` if rows can't be grouped by this property.
    pub fn new(property: &Property) -> Option<Self> {
        let unit = *GroupUnit::for_type(property.kind.acts_as()).first()?;
        Some(Self {
            property: property.id,
            unit,
            hide_empty: false,
            descending: false,
            order: Vec::new(),
            hidden: Vec::new(),
            closed: Vec::new(),
            total: None,
        })
    }

    pub fn toggle_hidden(&mut self, key: &GroupKey) {
        toggle(&mut self.hidden, key);
    }

    pub fn toggle_closed(&mut self, key: &GroupKey) {
        toggle(&mut self.closed, key);
    }

    /// The groups that a value belongs to. A multi-select has one for each
    /// option.
    pub(crate) fn keys(&self, property: &Property, value: Option<&Value>) -> Vec<GroupKey> {
        let Some(value) = value else {
            return vec![if property.kind.acts_as() == PropertyType::Checkbox {
                GroupKey::Checked(false)
            } else {
                GroupKey::Empty
            }];
        };
        let of_text = |text: Arc<str>| {
            if self.unit != GroupUnit::FirstLetter {
                return GroupKey::Text(text);
            }
            let first = text.trim_start().chars().take(1);
            let letter: String = first.flat_map(char::to_uppercase).collect();
            GroupKey::Text(letter.into())
        };
        let key = match value {
            Value::Text(text) => of_text(text.clone()),
            Value::Rich(pieces) => of_text(plain(pieces).into()),
            Value::Problem(problem) => GroupKey::Text(problem.to_string().into()),
            Value::Pages(pages) if !pages.is_empty() => {
                return pages.iter().copied().map(GroupKey::Page).collect();
            }
            Value::Links(links) if !links.is_empty() => {
                return links.iter().map(|link| GroupKey::Page(link.page)).collect();
            }
            Value::Number(number) => GroupKey::Number(ExactNumber(*number)),
            Value::Choice(id) => match (self.unit, property.kind.choice(*id)) {
                (_, None) => GroupKey::Empty,
                (GroupUnit::StatusGroup, Some(choice)) => GroupKey::Status(choice.group),
                (_, Some(_)) => GroupKey::Choice(*id),
            },
            Value::Choices(ids) => {
                let known = ids.iter().filter(|id| property.kind.choice(**id).is_some());
                let keys: Vec<_> = known.map(|id| GroupKey::Choice(*id)).collect();
                if keys.is_empty() {
                    return vec![GroupKey::Empty];
                }
                return keys;
            }
            Value::Date(date) => GroupKey::Day(self.first_day(date.start.date)),
            Value::Checked => GroupKey::Checked(true),
            Value::Files(_) | Value::Pages(_) | Value::Links(_) => GroupKey::Empty,
        };
        vec![key]
    }

    fn first_day(&self, date: Date) -> Date {
        match self.unit {
            GroupUnit::Week => {
                let back = i64::from(date.weekday().to_monday_zero_offset());
                date.checked_sub(back.days()).unwrap_or(date)
            }
            GroupUnit::Month => date.first_of_month(),
            GroupUnit::Year => date.first_of_year(),
            GroupUnit::Exact | GroupUnit::Day | GroupUnit::FirstLetter | GroupUnit::StatusGroup => {
                date
            }
        }
    }

    /// Groups that exist even without rows, in their usual order.
    pub(crate) fn fixed_keys(&self, property: &Property) -> Vec<GroupKey> {
        match &property.kind {
            PropertyKind::Status(_) if self.unit == GroupUnit::StatusGroup => {
                StatusGroup::ALL.map(GroupKey::Status).into()
            }
            PropertyKind::Status(choices) => StatusGroup::ALL
                .into_iter()
                .flat_map(|group| choices.iter().filter(move |choice| choice.group == group))
                .map(|choice| GroupKey::Choice(choice.id))
                .collect(),
            PropertyKind::Select(choices) | PropertyKind::MultiSelect(choices) => {
                let options = choices.iter().map(|choice| GroupKey::Choice(choice.id));
                std::iter::once(GroupKey::Empty).chain(options).collect()
            }
            _ if property.kind.acts_as() == PropertyType::Checkbox => {
                [false, true].map(GroupKey::Checked).into()
            }
            PropertyKind::Checkbox
            | PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Number(_)
            | PropertyKind::Date(_)
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::Files
            | PropertyKind::CreatedTime(_)
            | PropertyKind::EditedTime(_)
            | PropertyKind::UniqueId { .. }
            | PropertyKind::Relation(_)
            | PropertyKind::Rollup(_)
            | PropertyKind::Formula(_)
            | PropertyKind::Button(_)
            | PropertyKind::Place => Vec::new(),
        }
    }

    /// The name of a group. The title of a page is not known here.
    pub fn label(&self, key: &GroupKey, property: &Property, today: Date) -> String {
        match key {
            GroupKey::Empty => format!("No {}", property.name),
            GroupKey::Choice(id) => property
                .kind
                .choice(*id)
                .map_or_else(String::new, |choice| choice.name.to_string()),
            GroupKey::Status(group) => group.label().into(),
            GroupKey::Checked(true) => "Checked".into(),
            GroupKey::Checked(false) => "Unchecked".into(),
            GroupKey::Text(text) => text.to_string(),
            GroupKey::Page(_) => String::new(),
            GroupKey::Number(number) => property.text(&Value::Number(number.0), today),
            GroupKey::Day(first) => match self.unit {
                GroupUnit::Month => first.strftime("%B %Y").to_string(),
                GroupUnit::Year => first.strftime("%Y").to_string(),
                GroupUnit::Week => {
                    format!("Week of {}", first.strftime("%-d %b %Y"))
                }
                GroupUnit::Exact
                | GroupUnit::Day
                | GroupUnit::FirstLetter
                | GroupUnit::StatusGroup => Moment::from(*first).text(DateFormat::Relative, today),
            },
        }
    }

    pub fn color(&self, key: &GroupKey, property: &Property) -> Option<Color> {
        match key {
            GroupKey::Choice(id) => Some(property.kind.choice(*id)?.color),
            GroupKey::Status(group) => Some(match group {
                StatusGroup::ToDo => Color::Grey,
                StatusGroup::InProgress => Color::Blue,
                StatusGroup::Complete => Color::Green,
            }),
            GroupKey::Empty
            | GroupKey::Checked(_)
            | GroupKey::Text(_)
            | GroupKey::Number(_)
            | GroupKey::Day(_)
            | GroupKey::Page(_) => None,
        }
    }

    /// The value that puts a row in a group. `from` is the group it leaves,
    /// which matters for a multi-select. `None` if no single value does it.
    pub fn value_in(
        &self,
        key: &GroupKey,
        property: &Property,
        old: Option<&Value>,
        from: Option<&GroupKey>,
    ) -> Option<Option<Value>> {
        let kind = property.kind.kind();
        if kind.is_automatic() {
            return None;
        }
        let value = match key {
            GroupKey::Empty => None,
            GroupKey::Choice(id) if kind == PropertyType::MultiSelect => {
                let mut ids = match old {
                    Some(Value::Choices(ids)) => ids.clone(),
                    _ => Vec::new(),
                };
                ids.retain(|id| Some(&GroupKey::Choice(*id)) != from);
                if !ids.contains(id) {
                    ids.push(*id);
                }
                Some(Value::Choices(ids))
            }
            GroupKey::Page(page) => {
                let mut pages = match old {
                    Some(Value::Pages(pages)) => pages.clone(),
                    _ => Vec::new(),
                };
                pages.retain(|page| Some(&GroupKey::Page(*page)) != from);
                if !pages.contains(page) {
                    pages.push(*page);
                }
                Some(Value::Pages(pages))
            }
            GroupKey::Choice(id) => Some(Value::Choice(*id)),
            GroupKey::Status(group) => {
                let choices = property.kind.choices();
                let first = choices.iter().find(|choice| choice.group == *group)?;
                Some(Value::Choice(first.id))
            }
            GroupKey::Checked(checked) => checked.then_some(Value::Checked),
            // A letter is not the whole text.
            GroupKey::Text(_) if self.unit == GroupUnit::FirstLetter => return None,
            GroupKey::Text(text) => Some(Value::Text(text.clone())),
            GroupKey::Number(number) => Some(Value::Number(number.0)),
            GroupKey::Day(first) => Some(Value::Date(DateValue::on((*first).into()))),
        };
        Some(value)
    }
}

fn toggle(keys: &mut Vec<GroupKey>, key: &GroupKey) {
    match keys.iter().position(|other| other == key) {
        Some(index) => _ = keys.remove(index),
        None => keys.push(key.clone()),
    }
}
