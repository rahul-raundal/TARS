//! The properties and views of a database.

use std::{collections::HashMap, sync::Arc};

use jiff::Timestamp;
use tars_core::{OptionId, PageId, PropertyId, ViewId};

use crate::{
    Automation, CardPreview, ChartAxis, Dependencies, EditPages, Filter, Form, GroupKey, GroupUnit,
    Grouping, Layout, Property, PropertyKind, PropertyType, RepeatingTemplate, SetTo, Step,
    SubItems, Total, View,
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
    /// Read these with [`Schema::sub_items`] and [`Schema::dependencies`],
    /// which make sure that their properties are still there.
    pub sub_items: Option<SubItems>,
    pub dependencies: Option<Dependencies>,
    /// What new rows start with.
    pub template: Option<PageId>,
    pub repeats: Vec<RepeatingTemplate>,
    pub automations: Vec<Automation>,
}

impl Schema {
    /// What a new database starts with.
    pub fn new(layout: Layout) -> Self {
        let title = Property::new("Name", PropertyKind::Title);
        let second = match layout {
            // Boards need something to group by.
            Layout::Board => Property::new("Status", PropertyKind::new(PropertyType::Status)),
            Layout::Chart => Property::new("Status", PropertyKind::new(PropertyType::Status)),
            Layout::Calendar | Layout::Timeline => {
                Property::new("Date", PropertyKind::new(PropertyType::Date))
            }
            Layout::Table | Layout::List | Layout::Gallery | Layout::Form => {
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
    ///
    /// A relation to another database is only one-way in the copy, as in Notion.
    pub fn copied(&self, from: PageId, to: PageId) -> (Self, HashMap<PropertyId, PropertyId>) {
        let ids: HashMap<_, _> = self
            .live()
            .map(|property| (property.id, PropertyId::new()))
            .collect();
        let new = |id: PropertyId| ids.get(&id).copied();
        let database = |id: PageId| if id == from { to } else { id };
        // A property of another database keeps its ID.
        let of = |other: Option<PageId>, id: PropertyId| {
            if other == Some(from) {
                new(id)
            } else {
                Some(id)
            }
        };
        let in_copy = |other: Option<PageId>, filter: &mut Filter| {
            let id = of(other, filter.property);
            filter.property = id.unwrap_or(filter.property);
            id.is_some()
        };
        let formula = |source: &str| -> Arc<str> {
            let mut source = source.to_owned();
            for (old, new) in &ids {
                source = source.replace(&old.to_string(), &new.to_string());
            }
            source.into()
        };
        let target = |relation: Option<PropertyId>| {
            let property = relation.and_then(|id| self.property(id));
            property.and_then(|property| property.kind.relation()?.database)
        };
        let properties = self.live().filter_map(|property| {
            let mut copy = Property {
                id: new(property.id)?,
                ..property.clone()
            };
            match &mut copy.kind {
                PropertyKind::Relation(relation) => {
                    let is_own = relation.database == Some(from);
                    relation.other = relation.other.filter(|_| is_own).and_then(new);
                    relation.database = relation.database.map(database);
                }
                PropertyKind::Rollup(rollup) => {
                    let other = target(rollup.relation);
                    rollup.relation = rollup.relation.and_then(new);
                    rollup.property = rollup.property.and_then(|id| of(other, id));
                }
                PropertyKind::Formula(one) => one.source = formula(&one.source),
                PropertyKind::Button(button) => {
                    for step in &mut button.steps {
                        let (of_step, set) = match step {
                            Step::Add { database, set } => (*database, set),
                            Step::Edit {
                                pages: EditPages::This,
                                set,
                            } => (Some(from), set),
                            Step::Edit {
                                pages: EditPages::In { database, filter },
                                set,
                            } => {
                                let other = *database;
                                filter.retain(&mut |filter| in_copy(other, filter));
                                (other, set)
                            }
                            Step::Archive(EditPages::In {
                                database: other,
                                filter,
                            }) => {
                                filter.retain(&mut |filter| in_copy(*other, filter));
                                *other = other.map(database);
                                continue;
                            }
                            Step::Define(variables) => {
                                for variable in variables {
                                    variable.formula = formula(&variable.formula);
                                }
                                continue;
                            }
                            Step::Insert { .. }
                            | Step::Confirm { .. }
                            | Step::Open(_)
                            | Step::Archive(EditPages::This)
                            | Step::Notify { .. } => continue,
                        };
                        set.retain_mut(|cell| {
                            let id = of(of_step, cell.property);
                            cell.property = id.unwrap_or(cell.property);
                            if let SetTo::Formula(source) = &mut cell.to {
                                *source = formula(source);
                            }
                            id.is_some()
                        });
                        if let Step::Add {
                            database: other, ..
                        }
                        | Step::Edit {
                            pages:
                                EditPages::In {
                                    database: other, ..
                                },
                            ..
                        } = step
                        {
                            *other = other.map(database);
                        }
                    }
                }
                PropertyKind::Title
                | PropertyKind::Text
                | PropertyKind::Number(_)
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
                | PropertyKind::UniqueId { .. }
                | PropertyKind::Place => {}
            }
            Some(copy)
        });
        let views = self.views.iter().map(|view| {
            let mut copy = view.clone();
            copy.id = ViewId::new();
            copy.replace_properties(&new);
            copy
        });
        let copy = Self {
            properties: properties.collect(),
            views: views.collect(),
            sub_items: self.sub_items().and_then(|items| {
                Some(SubItems {
                    parent: new(items.parent)?,
                    children: new(items.children)?,
                })
            }),
            dependencies: self.dependencies().and_then(|old| {
                Some(Dependencies {
                    blocked_by: new(old.blocked_by)?,
                    blocking: new(old.blocking)?,
                    date: new(old.date)?,
                    ..old
                })
            }),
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
    pub(crate) fn refit_views(&mut self, id: PropertyId, keeps_values: bool) {
        let Some(property) = self.property(id).cloned() else {
            return;
        };
        let kind = property.kind.acts_as();
        let units = GroupUnit::for_type(kind);
        let totals = Total::for_type(kind);
        let fits = |filter: &Filter| {
            filter.property != id
                || (filter.suits(kind) && (keeps_values || !filter.operator.needs_value()))
        };
        for view in &mut self.views {
            view.filters.retain(fits);
            view.advanced.retain(&mut |filter| fits(filter));
            view.colors.retain(|rule| fits(&rule.filter));
            let can_group = |axis: &ChartAxis| axis.property != id || units.contains(&axis.unit);
            view.chart.by = view.chart.by.take().filter(can_group);
            view.chart.split = view.chart.split.take().filter(can_group);
            view.chart.value = view
                .chart
                .value
                .filter(|(of, total)| *of != id || totals.contains(total));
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
            for place in [&mut view.grouping, &mut view.sub_grouping] {
                let Some(grouping) = place else {
                    continue;
                };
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
                        | GroupKey::Day(_)
                        | GroupKey::Page(_) => false,
                    };
                    grouping.order.retain(still_known);
                    grouping.hidden.retain(still_known);
                    grouping.closed.retain(still_known);
                    match units.first() {
                        Some(_) if units.contains(&grouping.unit) => {}
                        Some(unit) => grouping.unit = *unit,
                        None => *place = None,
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
        if layout == Layout::Form {
            view.form = Form::new(self);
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
        // Nothing can be on a calendar or timeline without a date.
        let needs_date = matches!(layout, Layout::Calendar | Layout::Timeline);
        if needs_date && self.date_or_first(None).is_none() {
            self.add_property(PropertyType::Date);
        }
        let form = (layout == Layout::Form).then(|| Form::new(self));
        let Some(view) = self.view_mut(id) else {
            return;
        };
        if view.form.questions.is_empty()
            && let Some(form) = form
        {
            view.form = form;
        }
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
