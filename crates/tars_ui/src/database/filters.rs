//! Filters inside each other, which all have to fit or only one of them.

use std::collections::HashMap;

use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, SharedString, Subscription, Window, div,
    prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{PageId, PropertyId};
use tars_data::{
    Day, Filter, FilterGroup, FilterValue, Operator, Period, Property, PropertyType, Rule, Schema,
    parse_moment, parse_number,
};

use super::{act, menus::icon, panels::select};
use crate::{
    dates,
    library::Library,
    page_picker::{PagePicker, PickEvent, PickFrom},
};

pub(crate) struct FilterChanged(pub FilterGroup);

/// The place of a rule: each number is a rule of the group before.
type Path = Vec<usize>;

pub(crate) struct FilterForm {
    library: Entity<Library>,
    database: PageId,
    group: FilterGroup,
    /// Where values are typed.
    fields: HashMap<Path, (Entity<InputState>, Subscription)>,
    /// The pages for a relation, while they are chosen.
    picking: Option<(Path, Entity<PagePicker>, Subscription)>,
    /// Whether there is always exactly one filter.
    is_single: bool,
}

impl EventEmitter<FilterChanged> for FilterForm {}

/// What is typed for a value, if it is typed at all.
pub(super) fn typed_text(value: &FilterValue) -> String {
    match value {
        FilterValue::Text(text) => text.to_string(),
        FilterValue::Number(number) => number.to_string(),
        FilterValue::Day(Day::Exact(date)) => date.strftime("%-d %b %Y").to_string(),
        FilterValue::None
        | FilterValue::Choices(_)
        | FilterValue::Checked(_)
        | FilterValue::Day(_)
        | FilterValue::Period(_)
        | FilterValue::Pages(_) => String::new(),
    }
}

/// Reads what was typed. `None` if it isn't a value yet, such as half a date.
pub(super) fn read_typed(typed: &str, kind: PropertyType) -> Option<FilterValue> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Some(FilterValue::None);
    }
    if kind.is_text() {
        return Some(FilterValue::Text(typed.into()));
    }
    if kind.is_date() {
        let moment = parse_moment(typed, dates::today())?;
        return Some(FilterValue::Day(Day::Exact(moment.date)));
    }
    parse_number(typed).map(FilterValue::Number)
}

/// The properties that rows can be filtered by.
pub(super) fn can_filter(property: &Property) -> bool {
    !Operator::for_type(property.kind.acts_as()).is_empty()
}

pub(super) const fn has_field(kind: PropertyType, operator: Operator) -> bool {
    if !operator.needs_value() {
        return false;
    }
    match kind {
        PropertyType::Title
        | PropertyType::Text
        | PropertyType::Number
        | PropertyType::Url
        | PropertyType::Email
        | PropertyType::Phone
        | PropertyType::Place
        | PropertyType::UniqueId => true,
        PropertyType::Date | PropertyType::CreatedTime | PropertyType::EditedTime => {
            !matches!(operator, Operator::Within)
        }
        PropertyType::Select
        | PropertyType::MultiSelect
        | PropertyType::Status
        | PropertyType::Checkbox
        | PropertyType::Files
        | PropertyType::Relation
        | PropertyType::Rollup
        | PropertyType::Formula
        | PropertyType::Button => false,
    }
}

fn rule_at<'a>(group: &'a mut FilterGroup, path: &[usize]) -> Option<&'a mut Rule> {
    let (last, before) = path.split_last()?;
    group.group_at(before)?.rules.get_mut(*last)
}

fn filter_at<'a>(group: &'a mut FilterGroup, path: &[usize]) -> Option<&'a mut Filter> {
    match rule_at(group, path)? {
        Rule::One(filter) => Some(filter),
        Rule::Group(_) => None,
    }
}

fn below(path: &[usize], index: usize) -> Path {
    path.iter().copied().chain([index]).collect()
}

fn path_name(path: &[usize]) -> String {
    let names: Vec<_> = path.iter().map(ToString::to_string).collect();
    names.join("-")
}

impl FilterForm {
    pub(crate) fn new(library: Entity<Library>, database: PageId, group: FilterGroup) -> Self {
        Self {
            library,
            database,
            group,
            fields: HashMap::new(),
            picking: None,
            is_single: false,
        }
    }

