//! The properties and views of a database.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use jiff::Timestamp;
use tars_core::{OptionId, PropertyId, ViewId};

use crate::{
    CardPreview, Filter, GroupKey, GroupUnit, Grouping, Layout, Operator, Property, PropertyKind,
    PropertyType, Total, View,
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Schema {
    /// Includes deleted ones. This is their order on a row's page.
    pub properties: Vec<Property>,
    /// In the order of the tabs. There is always at least one.
    pub views: Vec<View>,
    /// Whether properties and views are protected, but not rows.
    pub locked: bool,
    /// Whether only the views are protected.
    pub views_locked: bool,
}

impl Schema {
    /// What a new database starts with.
    pub fn new(layout: Layout) -> Self {
        let title = Property::new("Name", PropertyKind::Title);
        let second = match layout {
            // Boards need something to group by.
            Layout::Board => Property::new("Status", PropertyKind::new(PropertyType::Status)),
            Layout::Table | Layout::List | Layout::Gallery => {
                Property::new("Tags", PropertyKind::new(PropertyType::MultiSelect))
            }
        };
        let mut schema = Self {
            properties: vec![title, second],
            ..Self::default()
        };
        schema.add_view(layout);
        schema
    }

    /// Adds what every database needs, in case some of it was damaged.
    #[must_use]
    pub fn repaired(mut self) -> Self {
        if !self.live().any(Property::is_title) {
            self.properties
                .insert(0, Property::new("Name", PropertyKind::Title));
        }
        if self.views.is_empty() {
            self.add_view(Layout::Table);
        }
        self
    }

    /// The same properties and views for another database, which needs IDs of its
    /// own. Deleted properties are left out. Also returns the new IDs.
    pub fn copied(&self) -> (Self, HashMap<PropertyId, PropertyId>) {
        let ids: HashMap<_, _> = self
            .live()
            .map(|property| (property.id, PropertyId::new()))
            .collect();
        let new = |id: PropertyId| ids.get(&id).copied();
        let properties = self.live().filter_map(|property| {
            Some(Property {
                id: new(property.id)?,
                ..property.clone()
            })
        });
        let views = self.views.iter().map(|view| {
            let mut copy = view.clone();
            copy.id = ViewId::new();
            copy.columns.retain_mut(|column| {
                let id = new(column.property);
                column.property = id.unwrap_or(column.property);
                id.is_some()
            });
            copy.filters.retain_mut(|filter| {
                let id = new(filter.property);
                filter.property = id.unwrap_or(filter.property);
                id.is_some()
            });
            copy.sorts.retain_mut(|sort| {
                let id = new(sort.property);
                sort.property = id.unwrap_or(sort.property);
                id.is_some()
            });
            copy.freeze = view.freeze.and_then(new);
            copy.grouping = view.grouping.clone().and_then(|mut grouping| {
                grouping.property = new(grouping.property)?;
                grouping.total = grouping
                    .total
                    .and_then(|(id, total)| Some((new(id)?, total)));
                Some(grouping)
            });
            let totals = view.totals.iter();
            copy.totals = totals
                .filter_map(|(id, total)| Some((new(*id)?, *total)))
                .collect::<BTreeMap<_, _>>();
            if let CardPreview::Files(id) = view.cards.preview {
                copy.cards.preview = new(id).map_or(CardPreview::None, CardPreview::Files);
            }
            copy
        });
        let copy = Self {
            properties: properties.collect(),
            views: views.collect(),
            ..Self::default()
        };
        (copy, ids)
    }

    // Properties

    /// The properties that are not deleted.
    pub fn live(&self) -> impl Iterator<Item = &Property> {
        self.properties
            .iter()
            .filter(|property| !property.is_deleted())
    }

    pub fn deleted(&self) -> impl Iterator<Item = &Property> {
        self.properties
            .iter()
            .filter(|property| property.is_deleted())
    }

    /// `None` if it is deleted.
    pub fn property(&self, id: PropertyId) -> Option<&Property> {
        self.live().find(|property| property.id == id)
    }

    pub fn property_mut(&mut self, id: PropertyId) -> Option<&mut Property> {
        self.properties
            .iter_mut()
            .find(|property| property.id == id)
    }

    pub fn title(&self) -> Option<&Property> {
        self.live().find(|property| property.is_title())
    }

    /// A name that no other property has, such as "Text 2".
    pub fn free_name(&self, wanted: &str) -> Arc<str> {
        let is_free = |name: &str| self.live().all(|property| &*property.name != name);
        if is_free(wanted) {
            return wanted.into();
        }
        (1_u32..)
            .map(|number| format!("{wanted} {number}"))
            .find(|name| is_free(name))
            .unwrap_or_default()
            .into()
    }

    /// Adds a property at the end of every view.
    pub fn add_property(&mut self, kind: PropertyType) -> PropertyId {
        let name = self.free_name(kind.label());
        self.insert(Property::new(name, PropertyKind::new(kind)))
    }

    pub fn insert(&mut self, property: Property) -> PropertyId {
        let id = property.id;
        self.properties.push(property);
        id
    }

    /// Copies a property without its values, right after it in one view.
    pub fn duplicate_property(&mut self, id: PropertyId, view: ViewId) -> Option<PropertyId> {
        let original = self.property(id).filter(|original| !original.is_title())?;
        let mut copy = Property::new(self.free_name(&original.name), original.kind.clone());
        copy.on_page = original.on_page;
        let copy = self.insert(copy);
        self.place_column(view, copy, id, true);
        Some(copy)
    }

    /// Hides a property everywhere. Its values stay. The title can't go.
    pub fn delete_property(&mut self, id: PropertyId, now: Timestamp) {
        if let Some(property) = self.property_mut(id)
            && !property.is_title()
        {
            property.deleted_at.get_or_insert(now);
        }
    }

    pub fn restore_property(&mut self, id: PropertyId) {
        let name = self.properties.iter().find(|property| property.id == id);
        let Some(name) = name.map(|property| self.free_name(&property.name)) else {
            return;
        };
        if let Some(property) = self.property_mut(id) {
            property.name = name;
            property.deleted_at = None;
        }
    }

    pub fn delete_choice(&mut self, id: PropertyId, choice: OptionId) {
        let choices = self
            .property_mut(id)
            .and_then(|property| property.kind.choices_mut());
        if let Some(choices) = choices {
            choices.retain(|other| other.id != choice);
        }
    }

    /// Removes settings of the views that don't fit the kind of a property,
    /// after that kind changed.
    pub(crate) fn refit_views(&mut self, id: PropertyId) {
        let Some(property) = self.property(id).cloned() else {
            return;
        };
        let kind = property.kind.kind();
        let operators = Operator::for_type(kind);
        let units = GroupUnit::for_type(kind);
        let totals = Total::for_type(kind);
        let fits = |filter: &Filter| {
            filter.property != id
                || (operators.contains(&filter.operator) && !filter.operator.needs_value())
        };
        for view in &mut self.views {
            view.filters.retain(fits);
            if view
                .totals
                .get(&id)
                .is_some_and(|total| !totals.contains(total))
            {
                view.totals.remove(&id);
            }
            if view.cards.preview == CardPreview::Files(id) && kind != PropertyType::Files {
                view.cards.preview = CardPreview::None;
            }
            if let Some(grouping) = &mut view.grouping {
                let is_wrong =
                    |(of, total): &(PropertyId, Total)| *of == id && !totals.contains(total);
                if grouping.total.as_ref().is_some_and(is_wrong) {
                    grouping.total = None;
                }
                if grouping.property == id {
                    let still_known = |key: &GroupKey| match key {
                        GroupKey::Choice(choice) => property.kind.choice(*choice).is_some(),
                        GroupKey::Empty
                        | GroupKey::Status(_)
                        | GroupKey::Checked(_)
                        | GroupKey::Text(_)
                        | GroupKey::Number(_)
                        | GroupKey::Day(_) => false,
                    };
                    grouping.order.retain(still_known);
                    grouping.hidden.retain(still_known);
                    grouping.closed.retain(still_known);
                    match units.first() {
                        Some(_) if units.contains(&grouping.unit) => {}
                        Some(unit) => grouping.unit = *unit,
                        None => view.grouping = None,
                    }
                }
            }
        }
    }

    // Views

    pub fn view(&self, id: ViewId) -> Option<&View> {
        self.views.iter().find(|view| view.id == id)
    }

    pub fn view_mut(&mut self, id: ViewId) -> Option<&mut View> {
        self.views.iter_mut().find(|view| view.id == id)
    }

    pub fn add_view(&mut self, layout: Layout) -> ViewId {
        let mut view = View::new(self.free_view_name(layout.label()), layout);
        if layout == Layout::Board {
            view.grouping = self.board_grouping();
        }
        let id = view.id;
        self.views.push(view);
        id
    }

    fn free_view_name(&self, wanted: &str) -> Arc<str> {
        let is_free = |name: &str| self.views.iter().all(|view| &*view.name != name);
        if is_free(wanted) {
            return wanted.into();
        }
        (1_u32..)
            .map(|number| format!("{wanted} {number}"))
            .find(|name| is_free(name))
            .unwrap_or_default()
            .into()
    }

    /// Boards are grouped by status, or else by a select or multi-select.
    fn board_grouping(&self) -> Option<Grouping> {
        [
            PropertyType::Status,
            PropertyType::Select,
            PropertyType::MultiSelect,
            PropertyType::Checkbox,
        ]
        .into_iter()
        .find_map(|kind| self.live().find(|property| property.kind.kind() == kind))
        .and_then(Grouping::new)
    }

    /// Changes the layout of a view and keeps its filters and sorts. A board
    /// needs groups, so it gets a status if nothing else can group it.
    pub fn set_layout(&mut self, id: ViewId, layout: Layout) {
        let is_grouped = self
            .view(id)
            .and_then(|view| view.grouping.as_ref())
            .is_some_and(|grouping| self.property(grouping.property).is_some());
        let grouping = (layout == Layout::Board && !is_grouped).then(|| {
            self.board_grouping().or_else(|| {
                let status = self.add_property(PropertyType::Status);
                self.property(status).and_then(Grouping::new)
            })
        });
        let Some(view) = self.view_mut(id) else {
            return;
        };
        if view.name.starts_with(view.layout.label()) {
            view.name = layout.label().into();
        }
        if layout == Layout::Gallery && view.cards.preview == CardPreview::None {
            view.cards.preview = CardPreview::Content;
        }
        view.layout = layout;
        if let Some(grouping) = grouping {
            view.grouping = grouping;
        }
    }

    /// Copies a view and puts the copy after it.
    pub fn duplicate_view(&mut self, id: ViewId) -> Option<ViewId> {
        let index = self.views.iter().position(|view| view.id == id)?;
        let mut copy = self.views[index].clone();
        copy.id = ViewId::new();
        copy.name = self.free_view_name(&copy.name);
        let id = copy.id;
        self.views.insert(index + 1, copy);
        Some(id)
    }

    /// The last view can't be deleted.
    pub fn delete_view(&mut self, id: ViewId) {
        if self.views.len() > 1 {
            self.views.retain(|view| view.id != id);
        }
    }

    /// Puts a view where another one is, which moves aside.
    pub fn move_view(&mut self, from: ViewId, to: ViewId) {
        let place = |id| self.views.iter().position(|view| view.id == id);
        if let (Some(from), Some(to)) = (place(from), place(to)) {
            let view = self.views.remove(from);
            self.views.insert(to, view);
        }
    }
}
