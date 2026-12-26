//! The properties of a database, which are the columns of its table.

use std::sync::Arc;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tars_core::{Color, OptionId, PropertyId};

use crate::NumberFormat;

#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    pub id: PropertyId,
    pub name: Arc<str>,
    pub kind: PropertyKind,
    pub on_page: OnPage,
    /// Deleted properties keep their values, so they can be restored.
    pub deleted_at: Option<Timestamp>,
}

/// What a property holds, with the settings of that kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyKind {
    /// The title of the row's page. Every database has exactly one.
    Title,
    Text,
    Number(NumberFormat),
    Select(Vec<Choice>),
    MultiSelect(Vec<Choice>),
    /// Every option belongs to a group.
    Status(Vec<Choice>),
    Date(DateFormat),
    Checkbox,
    Url,
    Email,
    Phone,
    Files,
    CreatedTime(DateFormat),
    EditedTime(DateFormat),
    /// A number that each row keeps forever, with some text before it.
    UniqueId {
        prefix: Arc<str>,
    },
}

/// A kind of property without its settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertyType {
    Title,
    Text,
    Number,
    Select,
    MultiSelect,
    Status,
    Date,
    Checkbox,
    Url,
    Email,
    Phone,
    Files,
    CreatedTime,
    EditedTime,
    UniqueId,
}

/// One of the values that a select, multi-select or status can have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: OptionId,
    pub name: Arc<str>,
    pub color: Color,
    /// Only used by a status.
    #[serde(default)]
    pub group: StatusGroup,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum StatusGroup {
    #[default]
    ToDo,
    InProgress,
    Complete,
}

impl StatusGroup {
    pub const ALL: [Self; 3] = [Self::ToDo, Self::InProgress, Self::Complete];

    pub const fn label(self) -> &'static str {
        match self {
            Self::ToDo => "To-do",
            Self::InProgress => "In progress",
            Self::Complete => "Complete",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateFormat {
    #[default]
    Full,
    Short,
    DayMonthYear,
    MonthDayYear,
    YearMonthDay,
    /// Today, Tomorrow or Yesterday where that fits.
    Relative,
}

impl DateFormat {
    pub const ALL: [Self; 6] = [
        Self::Full,
        Self::Short,
        Self::DayMonthYear,
        Self::MonthDayYear,
        Self::YearMonthDay,
        Self::Relative,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Full => "Full date",
            Self::Short => "Short date",
            Self::DayMonthYear => "Day/Month/Year",
            Self::MonthDayYear => "Month/Day/Year",
            Self::YearMonthDay => "Year/Month/Day",
            Self::Relative => "Relative",
        }
    }
}

/// Whether a property is shown at the top of a row's page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnPage {
    #[default]
    Always,
    HideWhenEmpty,
    Never,
}

impl OnPage {
    pub const ALL: [Self; 3] = [Self::Always, Self::HideWhenEmpty, Self::Never];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Always => "Always show",
            Self::HideWhenEmpty => "Hide when empty",
            Self::Never => "Always hide",
        }
    }
}

impl PropertyType {
    /// Every type that can be added. A title can't: there is only one.
    pub const NEW: [Self; 14] = [
        Self::Text,
        Self::Number,
        Self::Select,
        Self::MultiSelect,
        Self::Status,
        Self::Date,
        Self::Files,
        Self::Checkbox,
        Self::Url,
        Self::Email,
        Self::Phone,
        Self::CreatedTime,
        Self::EditedTime,
        Self::UniqueId,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Select => "Select",
            Self::MultiSelect => "Multi-select",
            Self::Status => "Status",
            Self::Date => "Date",
            Self::Checkbox => "Checkbox",
            Self::Url => "URL",
            Self::Email => "Email",
            Self::Phone => "Phone",
            Self::Files => "Files & media",
            Self::CreatedTime => "Created time",
            Self::EditedTime => "Last edited time",
            Self::UniqueId => "ID",
        }
    }

    /// The name in the database file. It must never change.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Text => "text",
            Self::Number => "number",
            Self::Select => "select",
            Self::MultiSelect => "multi_select",
            Self::Status => "status",
            Self::Date => "date",
            Self::Checkbox => "checkbox",
            Self::Url => "url",
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Files => "files",
            Self::CreatedTime => "created_time",
            Self::EditedTime => "edited_time",
            Self::UniqueId => "unique_id",
        }
    }

    pub const fn is_text(self) -> bool {
        matches!(
            self,
            Self::Title | Self::Text | Self::Url | Self::Email | Self::Phone
        )
    }

    pub const fn is_date(self) -> bool {
        matches!(self, Self::Date | Self::CreatedTime | Self::EditedTime)
    }

    /// Whether Tars fills it in, so nobody can edit it.
    pub const fn is_automatic(self) -> bool {
        matches!(self, Self::CreatedTime | Self::EditedTime | Self::UniqueId)
    }
}

