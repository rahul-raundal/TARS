//! Buttons: steps that happen one after another when one is clicked. A button
//! is a property of a database or a block on a page.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tars_core::{PageId, PropertyId};

use crate::{FilterGroup, Value};

/// Of the JSON in a button block.
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Button {
    pub label: Arc<str>,
    pub steps: Vec<Step>,
}

impl Default for Button {
    fn default() -> Self {
        Self {
            label: "Button".into(),
            steps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Adds blocks, written as Markdown, to the page with the button.
    Insert {
        place: InsertPlace,
        text: Arc<str>,
    },
    /// Adds a row to a database.
    Add {
        database: Option<PageId>,
        set: Vec<SetCell>,
    },
    Edit {
        pages: EditPages,
        set: Vec<SetCell>,
    },
    /// Asks first. The steps after it only happen if the user agrees.
    Confirm {
        text: Arc<str>,
    },
    Open(Open),
    /// Moves pages to the archive.
    Archive(EditPages),
    /// Shows a notification of Windows.
    Notify {
        text: Arc<str>,
    },
    /// Names for values, which later steps can use in their formulas.
    Define(Vec<Variable>),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InsertPlace {
    Above,
    #[default]
    Below,
    Top,
    Bottom,
}

impl InsertPlace {
    pub const ALL: [Self; 4] = [Self::Above, Self::Below, Self::Top, Self::Bottom];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Above => "Above the button",
            Self::Below => "Below the button",
            Self::Top => "At the top of the page",
            Self::Bottom => "At the bottom of the page",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditPages {
    /// The row with the button.
    #[default]
    This,
    /// The rows of a database that a filter lets through.
    In {
        database: Option<PageId>,
        filter: FilterGroup,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetCell {
    pub property: PropertyId,
    pub to: SetTo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetTo {
    /// `None` empties the cell.
    Value(Option<Value>),
    Formula(Arc<str>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Open {
    Page(Option<PageId>),
    Url(Arc<str>),
    /// The page that an earlier step added.
    Added,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    pub name: Arc<str>,
    pub formula: Arc<str>,
}

/// The kinds of step, for a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepType {
    Insert,
    Add,
    Edit,
    Confirm,
    Open,
    Archive,
    Notify,
    Define,
}

impl StepType {
    /// What a button can do.
    pub const ALL: [Self; 8] = [
        Self::Insert,
        Self::Add,
        Self::Edit,
        Self::Confirm,
        Self::Open,
        Self::Archive,
        Self::Notify,
        Self::Define,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Insert => "Insert blocks",
            Self::Add => "Add page to…",
            Self::Edit => "Edit pages in…",
            Self::Confirm => "Show confirmation",
            Self::Open => "Open page or URL",
            Self::Archive => "Archive pages",
            Self::Notify => "Send a notification",
            Self::Define => "Define variables",
        }
    }
}

impl Step {
    pub fn new(kind: StepType) -> Self {
        match kind {
            StepType::Insert => Self::Insert {
                place: InsertPlace::default(),
                text: "- [ ] ".into(),
            },
            StepType::Add => Self::Add {
                database: None,
                set: Vec::new(),
            },
            StepType::Edit => Self::Edit {
                pages: EditPages::default(),
                set: Vec::new(),
            },
            StepType::Confirm => Self::Confirm {
                text: "Are you sure?".into(),
            },
            StepType::Open => Self::Open(Open::Page(None)),
            StepType::Archive => Self::Archive(EditPages::default()),
            StepType::Notify => Self::Notify { text: "".into() },
            StepType::Define => Self::Define(vec![Variable {
                name: "variable1".into(),
                formula: "".into(),
            }]),
        }
    }

    pub const fn kind(&self) -> StepType {
        match self {
            Self::Insert { .. } => StepType::Insert,
            Self::Add { .. } => StepType::Add,
            Self::Edit { .. } => StepType::Edit,
            Self::Confirm { .. } => StepType::Confirm,
            Self::Open(_) => StepType::Open,
            Self::Archive(_) => StepType::Archive,
            Self::Notify { .. } => StepType::Notify,
            Self::Define(_) => StepType::Define,
        }
    }
}

#[derive(Serialize)]
struct Write<'a> {
    v: u32,
    #[serde(flatten)]
    button: &'a Button,
}

impl Button {
    /// The text that a block keeps.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&Write {
            v: VERSION,
            button: self,
        })
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}