    /// Only one filter, such as for a colour.
    pub(crate) fn one(library: Entity<Library>, database: PageId, filter: Filter) -> Self {
        let group = FilterGroup {
            any: false,
            rules: vec![Rule::One(filter)],
        };
        Self {
            is_single: true,
            ..Self::new(library, database, group)
        }
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut FilterGroup)) {
        change(&mut self.group);
        cx.emit(FilterChanged(self.group.clone()));
        cx.notify();
    }

    /// Changes which rules there are, so that places mean something else.
    fn rearrange(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut FilterGroup)) {
        self.fields.clear();
        self.picking = None;
        self.change(cx, change);
    }

    fn change_filter(
        &mut self,
        path: &[usize],
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Filter),
    ) {
        self.change(cx, |group| {
            if let Some(filter) = filter_at(group, path) {
                change(filter);
            }
        });
    }

    fn field(
        &mut self,
        path: &Path,
        value: &FilterValue,
        kind: PropertyType,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some((field, _)) = self.fields.get(path) {
            return field.clone();
        }
        let text = typed_text(value);
        let hint = if kind.is_date() { "Date" } else { "Value" };
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(hint)
                .default_value(text)
        });
        let place = path.clone();
        let typed = cx.subscribe(&field, move |this, field, event, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            if let Some(value) = read_typed(&field.read(cx).value(), kind) {
                this.change_filter(&place, cx, |filter| filter.value = value);
            }
        });
        self.fields.insert(path.clone(), (field.clone(), typed));
        field
    }

    fn add_filter(&mut self, path: &[usize], cx: &mut Context<Self>) {
        let schema = self.library.read(cx).schema(self.database).cloned();
        let property = schema
            .as_ref()
            .and_then(|schema| schema.live().find(|one| can_filter(one)));
        let Some(filter) = property.map(Filter::new) else {
            return;
        };
        self.change(cx, |group| {
            if let Some(group) = group.group_at(path) {
                group.rules.push(Rule::One(filter));
            }
        });
    }

    fn add_group(&mut self, path: &[usize], cx: &mut Context<Self>) {
        let schema = self.library.read(cx).schema(self.database).cloned();
        let property = schema
            .as_ref()
            .and_then(|schema| schema.live().find(|one| can_filter(one)));
        let rules = property.map(|property| Rule::One(Filter::new(property)));
        self.change(cx, |group| {
            if let Some(group) = group.group_at(path) {
                group.rules.push(Rule::Group(FilterGroup {
                    any: !group.any,
                    rules: rules.into_iter().collect(),
                }));
            }
        });
    }

    fn pick_pages(
        &mut self,
        path: Path,
        target: PageId,
        chosen: Vec<PageId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picking.take().is_some_and(|(open, ..)| open == path) {
            return cx.notify();
        }
        let library = self.library.clone();
        let from = PickFrom::Rows(target);
        let picker = cx.new(|cx| PagePicker::new(library, from, chosen, false, window, cx));
        picker.update(cx, |picker, cx| picker.focus(window, cx));
        let place = path.clone();
        let picked = cx.subscribe(&picker, move |this, _, event, cx| match event {
            PickEvent::Changed(pages) => {
                let value = FilterValue::Pages(pages.clone());
                this.change_filter(&place, cx, |filter| filter.value = value);
            }
            PickEvent::Done => {
                this.picking = None;
                cx.notify();
            }
            PickEvent::Open(_) => {}
        });
        self.picking = Some((path, picker, picked));
        cx.notify();
    }

    fn value(
        &mut self,
        path: &Path,
        filter: &Filter,
        property: &Property,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !filter.operator.needs_value() {
            return None;
        }
        let kind = property.kind.acts_as();
        let name = path_name(path);
        let id = SharedString::from(format!("filter-value-{name}"));
        let place = path.clone();
        let choose = move |this: &mut Self, value, _: &mut Window, cx: &mut Context<Self>| {
            this.fields.remove(&place);
            this.change_filter(&place, cx, |filter| filter.value = value);
        };
        let field = has_field(kind, filter.operator)
            .then(|| self.field(path, &filter.value, kind, window, cx));
        Some(match kind {
            PropertyType::Checkbox => {
                let options = vec![
                    ("Checked".into(), FilterValue::Checked(true)),
                    ("Unchecked".into(), FilterValue::Checked(false)),
                ];
                select(id, &filter.value, options, cx, choose).into_any_element()
            }
            PropertyType::Select | PropertyType::MultiSelect | PropertyType::Status => {
                let chosen = match &filter.value {
                    FilterValue::Choices(ids) => ids.clone(),
                    _ => Vec::new(),
                };
                let choices = property.kind.choices().to_vec();
                let label = if chosen.is_empty() {
                    "Options".into()
                } else {
                    filter.value_label(property)
                };
                let (form, place) = (cx.weak_entity(), path.clone());
                Button::new(id)
                    .small()
                    .child(
                        div()
                            .max_w(rems(10.))
                            .truncate()
                            .child(SharedString::from(label)),
                    )
                    .dropdown_caret(true)
                    .dropdown_menu(move |menu, _, _| {
                        choices
                            .iter()
                            .fold(menu, |menu, choice| {
                                let (id, place, mut ids) =
                                    (choice.id, place.clone(), chosen.clone());
                                let is_on = ids.contains(&id);
                                if is_on {
                                    ids.retain(|one| *one != id);
                                } else {
                                    ids.push(id);
                                }
                                menu.item(
                                    PopupMenuItem::new(SharedString::from(choice.name.clone()))
                                        .checked(is_on)
                                        .on_click(act(&form, move |this: &mut Self, _, cx| {
                                            let value = FilterValue::Choices(ids.clone());
                                            this.change_filter(&place, cx, |filter| {
                                                filter.value = value;
                                            });
                                        })),
                                )
                            })
                            .scrollable(true)
                    })
                    .into_any_element()
            }
            PropertyType::Relation => {
                let target = property.kind.relation()?.database?;
                let chosen = match &filter.value {
                    FilterValue::Pages(pages) => pages.clone(),
                    _ => Vec::new(),
                };
                let label = pages_label(self.library.read(cx), &chosen);
                let place = path.clone();
                Button::new(id)
                    .small()
                    .child(div().max_w(rems(10.)).truncate().child(label))
                    .dropdown_caret(true)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick_pages(place.clone(), target, chosen.clone(), window, cx);
                    }))
                    .into_any_element()
            }
            _ if filter.operator == Operator::Within => {
                select(id, &filter.value, periods(), cx, choose).into_any_element()
            }
            _ if kind.is_date() => h_flex()
                .gap_1()
                .children(field.map(|field| Input::new(&field).small().w(rems(7.))))
                .child(select(id, &filter.value, days(), cx, choose))
                .into_any_element(),
            PropertyType::Title
            | PropertyType::Text
            | PropertyType::Number
            | PropertyType::Date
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
            | PropertyType::Place => Input::new(&field?).small().w(rems(10.)).into_any_element(),
        })
    }

    fn line(
        &mut self,
        path: &Path,
        filter: &Filter,
        schema: &Schema,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = path_name(path);
        let Some(property) = schema.property(filter.property) else {
            return div().into_any_element();
        };
        let kind = property.kind.acts_as();
        let properties = schema.live().filter(|one| can_filter(one));
        let options = properties
            .map(|one| (SharedString::from(one.name.clone()), one.id))
            .collect();
        let operators = Operator::for_type(kind).iter();
        let operators = operators
            .map(|operator| (operator.label(kind).into(), *operator))
            .collect();
        let (to_property, to_operator) = (path.clone(), path.clone());
        let by_property = select(
            SharedString::from(format!("filter-property-{name}")),
            &filter.property,
            options,
            cx,
            move |this: &mut Self, id: PropertyId, _, cx| {
                let schema = this.library.read(cx).schema(this.database).cloned();
                let property = schema.as_ref().and_then(|schema| schema.property(id));
                if let Some(new) = property.map(Filter::new) {
                    this.fields.remove(&to_property);
                    this.picking = None;
                    this.change_filter(&to_property, cx, |filter| *filter = new);
                }
            },
        );
        let by_operator = select(
            SharedString::from(format!("filter-operator-{name}")),
            &filter.operator,
            operators,
            cx,
            move |this: &mut Self, operator, _, cx| {
                this.change_filter(&to_operator, cx, |filter| filter.set_operator(operator));
            },
        );
        let value = self.value(path, filter, property, window, cx);
        let picker = self
            .picking
            .as_ref()
            .filter(|(open, ..)| open == path)
            .map(|(_, picker, _)| div().pl_4().py_1().w(rems(20.)).child(picker.clone()));
        v_flex()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .child(by_property)
                    .child(by_operator)
                    .children(value),
            )
            .children(picker)
            .into_any_element()
    }

    fn rules(
        &mut self,
        group: &FilterGroup,
        path: &Path,
        schema: &Schema,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let radius = cx.theme().radius;
        let mut lines = Vec::new();
        for (index, rule) in group.rules.iter().enumerate() {
            let at = below(path, index);
            let name = path_name(&at);
            // The second one says how all of them are joined.
            let word: AnyElement = match index {
                0 => div()
                    .px_2()
                    .text_color(muted)
                    .child("Where")
                    .into_any_element(),
                1 => {
                    let options = vec![("And".into(), false), ("Or".into(), true)];
                    let place = path.clone();
                    select(
                        SharedString::from(format!("join-{name}")),
                        &group.any,
                        options,
                        cx,
                        move |this: &mut Self, any, _, cx| {
                            this.change(cx, |group| {
                                if let Some(group) = group.group_at(&place) {
                                    group.any = any;
                                }
                            });
                        },
                    )
                    .into_any_element()
                }
                _ => div()
                    .px_2()
                    .text_color(muted)
                    .child(if group.any { "Or" } else { "And" })
                    .into_any_element(),
            };
            let content = match rule {
                Rule::One(filter) => self.line(&at, filter, schema, window, cx),
                Rule::Group(inner) => div()
                    .p_2()
                    .rounded(radius)
                    .border_1()
                    .border_color(border)
                    .child(self.rules(inner, &at, schema, window, cx))
                    .into_any_element(),
            };
            let removed = at.clone();
            lines.push(
                h_flex()
                    .items_start()
                    .gap_1()
                    .child(div().flex_none().w(rems(4.)).min_h(rems(1.75)).child(word))
                    .child(div().flex_1().min_w_0().child(content))
                    .child(
                        Button::new(SharedString::from(format!("remove-{name}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Trash)
                            .tooltip("Remove")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rearrange(cx, |group| {
                                    if let Some((last, before)) = removed.split_last()
                                        && let Some(group) = group.group_at(before)
                                        && *last < group.rules.len()
                                    {
                                        group.rules.remove(*last);
                                    }
                                });
                            })),
                    ),
            );
        }
        let name = path_name(path);
        let (one, more) = (path.clone(), path.clone());
        v_flex().gap_1p5().children(lines).child(
            h_flex()
                .gap_1()
                .child(
                    Button::new(SharedString::from(format!("add-rule-{name}")))
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .label("Add filter")
                        .on_click(cx.listener(move |this, _, _, cx| this.add_filter(&one, cx))),
                )
                .when(path.len() + 1 < FilterGroup::DEEPEST, |row| {
                    row.child(
                        Button::new(SharedString::from(format!("add-group-{name}")))
                            .ghost()
                            .small()
                            .icon(icon("list-tree"))
                            .label("Add filter group")
                            .on_click(cx.listener(move |this, _, _, cx| this.add_group(&more, cx))),
                    )
                }),
        )
    }
}