impl PropertyKind {
    pub fn new(kind: PropertyType) -> Self {
        match kind {
            PropertyType::Title => Self::Title,
            PropertyType::Text => Self::Text,
            PropertyType::Number => Self::Number(NumberFormat::default()),
            PropertyType::Select => Self::Select(Vec::new()),
            PropertyType::MultiSelect => Self::MultiSelect(Vec::new()),
            PropertyType::Status => Self::Status(
                [
                    ("Not started", Color::Grey, StatusGroup::ToDo),
                    ("In progress", Color::Blue, StatusGroup::InProgress),
                    ("Done", Color::Green, StatusGroup::Complete),
                ]
                .map(|(name, color, group)| Choice {
                    id: OptionId::new(),
                    name: name.into(),
                    color,
                    group,
                })
                .into(),
            ),
            PropertyType::Date => Self::Date(DateFormat::default()),
            PropertyType::Checkbox => Self::Checkbox,
            PropertyType::Url => Self::Url,
            PropertyType::Email => Self::Email,
            PropertyType::Phone => Self::Phone,
            PropertyType::Files => Self::Files,
            PropertyType::CreatedTime => Self::CreatedTime(DateFormat::default()),
            PropertyType::EditedTime => Self::EditedTime(DateFormat::default()),
            PropertyType::UniqueId => Self::UniqueId { prefix: "".into() },
        }
    }

    pub const fn kind(&self) -> PropertyType {
        match self {
            Self::Title => PropertyType::Title,
            Self::Text => PropertyType::Text,
            Self::Number(_) => PropertyType::Number,
            Self::Select(_) => PropertyType::Select,
            Self::MultiSelect(_) => PropertyType::MultiSelect,
            Self::Status(_) => PropertyType::Status,
            Self::Date(_) => PropertyType::Date,
            Self::Checkbox => PropertyType::Checkbox,
            Self::Url => PropertyType::Url,
            Self::Email => PropertyType::Email,
            Self::Phone => PropertyType::Phone,
            Self::Files => PropertyType::Files,
            Self::CreatedTime(_) => PropertyType::CreatedTime,
            Self::EditedTime(_) => PropertyType::EditedTime,
            Self::UniqueId { .. } => PropertyType::UniqueId,
        }
    }

    /// The options, in the order that sorting uses.
    pub fn choices(&self) -> &[Choice] {
        match self {
            Self::Select(choices) | Self::MultiSelect(choices) | Self::Status(choices) => choices,
            Self::Title
            | Self::Text
            | Self::Number(_)
            | Self::Date(_)
            | Self::Checkbox
            | Self::Url
            | Self::Email
            | Self::Phone
            | Self::Files
            | Self::CreatedTime(_)
            | Self::EditedTime(_)
            | Self::UniqueId { .. } => &[],
        }
    }

    pub const fn choices_mut(&mut self) -> Option<&mut Vec<Choice>> {
        match self {
            Self::Select(choices) | Self::MultiSelect(choices) | Self::Status(choices) => {
                Some(choices)
            }
            Self::Title
            | Self::Text
            | Self::Number(_)
            | Self::Date(_)
            | Self::Checkbox
            | Self::Url
            | Self::Email
            | Self::Phone
            | Self::Files
            | Self::CreatedTime(_)
            | Self::EditedTime(_)
            | Self::UniqueId { .. } => None,
        }
    }

    pub fn choice(&self, id: OptionId) -> Option<&Choice> {
        self.choices().iter().find(|choice| choice.id == id)
    }

    /// The option with this name, ignoring capital letters.
    pub fn choice_named(&self, name: &str) -> Option<&Choice> {
        let name = name.trim().to_lowercase();
        self.choices()
            .iter()
            .find(|choice| choice.name.to_lowercase() == name)
    }

    /// The status of rows that have none yet.
    pub fn default_choice(&self) -> Option<OptionId> {
        let Self::Status(choices) = self else {
            return None;
        };
        let first = choices
            .iter()
            .find(|choice| choice.group == StatusGroup::ToDo)
            .or_else(|| choices.first())?;
        Some(first.id)
    }

    pub const fn date_format(&self) -> Option<DateFormat> {
        match self {
            Self::Date(format) | Self::CreatedTime(format) | Self::EditedTime(format) => {
                Some(*format)
            }
            Self::Title
            | Self::Text
            | Self::Number(_)
            | Self::Select(_)
            | Self::MultiSelect(_)
            | Self::Status(_)
            | Self::Checkbox
            | Self::Url
            | Self::Email
            | Self::Phone
            | Self::Files
            | Self::UniqueId { .. } => None,
        }
    }

    pub const fn set_date_format(&mut self, new: DateFormat) {
        if let Self::Date(format) | Self::CreatedTime(format) | Self::EditedTime(format) = self {
            *format = new;
        }
    }
}

impl Property {
    pub fn new(name: impl Into<Arc<str>>, kind: PropertyKind) -> Self {
        Self {
            id: PropertyId::new(),
            name: name.into(),
            kind,
            on_page: OnPage::default(),
            deleted_at: None,
        }
    }

    pub const fn is_title(&self) -> bool {
        matches!(self.kind, PropertyKind::Title)
    }

    pub const fn is_deleted(&self) -> bool {
        self.deleted_at.is_some()
    }
}

/// A new option, in the colour that the others use least.
pub fn new_choice(name: &str, others: &[Choice], group: StatusGroup) -> Choice {
    let used = |color: &Color| others.iter().filter(|other| other.color == *color).count();
    let color = Color::ALL.into_iter().min_by_key(used);
    Choice {
        id: OptionId::new(),
        name: name.trim().into(),
        color: color.unwrap_or(Color::Grey),
        group,
    }
}
