//! A way to look at a database: its layout, and what it shows in which order.

use std::{collections::BTreeMap, sync::Arc};

use serde::{Deserialize, Serialize};
use tars_core::{PageId, PropertyId, ViewId};

use crate::{
    Calendar, Chart, ColorRule, Filter, FilterGroup, Form, Grouping, Nesting, Property, Schema,
    Timeline, Total,
};

/// The width of a new column.
pub const DEFAULT_WIDTH: u16 = 180;
pub const TITLE_WIDTH: u16 = 280;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    /// The ID, name and layout are stored beside the rest.
    #[serde(skip, default = "ViewId::new")]
    pub id: ViewId,
    #[serde(skip)]
    pub name: Arc<str>,
    #[serde(skip)]
    pub layout: Layout,
    /// In the order they are shown. Newer properties may be missing, so read
    /// this with [`Schema::columns`].
    pub columns: Vec<Column>,
    /// Columns up to this one stay in place when the table scrolls sideways.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freeze: Option<PropertyId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    /// Rows have to fit this and all the filters.
    #[serde(skip_serializing_if = "FilterGroup::is_empty")]
    pub advanced: FilterGroup,
    /// The first one matters most.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sorts: Vec<Sort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grouping: Option<Grouping>,
    /// Inside each group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub_grouping: Option<Grouping>,
    /// The first one that fits wins.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<ColorRule>,
    pub nesting: Nesting,
    /// What new rows of this view start with, if not the usual template.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<PageId>,
    /// Under the columns of a table.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub totals: BTreeMap<PropertyId, Total>,
    pub open_in: OpenIn,
    pub cards: Cards,
    // Only used by one layout each, but kept when it changes.
    pub calendar: Calendar,
    pub timeline: Timeline,
    pub chart: Chart,
    pub form: Form,
}

impl Default for View {
    fn default() -> Self {
        Self::new("", Layout::Table)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Layout {
    #[default]
    Table,
    Board,
    List,
    Gallery,
    Calendar,
    Timeline,
    Chart,
    Form,
}

/// How a property is shown in a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub property: PropertyId,
    pub visible: bool,
    /// In logical pixels at 100% zoom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u16>,
    #[serde(default)]
    pub wrap: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sort {
    pub property: PropertyId,
    #[serde(default)]
    pub descending: bool,
}

/// Where a row opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenIn {
    #[default]
    Side,
    Center,
    Full,
}

/// How the cards of a board or gallery look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cards {
    pub preview: CardPreview,
    pub size: CardSize,
    /// Shows whole pictures instead of filling the card.
    pub fit: bool,
    /// Colours the columns of a board like their options.
    pub color_columns: bool,
}

impl Default for Cards {
    fn default() -> Self {
        Self {
            preview: CardPreview::None,
            size: CardSize::Medium,
            fit: false,
            color_columns: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardPreview {
    None,
    Cover,
    /// The start of the page's text, or its first picture.
    Content,
    /// The first picture of a files property.
    Files(PropertyId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardSize {
    Small,
    Medium,
    Large,
}

impl Layout {
    pub const ALL: [Self; 8] = [
        Self::Table,
        Self::Board,
        Self::List,
        Self::Gallery,
        Self::Calendar,
        Self::Timeline,
        Self::Chart,
        Self::Form,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Table => "Table",
            Self::Board => "Board",
            Self::List => "List",
            Self::Gallery => "Gallery",
            Self::Calendar => "Calendar",
            Self::Timeline => "Timeline",
            Self::Chart => "Chart",
            Self::Form => "Form",
        }
    }

    /// The name in the database file. It must never change.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Board => "board",
            Self::List => "list",
            Self::Gallery => "gallery",
            Self::Calendar => "calendar",
            Self::Timeline => "timeline",
            Self::Chart => "chart",
            Self::Form => "form",
        }
    }
}

impl OpenIn {
    pub const ALL: [Self; 3] = [Self::Side, Self::Center, Self::Full];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Side => "Side peek",
            Self::Center => "Centre peek",
            Self::Full => "Full page",
        }
    }
}

impl CardSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }
}

impl View {
    pub fn new(name: impl Into<Arc<str>>, layout: Layout) -> Self {
        let is_gallery = layout == Layout::Gallery;
        Self {
            id: ViewId::new(),
            name: name.into(),
            layout,
            columns: Vec::new(),
            freeze: None,
            filters: Vec::new(),
            advanced: FilterGroup::default(),
            sorts: Vec::new(),
            grouping: None,
            sub_grouping: None,
            colors: Vec::new(),
            nesting: Nesting::default(),
            template: None,
            totals: BTreeMap::new(),
            open_in: if is_gallery || layout == Layout::Calendar {
                OpenIn::Center
            } else {
                OpenIn::Side
            },
            cards: Cards {
                preview: if is_gallery {
                    CardPreview::Content
                } else {
                    CardPreview::None
                },
                ..Cards::default()
            },
            calendar: Calendar::default(),
            timeline: Timeline::default(),
            chart: Chart::default(),
            form: Form::default(),
        }
    }
}

