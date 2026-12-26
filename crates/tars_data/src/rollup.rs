//! Rollups: a relation, a property of the rows it leads to, and what to do
//! with their values.

use serde::{Deserialize, Serialize};
use tars_core::PropertyId;

use crate::{DateFormat, NumberFormat, PropertyType, Total};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rollup {
    /// The relation of the same database.
    pub relation: Option<PropertyId>,
    /// The property of the rows that the relation leads to.
    pub property: Option<PropertyId>,
    pub how: RollupHow,
    pub format: NumberFormat,
    pub dates: DateFormat,
    /// What its values are, which depends on other properties. See
    /// [`crate::work_out_results`].
    #[serde(skip)]
    pub result: Option<PropertyType>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollupHow {
    #[default]
    Original,
    Unique,
    Total(Total),
}

impl RollupHow {
    /// What can be done with values of a kind.
    pub fn for_type(kind: PropertyType) -> Vec<Self> {
        let totals = Total::for_type(kind).into_iter().map(Self::Total);
        [Self::Original, Self::Unique]
            .into_iter()
            .chain(totals)
            .collect()
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Original => "Show original",
            Self::Unique => "Show unique values",
            Self::Total(total) => total.label(),
        }
    }

    /// What the result is if the values are of a kind.
    pub const fn result(self, of: PropertyType) -> PropertyType {
        match self {
            Self::Original | Self::Unique => match of {
                PropertyType::Relation => PropertyType::Relation,
                PropertyType::Title
                | PropertyType::Text
                | PropertyType::Number
                | PropertyType::Select
                | PropertyType::MultiSelect
                | PropertyType::Status
                | PropertyType::Date
                | PropertyType::Checkbox
                | PropertyType::Url
                | PropertyType::Email
                | PropertyType::Phone
                | PropertyType::Files
                | PropertyType::CreatedTime
                | PropertyType::EditedTime
                | PropertyType::UniqueId
                | PropertyType::Rollup
                | PropertyType::Formula
                | PropertyType::Button
                | PropertyType::Place => PropertyType::Text,
            },
            Self::Total(Total::Earliest | Total::Latest | Total::DateRange) => PropertyType::Date,
            Self::Total(_) => PropertyType::Number,
        }
    }
}

impl Rollup {
    pub const fn is_percent(&self) -> bool {
        matches!(self.how, RollupHow::Total(total) if total.is_percent())
    }
}
