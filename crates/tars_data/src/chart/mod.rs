//! Charts: what they show, and how they are drawn.

mod data;
mod draw;

use serde::{Deserialize, Serialize};
use tars_core::{Color, PropertyId};

pub use self::{
    data::{ChartData, ChartPart, ChartSplit},
    draw::{ChartBox, ChartDrawing, ChartInk, ChartSpot},
};
use crate::{GroupKey, GroupUnit, Property, PropertyType, Total};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chart {
    pub kind: ChartKind,
    /// What each bar, point or slice stands for. The first property that rows
    /// can be grouped by if there is none.
    pub by: Option<ChartAxis>,
    /// How large it is. The number of rows if there is none.
    pub value: Option<(PropertyId, Total)>,
    /// Splits each bar, or draws several lines.
    pub split: Option<ChartAxis>,
    pub sort: ChartSort,
    pub omit_zero: bool,
    /// Whether each point also has everything before it.
    pub running: bool,
    pub style: ChartStyle,
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            kind: ChartKind::Bars,
            by: None,
            value: None,
            split: None,
            sort: ChartSort::Order,
            omit_zero: false,
            running: false,
            style: ChartStyle::default(),
        }
    }
}

/// A property that rows are put together by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChartAxis {
    pub property: PropertyId,
    #[serde(default)]
    pub unit: GroupUnit,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<GroupKey>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    #[default]
    Bars,
    SideBars,
    Line,
    Donut,
    Number,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartSort {
    /// The order of the options, or from the first date to the last.
    #[default]
    Order,
    OrderBack,
    Smallest,
    Largest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartStyle {
    pub colors: ChartColors,
    pub height: ChartHeight,
    pub grid: ChartGrid,
    pub axis_names: bool,
    pub labels: bool,
    pub legend: bool,
    pub smooth: bool,
    pub area: bool,
    /// The total in the middle of a donut.
    pub center: bool,
}

impl Default for ChartStyle {
    fn default() -> Self {
        Self {
            colors: ChartColors::Auto,
            height: ChartHeight::Medium,
            grid: ChartGrid::Horizontal,
            axis_names: false,
            labels: false,
            legend: true,
            smooth: false,
            area: false,
            center: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartColors {
    /// The colours of the options, or one colour if there are none.
    #[default]
    Auto,
    /// Another colour for each part.
    Colorful,
    /// Shades of one colour.
    One(Color),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartHeight {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartGrid {
    None,
    #[default]
    Horizontal,
    Vertical,
    Both,
}

impl ChartKind {
    pub const ALL: [Self; 5] = [
        Self::Bars,
        Self::SideBars,
        Self::Line,
        Self::Donut,
        Self::Number,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Bars => "Vertical bars",
            Self::SideBars => "Horizontal bars",
            Self::Line => "Line",
            Self::Donut => "Donut",
            Self::Number => "Number",
        }
    }
}

impl ChartSort {
    pub const ALL: [Self; 4] = [Self::Order, Self::OrderBack, Self::Smallest, Self::Largest];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Order => "Usual order",
            Self::OrderBack => "Reverse order",
            Self::Smallest => "Smallest first",
            Self::Largest => "Largest first",
        }
    }
}

impl ChartHeight {
    pub const ALL: [Self; 4] = [Self::Small, Self::Medium, Self::Large, Self::ExtraLarge];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
            Self::ExtraLarge => "Extra large",
        }
    }

    pub const fn pixels(self) -> f32 {
        match self {
            Self::Small => 220.,
            Self::Medium => 320.,
            Self::Large => 440.,
            Self::ExtraLarge => 600.,
        }
    }
}

impl ChartGrid {
    pub const ALL: [Self; 4] = [Self::None, Self::Horizontal, Self::Vertical, Self::Both];

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
            Self::Both => "Both",
        }
    }
}

impl ChartAxis {
    /// `None` if rows can't be put together by this property.
    pub fn new(property: &Property) -> Option<Self> {
        let unit = GroupUnit::for_type(property.kind.acts_as()).first()?;
        // As in Notion, a rollup can't be an axis.
        let is_rollup = property.kind.kind() == PropertyType::Rollup;
        (!is_rollup).then(|| Self {
            property: property.id,
            unit: *unit,
            hidden: Vec::new(),
        })
    }
}