impl View {
    /// Gives properties new IDs. Settings about a property that gets none are
    /// dropped.
    pub(crate) fn replace_properties(&mut self, new: &impl Fn(PropertyId) -> Option<PropertyId>) {
        let replace = |id: &mut PropertyId| match new(*id) {
            Some(new) => {
                *id = new;
                true
            }
            None => false,
        };
        self.columns
            .retain_mut(|column| replace(&mut column.property));
        self.filters
            .retain_mut(|filter| replace(&mut filter.property));
        self.advanced
            .retain(&mut |filter| replace(&mut filter.property));
        self.colors.retain_mut(|rule| {
            rule.cell.as_mut().is_none_or(replace) && replace(&mut rule.filter.property)
        });
        self.sorts.retain_mut(|sort| replace(&mut sort.property));
        self.freeze = self.freeze.and_then(new);
        for place in [&mut self.grouping, &mut self.sub_grouping] {
            if let Some(grouping) = place {
                grouping.total = grouping
                    .total
                    .and_then(|(id, total)| Some((new(id)?, total)));
                if !replace(&mut grouping.property) {
                    *place = None;
                }
            }
        }
        let totals = std::mem::take(&mut self.totals).into_iter();
        self.totals = totals
            .filter_map(|(id, total)| Some((new(id)?, total)))
            .collect();
        if let CardPreview::Files(id) = self.cards.preview {
            self.cards.preview = new(id).map_or(CardPreview::None, CardPreview::Files);
        }
        self.calendar.date = self.calendar.date.and_then(new);
        self.timeline.start = self.timeline.start.and_then(new);
        self.timeline.end = self.timeline.end.and_then(new);
        for place in [&mut self.chart.by, &mut self.chart.split] {
            if place
                .as_mut()
                .is_some_and(|axis| !replace(&mut axis.property))
            {
                *place = None;
            }
        }
        let value = self.chart.value;
        self.chart.value = value.and_then(|(id, total)| Some((new(id)?, total)));
        self.form.questions.retain_mut(|question| {
            question.when = question.when.take().and_then(|mut when| {
                when.question = new(when.question)?;
                Some(when)
            });
            replace(&mut question.property)
        });
        self.template = None;
    }
}

impl Schema {
    /// The columns of a view with their properties, in order. Properties that
    /// are newer than the view come last.
    pub fn columns(&self, view: &View) -> Vec<(Column, &Property)> {
        let mut columns: Vec<_> = view
            .columns
            .iter()
            .filter_map(|column| Some((*column, self.property(column.property)?)))
            .collect();
        for property in self.live() {
            let is_known = columns.iter().any(|(_, known)| known.id == property.id);
            if !is_known {
                let column = Column {
                    property: property.id,
                    // Cards and lists stay short unless the user wants more.
                    visible: view.layout == Layout::Table || property.is_title(),
                    width: None,
                    wrap: false,
                };
                columns.push((column, property));
            }
        }
        for (column, property) in &mut columns {
            // Without its title a row could not be told from the others.
            if property.is_title() && view.layout != Layout::Gallery {
                column.visible = true;
            }
        }
        columns
    }

    pub fn visible_columns(&self, view: &View) -> Vec<(Column, &Property)> {
        let mut columns = self.columns(view);
        columns.retain(|(column, _)| column.visible);
        columns
    }

    /// Writes down every column of a view, so one of them can be changed.
    fn settle_columns(&mut self, view: ViewId) -> Option<&mut View> {
        let columns = self.columns(self.view(view)?);
        let columns = columns.into_iter().map(|(column, _)| column).collect();
        let view = self.view_mut(view)?;
        // A deleted property comes back where it was.
        let deleted: Vec<_> = view
            .columns
            .iter()
            .enumerate()
            .filter(|(_, old)| {
                let kept: &Vec<Column> = &columns;
                !kept.iter().any(|new| new.property == old.property)
            })
            .map(|(index, old)| (index, *old))
            .collect();
        view.columns = columns;
        for (index, column) in deleted {
            let index = index.min(view.columns.len());
            view.columns.insert(index, column);
        }
        Some(view)
    }

    pub fn change_column(
        &mut self,
        view: ViewId,
        property: PropertyId,
        change: impl FnOnce(&mut Column),
    ) {
        let column = self.settle_columns(view).and_then(|view| {
            view.columns
                .iter_mut()
                .find(|column| column.property == property)
        });
        if let Some(column) = column {
            change(column);
        }
    }

    /// Puts a column where another one is, which moves aside.
    pub fn move_column(&mut self, view: ViewId, from: PropertyId, to: PropertyId) {
        let Some(view) = self.settle_columns(view) else {
            return;
        };
        let place = |id| view.columns.iter().position(|column| column.property == id);
        if let (Some(from), Some(to)) = (place(from), place(to)) {
            let column = view.columns.remove(from);
            view.columns.insert(to, column);
        }
    }

    /// Shows a new property right after, or before, another one.
    pub fn place_column(&mut self, view: ViewId, new: PropertyId, beside: PropertyId, after: bool) {
        let Some(view) = self.settle_columns(view) else {
            return;
        };
        let place = |id| view.columns.iter().position(|column| column.property == id);
        let Some(from) = place(new) else {
            return;
        };
        let mut column = view.columns.remove(from);
        column.visible = true;
        let beside = view
            .columns
            .iter()
            .position(|column| column.property == beside);
        let to = beside.map_or(view.columns.len(), |beside| beside + usize::from(after));
        view.columns.insert(to, column);
    }
}