/// The titles of some pages in one line.
pub(super) fn pages_label(library: &Library, pages: &[PageId]) -> SharedString {
    let titles: Vec<_> = pages
        .iter()
        .filter_map(|page| Some(library.note(*page)?.display_title()))
        .collect();
    if titles.is_empty() {
        "Pages".into()
    } else {
        titles.join(", ").into()
    }
}

pub(super) fn periods() -> Vec<(SharedString, FilterValue)> {
    Period::ALL
        .into_iter()
        .map(|period| (period.label().into(), FilterValue::Period(period)))
        .collect()
}

/// Days that move along with today.
pub(super) fn days() -> Vec<(SharedString, FilterValue)> {
    Day::RELATIVE
        .into_iter()
        .map(|day| (day.label().into(), FilterValue::Day(day)))
        .collect()
}

/// What a filter says, in a few words.
pub(super) fn filter_text(filter: &Filter, property: &Property, library: &Library) -> String {
    if !filter.is_ready() {
        return property.name.to_string();
    }
    let operator = filter.operator.label(property.kind.acts_as());
    let value = match &filter.value {
        _ if !filter.operator.needs_value() => String::new(),
        FilterValue::Pages(pages) => pages_label(library, pages).to_string(),
        _ => filter.value_label(property),
    };
    format!("{}: {operator} {value}", property.name)
        .trim_end()
        .to_owned()
}

impl Render for FilterForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(schema) = self.library.read(cx).schema(self.database).cloned() else {
            return div();
        };
        let group = self.group.clone();
        if self.is_single {
            let line = match group.rules.first() {
                Some(Rule::One(filter)) => Some(self.line(&vec![0], filter, &schema, window, cx)),
                Some(Rule::Group(_)) | None => None,
            };
            return div().text_sm().children(line);
        }
        self.rules(&group, &Path::new(), &schema, window, cx)
            .text_sm()
            .debug_selector(|| "filter-form".into())
    }
}
