//! Boxes with several settings, which stay open while they are changed.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, Entity, Pixels, Point, SharedString, Stateful, Subscription,
    Window, div, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    switch::Switch,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{Color, OptionId, PageId, PropertyId, ViewId};
use tars_data::{
    CardPreview, CardSize, Choice, Currency, DateFormat, FilterValue, GroupKey, GroupUnit,
    Grouping, Layout, NumberFormat, NumberShow, NumberStyle, OnPage, OpenIn, Operator, Property,
    PropertyKind, PropertyType, Schema, StatusGroup, Total, View, new_choice, parse_number,
};

use super::{
    At, DatabaseView, Place, Popup,
    cell::{choice_tag, color_label, popup_box, type_icon},
    filters::{FilterForm, days, periods, read_typed, typed_text},
    settings::RuleForms,
    toolbar::layout_icon,
};
use crate::{
    drag::DragLabel,
    icons::symbol,
    page_picker::{PagePicker, PickEvent, PickFrom},
};

/// The groups of a view, or those inside them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Which {
    Outer,
    Inner,
}

impl Which {
    pub(super) const fn of(at: At) -> Self {
        match at.inner {
            None => Self::Outer,
            Some(_) => Self::Inner,
        }
    }

    pub(super) const fn of_view(self, view: &View) -> Option<&Grouping> {
        match self {
            Self::Outer => view.grouping.as_ref(),
            Self::Inner => view.sub_grouping.as_ref(),
        }
    }

    pub(super) const fn of_view_mut(self, view: &mut View) -> Option<&mut Grouping> {
        match self {
            Self::Outer => view.grouping.as_mut(),
            Self::Inner => view.sub_grouping.as_mut(),
        }
    }
}

/// How many digits a number can be shown with.
const DECIMALS: [Option<u8>; 6] = [None, Some(0), Some(1), Some(2), Some(3), Some(4)];

pub(super) enum Panel {
    Property {
        id: PropertyId,
        name: Entity<InputState>,
        /// The prefix of an ID, or the number that fills a bar.
        detail: Entity<InputState>,
        new_option: Entity<InputState>,
        _subscriptions: Vec<Subscription>,
    },
    /// One option of a select.
    Choice {
        property: PropertyId,
        id: OptionId,
        name: Entity<InputState>,
        _subscription: Subscription,
    },
    Rename {
        view: ViewId,
        name: Entity<InputState>,
        _subscription: Subscription,
    },
    Filter {
        index: usize,
        value: Entity<InputState>,
        /// For a relation.
        pages: Option<Entity<PagePicker>>,
        _subscriptions: Vec<Subscription>,
    },
    Advanced {
        form: Entity<FilterForm>,
        _changes: Subscription,
    },
    Colors(RuleForms),
    SubItems,
    Dependencies,
    Sorts,
    Group,
    Layout,
    Properties,
}

/// A property dragged in the list of all properties.
#[derive(Clone, Copy)]
struct DraggedProperty {
    database: PageId,
    property: PropertyId,
}

#[derive(Clone)]
pub(super) struct DraggedGroup {
    pub database: PageId,
    pub which: Which,
    pub key: GroupKey,
}

#[derive(Clone)]
struct DraggedChoice {
    property: PropertyId,
    choice: OptionId,
}

type Choose<T> = fn(&mut DatabaseView, T, &mut Window, &mut Context<DatabaseView>);

pub(crate) fn row() -> Div {
    h_flex().w_full().min_h(rems(1.9)).gap_2().justify_between()
}

pub(crate) fn title(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .px_1()
        .pb_1()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// A button that shows what is chosen, with a menu of the rest.
pub(crate) fn select<I, V, T, F>(
    id: I,
    now: &T,
    options: Vec<(SharedString, T)>,
    cx: &Context<V>,
    choose: F,
) -> impl IntoElement + use<I, V, T, F>
where
    I: Into<gpui::ElementId>,
    V: 'static,
    T: Clone + PartialEq + 'static,
    F: Fn(&mut V, T, &mut Window, &mut Context<V>) + 'static,
{
    let label = options
        .iter()
        .find(|(_, option)| option == now)
        .map_or_else(|| "Choose…".into(), |(label, _)| label.clone());
    let view = cx.weak_entity();
    let choose = Rc::new(choose);
    let now = now.clone();
    Button::new(id)
        .small()
        .child(div().max_w(rems(14.)).truncate().child(label))
        .dropdown_caret(true)
        .dropdown_menu(move |menu, _, _| {
            options
                .iter()
                .fold(menu, |menu, (label, option)| {
                    let (choose, option) = (choose.clone(), option.clone());
                    menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(option == now)
                            .on_click(super::act(&view, move |this, window, cx| {
                                choose(this, option.clone(), window, cx);
                            })),
                    )
                })
                .scrollable(true)
        })
}

fn number_styles() -> Vec<(SharedString, NumberStyle)> {
    let plain = [
        ("Number".into(), NumberStyle::Plain),
        ("Number with commas".into(), NumberStyle::Commas),
        ("Percent".into(), NumberStyle::Percent),
    ];
    let money = Currency::ALL.iter().map(|currency| {
        let label = format!("{} ({})", currency.label(), currency.symbol().trim());
        (label.into(), NumberStyle::Currency(*currency))
    });
    plain.into_iter().chain(money).collect()
}

pub(crate) fn colors() -> Vec<(SharedString, Color)> {
    Color::ALL
        .into_iter()
        .map(|color| (color_label(color).into(), color))
        .collect()
}

pub(crate) fn labels<T>(
    all: impl IntoIterator<Item = T>,
    label: fn(T) -> &'static str,
) -> Vec<(SharedString, T)>
where
    T: Copy,
{
    all.into_iter()
        .map(|one| (label(one).into(), one))
        .collect()
}

impl DatabaseView {
    pub(super) fn open_panel(
        &mut self,
        panel: Panel,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save(cx);
        // Escape closes the panel even before anything in it has the focus.
        self.focus.focus(window, cx);
        self.popup = Some(Popup::Panel { panel, place });
        cx.notify();
    }

    fn field(
        text: impl Into<SharedString>,
        hint: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let text = text.into();
        cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(hint)
                .default_value(text)
        })
    }

    /// Enter in a field saves it and closes the panel.
    fn close_on_enter(
        field: &Entity<InputState>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(field, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.close_popup(window, cx);
            }
        })
    }

    pub(super) fn open_property(
        &mut self,
        id: PropertyId,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(schema) = self.schema(cx) else {
            return;
        };
        let Some(property) = schema.property(id) else {
            return;
        };
        let full = property.kind.number_format().map(|format| format.full);
        let detail = match &property.kind {
            PropertyKind::UniqueId { prefix } => prefix.to_string(),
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
            | PropertyKind::Relation(_)
            | PropertyKind::Rollup(_)
            | PropertyKind::Formula(_)
            | PropertyKind::Button(_)
            | PropertyKind::Place => full.map_or_else(String::new, |full| full.to_string()),
        };
        let name = Self::field(property.name.clone(), "Name", window, cx);
        let detail = Self::field(detail, "", window, cx);
        let new_option = Self::field("", "Add an option", window, cx);
        let subscriptions = vec![
            Self::close_on_enter(&name, window, cx),
            Self::close_on_enter(&detail, window, cx),
            cx.subscribe_in(
                &new_option,
                window,
                move |this, field, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        let typed = field.read(cx).value().trim().to_owned();
                        this.add_option(id, &typed, cx);
                        field.update(cx, |field, cx| field.set_value("", window, cx));
                    }
                },
            ),
        ];
        let panel = Panel::Property {
            id,
            name: name.clone(),
            detail,
            new_option,
            _subscriptions: subscriptions,
        };
        self.open_panel(panel, place, window, cx);
        name.update(cx, |name, cx| {
            let all = 0..name.value().len();
            name.focus(window, cx);
            name.set_selections(vec![(all, false)], cx);
        });
    }

    fn open_choice(
        &mut self,
        property: PropertyId,
        id: OptionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = match &self.popup {
            Some(Popup::Panel { place, .. }) => *place,
            Some(Popup::Menu { .. } | Popup::Cell { .. }) | None => return,
        };
        let schema = self.schema(cx);
        let Some(choice) = schema
            .as_ref()
            .and_then(|schema| schema.property(property)?.kind.choice(id))
        else {
            return;
        };
        let name = Self::field(choice.name.clone(), "Name", window, cx);
        let subscription = cx.subscribe_in(&name, window, move |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.open_property(property, place, window, cx);
            }
        });
        let panel = Panel::Choice {
            property,
            id,
            name: name.clone(),
            _subscription: subscription,
        };
        self.open_panel(panel, place, window, cx);
        name.update(cx, |name, cx| name.focus(window, cx));
    }

    pub(super) fn open_rename(
        &mut self,
        view: ViewId,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let schema = self.schema(cx);
        let Some(shown) = schema.as_ref().and_then(|schema| schema.view(view)) else {
            return;
        };
        let name = Self::field(shown.name.clone(), "Name", window, cx);
        let panel = Panel::Rename {
            view,
            name: name.clone(),
            _subscription: Self::close_on_enter(&name, window, cx),
        };
        self.open_panel(panel, place, window, cx);
        name.update(cx, |name, cx| {
            let all = 0..name.value().len();
            name.focus(window, cx);
            name.set_selections(vec![(all, false)], cx);
        });
    }

    pub(super) fn open_filter(
        &mut self,
        index: usize,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let schema = self.schema(cx);
        let Some(filter) = schema
            .as_ref()
            .and_then(|schema| schema.view(self.view)?.filters.get(index))
        else {
            return;
        };
        let relation = schema
            .as_ref()
            .and_then(|schema| schema.property(filter.property))
            .and_then(|property| property.kind.relation()?.database);
        let pages = relation.map(|database| {
            let chosen = match &filter.value {
                FilterValue::Pages(pages) => pages.clone(),
                _ => Vec::new(),
            };
            let (library, from) = (self.library.clone(), PickFrom::Rows(database));
            cx.new(|cx| PagePicker::new(library, from, chosen, false, window, cx))
        });
        let value = Self::field(typed_text(&filter.value), "Type a value", window, cx);
        let mut subscriptions =
            vec![
                cx.subscribe_in(&value, window, |this, _, event, window, cx| match event {
                    InputEvent::Change => this.filter_typed(cx),
                    InputEvent::PressEnter { .. } => this.close_popup(window, cx),
                    InputEvent::Focus | InputEvent::Blur => {}
                }),
            ];
        subscriptions.extend(pages.as_ref().map(|pages| {
            cx.subscribe_in(
                pages,
                window,
                move |this, _, event, window, cx| match event {
                    PickEvent::Changed(pages) => {
                        let value = FilterValue::Pages(pages.clone());
                        this.change_filter(index, cx, |filter| filter.value = value);
                    }
                    PickEvent::Done => this.close_popup(window, cx),
                    PickEvent::Open(_) => {}
                },
            )
        }));
        let panel = Panel::Filter {
            index,
            value: value.clone(),
            pages: pages.clone(),
            _subscriptions: subscriptions,
        };
        self.open_panel(panel, place, window, cx);
        match pages {
            Some(pages) => pages.update(cx, |pages, cx| pages.focus(window, cx)),
            None => value.update(cx, |value, cx| value.focus(window, cx)),
        }
    }

    /// Saves the names that were typed in a panel.
    pub(super) fn save_panel(&self, cx: &mut Context<Self>) {
        let Some(Popup::Panel { panel, .. }) = &self.popup else {
            return;
        };
        match panel {
            Panel::Property {
                id, name, detail, ..
            } => {
                let id = *id;
                let name = name.read(cx).value().trim().to_owned();
                let detail = detail.read(cx).value().trim().to_owned();
                self.change_schema(cx, |schema| {
                    let is_new = schema.property(id).is_some_and(|one| *one.name != *name);
                    let name = schema.free_name(&name);
                    let Some(property) = schema.property_mut(id) else {
                        return;
                    };
                    if is_new && !name.trim().is_empty() {
                        property.name = name;
                    }
                    if let PropertyKind::UniqueId { prefix } = &mut property.kind {
                        *prefix = detail.into();
                    } else if let Some(format) = property.kind.number_format_mut()
                        && let Some(full) = parse_number(&detail).filter(|full| *full > 0.)
                    {
                        format.full = full;
                    }
                });
            }
            Panel::Choice {
                property, id, name, ..
            } => {
                let name = name.read(cx).value().trim().to_owned();
                if !name.is_empty() {
                    self.change_option(*property, *id, cx, |choice| choice.name = name.into());
                }
            }
            Panel::Rename { view, name, .. } => {
                let view = *view;
                let name = name.read(cx).value().trim().to_owned();
                self.change_schema(cx, |schema| {
                    if let Some(view) = schema.view_mut(view)
                        && !name.is_empty()
                    {
                        view.name = name.into();
                    }
                });
            }
            Panel::Filter { .. }
            | Panel::Advanced { .. }
            | Panel::Colors(_)
            | Panel::SubItems
            | Panel::Dependencies
            | Panel::Sorts
            | Panel::Group
            | Panel::Layout
            | Panel::Properties => {}
        }
    }

    pub(super) fn render_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some(Popup::Panel { panel, .. }) = &self.popup else {
            return None;
        };
        let schema = self.schema(cx)?;
        let view = schema.view(self.view)?;
        let content = match panel {
            Panel::Property {
                id,
                name,
                detail,
                new_option,
                ..
            } => {
                let property = schema.property(*id)?;
                self.property_panel(property, name, detail, new_option, cx)
            }
            Panel::Choice {
                property, id, name, ..
            } => {
                let property = schema.property(*property)?;
                self.choice_panel(property, property.kind.choice(*id)?, name, cx)
            }
            Panel::Rename { name, .. } => v_flex().child(Input::new(name).small()),
            Panel::Filter {
                index,
                value,
                pages,
                ..
            } => self.filter_panel(&schema, view, *index, value, pages.as_ref(), cx)?,
            Panel::Advanced { form, .. } => v_flex().child(form.clone()),
            Panel::Colors(forms) => self.colors_panel(&schema, view, forms, cx),
            Panel::SubItems => self.sub_items_panel(&schema, view, cx),
            Panel::Dependencies => self.dependencies_panel(&schema, cx),
            Panel::Sorts => self.sorts_panel(&schema, view, cx),
            Panel::Group => self.group_panel(&schema, view, cx),
            Panel::Layout => self.layout_panel(&schema, view, cx),
            Panel::Properties => self.properties_panel(&schema, view, cx),
        };
        let width = match panel {
            Panel::Advanced { .. } => 38.,
            Panel::Colors(_) => 28.,
            Panel::Property { .. }
            | Panel::Choice { .. }
            | Panel::Rename { .. }
            | Panel::Filter { .. }
            | Panel::SubItems
            | Panel::Dependencies
            | Panel::Sorts
            | Panel::Group
            | Panel::Layout
            | Panel::Properties => 18.,
        };
        let height = window.viewport_size().height * 0.7;
        Some(
            popup_box(cx)
                .id("panel")
                .debug_selector(|| "panel".into())
                .key_context("DatabasePanel")
                .on_action(
                    cx.listener(|this, _: &crate::actions::ClosePopup, window, cx| {
                        this.close_popup(window, cx);
                    }),
                )
                // The space around the panel closes it.
                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .w(rems(width))
                .max_h(height)
                .overflow_y_scroll()
                .p_2()
                .child(content)
                .into_any_element(),
        )
    }

    // One property

    pub(super) fn change_property(
        &self,
        id: PropertyId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Property),
    ) {
        self.change_schema(cx, |schema| {
            if let Some(property) = schema.property_mut(id) {
                change(property);
            }
        });
    }

    fn property_panel(
        &self,
        property: &Property,
        name: &Entity<InputState>,
        detail: &Entity<InputState>,
        new_option: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = property.id;
        let kind = property.kind.kind();
        let is_title = property.is_title();
        let types = labels(PropertyType::NEW, PropertyType::label);
        let mut panel = v_flex().gap_1().child(Input::new(name).small());
        if !is_title {
            panel = panel.child(row().child("Type").child(select(
                "type",
                &kind,
                types,
                cx,
                move |this: &mut Self, to, window, cx| {
                    this.save_panel(cx);
                    this.change_type(id, to, window, cx);
                },
            )));
        }
        panel = match &property.kind {
            PropertyKind::Number(format) => self.number_settings(panel, id, *format, detail, cx),
            PropertyKind::Select(choices)
            | PropertyKind::MultiSelect(choices)
            | PropertyKind::Status(choices) => {
                let is_status = kind == PropertyType::Status;
                panel
                    .child(title("Options", cx).pt_2())
                    .children(
                        choices
                            .iter()
                            .map(|choice| self.option_row(id, choice, is_status, cx)),
                    )
                    .child(Input::new(new_option).small())
            }
            PropertyKind::Date(format)
            | PropertyKind::CreatedTime(format)
            | PropertyKind::EditedTime(format) => self.date_settings(panel, id, *format, cx),
            PropertyKind::Relation(relation) => self.relation_settings(panel, id, relation, cx),
            PropertyKind::Rollup(rollup) => self.rollup_settings(panel, id, rollup, detail, cx),
            PropertyKind::Formula(formula) => self.formula_settings(panel, id, formula, detail, cx),
            PropertyKind::Button(button) => self.button_settings(panel, id, button, cx),
            PropertyKind::UniqueId { .. } => panel.child(
                row()
                    .child("Prefix")
                    .child(Input::new(detail).small().w(rems(8.))),
            ),
            PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::Place
            | PropertyKind::Files => panel,
        };
        if is_title {
            return panel;
        }
        panel
            .child(row().child("On the page").child(select(
                "on-page",
                &property.on_page,
                labels(OnPage::ALL, OnPage::label),
                cx,
                move |this: &mut Self, on_page, _, cx| {
                    this.change_property(id, cx, |property| property.on_page = on_page);
                },
            )))
            .child(
                Button::new("delete-property")
                    .ghost()
                    .small()
                    .icon(IconName::Trash)
                    .label("Delete property")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_popup(window, cx);
                        this.delete_property(id, cx);
                    })),
            )
    }

    pub(super) fn date_settings(
        &self,
        panel: Div,
        id: PropertyId,
        format: DateFormat,
        cx: &Context<Self>,
    ) -> Div {
        panel.child(row().child("Date format").child(select(
            "date-format",
            &format,
            labels(DateFormat::ALL, DateFormat::label),
            cx,
            move |this: &mut Self, format, _, cx| {
                this.change_property(id, cx, |property| {
                    property.kind.set_date_format(format);
                });
            },
        )))
    }

    fn change_format(
        &self,
        id: PropertyId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut NumberFormat),
    ) {
        self.change_property(id, cx, |property| {
            if let Some(format) = property.kind.number_format_mut() {
                change(format);
            }
        });
    }

    pub(super) fn number_settings(
        &self,
        panel: Div,
        id: PropertyId,
        format: NumberFormat,
        full: &Entity<InputState>,
        cx: &Context<Self>,
    ) -> Div {
        let decimals = DECIMALS
            .into_iter()
            .map(|decimals| {
                let label = decimals.map_or_else(|| "Default".into(), |count| count.to_string());
                (label.into(), decimals)
            })
            .collect();
        let panel = panel
            .child(row().child("Number format").child(select(
                "number-style",
                &format.style,
                number_styles(),
                cx,
                move |this: &mut Self, style, _, cx| {
                    this.change_format(id, cx, |format| {
                        // A whole bar is 100, or 100%.
                        let was = format.style == NumberStyle::Percent;
                        let is = style == NumberStyle::Percent;
                        if is && !was && format.full > 1. {
                            format.full = 1.;
                        } else if was && !is && format.full <= 1. {
                            format.full = 100.;
                        }
                        format.style = style;
                    });
                },
            )))
            .child(row().child("Decimal places").child(select(
                "decimals",
                &format.decimals,
                decimals,
                cx,
                move |this: &mut Self, decimals, _, cx| {
                    this.change_format(id, cx, |format| format.decimals = decimals);
                },
            )))
            .child(row().child("Show as").child(select(
                "number-show",
                &format.show,
                labels(NumberShow::ALL, NumberShow::label),
                cx,
                move |this: &mut Self, show, _, cx| {
                    this.change_format(id, cx, |format| format.show = show);
                },
            )));
        match format.show {
            NumberShow::Number => panel,
            NumberShow::Bar | NumberShow::Ring => panel
                .child(row().child("Colour").child(select(
                    "number-color",
                    &format.color,
                    colors(),
                    cx,
                    move |this: &mut Self, color, _, cx| {
                        this.change_format(id, cx, |format| format.color = color);
                    },
                )))
                .child(
                    row()
                        .child(if format.style == NumberStyle::Percent {
                            "Full at (1 is 100%)"
                        } else {
                            "Full at"
                        })
                        .child(Input::new(full).small().w(rems(6.))),
                ),
        }
    }

    // Options

    fn add_option(&self, property: PropertyId, name: &str, cx: &mut Context<Self>) {
        self.change_property(property, cx, |property| {
            if name.is_empty() || property.kind.choice_named(name).is_some() {
                return;
            }
            let choice = new_choice(name, property.kind.choices(), StatusGroup::ToDo);
            if let Some(choices) = property.kind.choices_mut() {
                choices.push(choice);
            }
        });
    }

    fn change_option(
        &self,
        property: PropertyId,
        id: OptionId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Choice),
    ) {
        self.change_property(property, cx, |property| {
            let choices = property.kind.choices_mut();
            if let Some(choice) =
                choices.and_then(|choices| choices.iter_mut().find(|choice| choice.id == id))
            {
                change(choice);
            }
        });
    }

    fn option_row(
        &self,
        property: PropertyId,
        choice: &Choice,
        is_status: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = choice.id;
        let theme = cx.theme();
        let (hover, muted) = (theme.accent, theme.muted_foreground);
        let label = SharedString::from(choice.name.clone());
        h_flex()
            .id(SharedString::from(format!("choice-{id}")))
            .px_1()
            .py_0p5()
            .gap_1p5()
            .rounded(theme.radius)
            .cursor_pointer()
            .hover(move |row| row.bg(hover))
            .child(symbol("grip-vertical", 0.8, muted))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .child(choice_tag(choice, is_status, cx)),
            )
            .when(is_status, |row| {
                row.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(choice.group.label()),
                )
            })
            .child(symbol("chevron-right", 0.8, muted))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_choice(property, id, window, cx);
            }))
            .on_drag(
                DraggedChoice {
                    property,
                    choice: id,
                },
                move |_, _, _, cx| DragLabel::new(label.clone(), cx),
            )
            .drag_over::<DraggedChoice>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(move |this, dragged: &DraggedChoice, _, cx| {
                if dragged.property != property {
                    return;
                }
                this.change_property(property, cx, |property| {
                    let Some(choices) = property.kind.choices_mut() else {
                        return;
                    };
                    let place = |id| choices.iter().position(|choice| choice.id == id);
                    if let (Some(from), Some(to)) = (place(dragged.choice), place(id)) {
                        let choice = choices.remove(from);
                        choices.insert(to, choice);
                    }
                });
            }))
    }

    fn choice_panel(
        &self,
        property: &Property,
        choice: &Choice,
        name: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let (property, id) = (property.id, choice.id);
        let is_status = self
            .schema(cx)
            .and_then(|schema| Some(schema.property(property)?.kind.kind()))
            == Some(PropertyType::Status);
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("back")
                            .ghost()
                            .xsmall()
                            .icon(IconName::ArrowLeft)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(Popup::Panel { place, .. }) = &this.popup {
                                    let place = *place;
                                    this.open_property(property, place, window, cx);
                                }
                            })),
                    )
                    .child(Input::new(name).small()),
            )
            .child(row().child("Colour").child(select(
                "option-color",
                &choice.color,
                colors(),
                cx,
                move |this: &mut Self, color, _, cx| {
                    this.change_option(property, id, cx, |choice| choice.color = color);
                },
            )))
            .when(is_status, |panel| {
                panel.child(row().child("Group").child(select(
                    "option-group",
                    &choice.group,
                    labels(StatusGroup::ALL, StatusGroup::label),
                    cx,
                    move |this: &mut Self, group, _, cx| {
                        this.change_option(property, id, cx, |choice| choice.group = group);
                    },
                )))
            })
            .child(
                Button::new("delete-option")
                    .ghost()
                    .small()
                    .icon(IconName::Trash)
                    .label("Delete option")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let place = match &this.popup {
                            Some(Popup::Panel { place, .. }) => *place,
                            Some(Popup::Menu { .. } | Popup::Cell { .. }) | None => return,
                        };
                        this.change_schema(cx, |schema| schema.delete_choice(property, id));
                        this.open_property(property, place, window, cx);
                    })),
            )
    }

    // Filters

    fn change_filter(
        &self,
        index: usize,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut tars_data::Filter),
    ) {
        self.change_view(cx, |view| {
            if let Some(filter) = view.filters.get_mut(index) {
                change(filter);
            }
        });
    }

    fn filter_typed(&self, cx: &mut Context<Self>) {
        let Some(Popup::Panel {
            panel: Panel::Filter { index, value, .. },
            ..
        }) = &self.popup
        else {
            return;
        };
        let index = *index;
        let typed = value.read(cx).value().trim().to_owned();
        let schema = self.schema(cx);
        let Some(kind) = schema.as_ref().and_then(|schema| {
            let filter = schema.view(self.view)?.filters.get(index)?;
            Some(schema.property(filter.property)?.kind.acts_as())
        }) else {
            return;
        };
        let Some(value) = read_typed(&typed, kind) else {
            return;
        };
        self.change_filter(index, cx, |filter| filter.value = value);
    }

    fn filter_panel(
        &self,
        schema: &Schema,
        view: &View,
        index: usize,
        value: &Entity<InputState>,
        pages: Option<&Entity<PagePicker>>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let filter = view.filters.get(index)?;
        let property = schema.property(filter.property)?;
        let kind = property.kind.acts_as();
        let operators = Operator::for_type(kind)
            .iter()
            .map(|operator| (operator.label(kind).into(), *operator))
            .collect();
        let muted = cx.theme().muted_foreground;
        let head = row()
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .text_color(muted)
                    .child(symbol(type_icon(kind), 0.85, muted))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(property.name.clone())),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .child(select(
                        "operator",
                        &filter.operator,
                        operators,
                        cx,
                        move |this: &mut Self, operator, _, cx| {
                            this.change_filter(index, cx, |filter| filter.set_operator(operator));
                        },
                    ))
                    .child(
                        Button::new("delete-filter")
                            .ghost()
                            .small()
                            .icon(IconName::Trash)
                            .tooltip("Remove this filter")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_popup(window, cx);
                                this.change_view(cx, |view| {
                                    if index < view.filters.len() {
                                        view.filters.remove(index);
                                    }
                                });
                            })),
                    ),
            );
        let panel = v_flex().gap_1().child(head);
        if !filter.operator.needs_value() {
            return Some(panel);
        }
        let choose: Choose<FilterValue> = |this, value, _, cx| {
            if let Some(Popup::Panel {
                panel: Panel::Filter { index, .. },
                ..
            }) = &this.popup
            {
                this.change_filter(*index, cx, |filter| filter.value = value);
            }
        };
        let panel = match kind {
            PropertyType::Checkbox => {
                let options = vec![
                    ("Checked".into(), FilterValue::Checked(true)),
                    ("Unchecked".into(), FilterValue::Checked(false)),
                ];
                panel.child(select("checked", &filter.value, options, cx, choose))
            }
            PropertyType::Select | PropertyType::MultiSelect | PropertyType::Status => {
                let is_status = kind == PropertyType::Status;
                let chosen = match &filter.value {
                    FilterValue::Choices(ids) => ids.clone(),
                    _ => Vec::new(),
                };
                let choices = property.kind.choices().iter();
                let rows = choices.map(|choice| {
                    let is_on = chosen.contains(&choice.id);
                    self.filter_option(index, choice, is_status, is_on, cx)
                });
                let rows: Vec<_> = rows.collect();
                panel.children(rows)
            }
            _ if kind.is_date() && filter.operator == Operator::Within => {
                panel.child(select("period", &filter.value, periods(), cx, choose))
            }
            _ if kind.is_date() => panel
                .child(Input::new(value).small())
                .child(title("Or a day that moves along with today", cx).pt_1())
                .child(select("day", &filter.value, days(), cx, choose)),
            PropertyType::Title
            | PropertyType::Text
            | PropertyType::Number
            | PropertyType::Date
            | PropertyType::Url
            | PropertyType::Email
            | PropertyType::Phone
            | PropertyType::Place
            | PropertyType::Files
            | PropertyType::CreatedTime
            | PropertyType::EditedTime
            | PropertyType::UniqueId
            | PropertyType::Rollup
            | PropertyType::Formula
            | PropertyType::Button => panel.child(Input::new(value).small()),
            PropertyType::Relation => panel.children(pages.cloned()),
        };
        Some(panel)
    }

    fn filter_option(
        &self,
        index: usize,
        choice: &Choice,
        is_status: bool,
        is_on: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hover = cx.theme().accent;
        let id = choice.id;
        h_flex()
            .id(SharedString::from(format!("filter-choice-{id}")))
            .debug_selector(|| format!("filter-choice-{}", choice.name))
            .px_1()
            .py_1()
            .gap_2()
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .hover(move |row| row.bg(hover))
            .child(super::cell::checkbox(is_on, cx))
            .child(choice_tag(choice, is_status, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change_filter(index, cx, |filter| {
                    let mut ids = match &filter.value {
                        FilterValue::Choices(ids) => ids.clone(),
                        _ => Vec::new(),
                    };
                    match ids.iter().position(|other| *other == id) {
                        Some(index) => _ = ids.remove(index),
                        None => ids.push(id),
                    }
                    filter.value = FilterValue::Choices(ids);
                });
            }))
    }

    // Sorts

    fn sorts_panel(&self, schema: &Schema, view: &View, cx: &mut Context<Self>) -> Div {
        let count = view.sorts.len();
        let rows: Vec<_> = view
            .sorts
            .iter()
            .enumerate()
            .filter_map(|(index, sort)| {
                let used = |id| view.sorts.iter().any(|other| other.property == id);
                let options = schema
                    .live()
                    .filter(|property| property.id == sort.property || !used(property.id))
                    .map(|property| (SharedString::from(property.name.clone()), property.id))
                    .collect();
                schema.property(sort.property)?;
                let directions = vec![("Ascending".into(), false), ("Descending".into(), true)];
                Some(
                    h_flex()
                        .gap_1()
                        .child(select(
                            ("sort-property", index),
                            &sort.property,
                            options,
                            cx,
                            move |this: &mut Self, property, _, cx| {
                                this.change_view(cx, |view| view.sorts[index].property = property);
                            },
                        ))
                        .child(select(
                            ("sort-direction", index),
                            &sort.descending,
                            directions,
                            cx,
                            move |this: &mut Self, descending, _, cx| {
                                this.change_view(cx, |view| {
                                    view.sorts[index].descending = descending;
                                });
                            },
                        ))
                        .child(div().flex_1())
                        .when(index > 0, |row| {
                            row.child(
                                Button::new(("sort-up", index))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::ArrowUp)
                                    .tooltip("Sort by this first")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.change_view(cx, |view| {
                                            view.sorts.swap(index - 1, index);
                                        });
                                    })),
                            )
                        })
                        .child(
                            Button::new(("sort-delete", index))
                                .ghost()
                                .xsmall()
                                .icon(IconName::X)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.change_view(cx, |view| {
                                        view.sorts.remove(index);
                                    });
                                    if count == 1 {
                                        this.close_popup(window, cx);
                                    }
                                })),
                        ),
                )
            })
            .collect();
        v_flex().gap_1().children(rows).child(
            h_flex()
                .gap_1()
                .child(
                    Button::new("add-sort")
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .label("Add sort")
                        .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                            this.new_sort_menu(event.position(), window, cx);
                        })),
                )
                .child(
                    Button::new("delete-sorts")
                        .ghost()
                        .small()
                        .icon(IconName::Trash)
                        .label("Delete sort")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.change_view(cx, |view| view.sorts.clear());
                            this.close_popup(window, cx);
                        })),
                ),
        )
    }

    // Groups

    fn change_grouping(
        &self,
        which: Which,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Grouping),
    ) {
        self.change_view(cx, |view| {
            if let Some(grouping) = which.of_view_mut(view) {
                change(grouping);
            }
        });
    }

    /// The groups that are shown, in their order.
    fn shown_keys(&self, which: Which) -> Vec<GroupKey> {
        let groups = match which {
            Which::Outer => Some(&self.shown.groups),
            // They are the same in every group around them.
            Which::Inner => self.shown.groups.first().map(|group| &group.inner),
        };
        let groups = groups.into_iter().flatten();
        groups.filter_map(|group| group.key.clone()).collect()
    }

    /// Puts a group where another one is.
    pub(super) fn move_group(
        &self,
        which: Which,
        from: &GroupKey,
        to: &GroupKey,
        cx: &mut Context<Self>,
    ) {
        let mut order = self.shown_keys(which);
        let place = |key| order.iter().position(|other| other == key);
        if let (Some(from), Some(to)) = (place(from), place(to)) {
            let key = order.remove(from);
            order.insert(to, key);
            self.change_grouping(which, cx, |grouping| grouping.order = order);
        }
    }

    fn group_panel(&self, schema: &Schema, view: &View, cx: &mut Context<Self>) -> Div {
        let panel = self.grouping_settings(Which::Outer, schema, view, cx);
        // Only these layouts have a place for more groups.
        let has_inner = match view.layout {
            Layout::Table | Layout::Board | Layout::List | Layout::Gallery => {
                view.grouping.is_some()
            }
            Layout::Timeline | Layout::Calendar | Layout::Chart | Layout::Form => false,
        };
        panel.when(has_inner, |panel| {
            panel.child(
                self.grouping_settings(Which::Inner, schema, view, cx)
                    .mt_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().border),
            )
        })
    }

    fn grouping_settings(
        &self,
        which: Which,
        schema: &Schema,
        view: &View,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = |name: &'static str| {
            let inner = match which {
                Which::Outer => "",
                Which::Inner => "sub-",
            };
            SharedString::from(format!("{inner}{name}"))
        };
        let grouping = which.of_view(view);
        let other = match which {
            Which::Outer => view.sub_grouping.as_ref(),
            Which::Inner => view.grouping.as_ref(),
        };
        let now = grouping.map(|grouping| grouping.property);
        let other = other.map(|grouping| grouping.property);
        let mut options: Vec<(SharedString, _)> = schema
            .live()
            .filter(|property| !GroupUnit::for_type(property.kind.acts_as()).is_empty())
            .filter(|property| which == Which::Outer || other != Some(property.id))
            .map(|property| (property.name.clone().into(), Some(property.id)))
            .collect();
        if view.layout != Layout::Board || which == Which::Inner {
            options.insert(0, ("None".into(), None));
        }
        let label = match which {
            Which::Outer => "Group by",
            Which::Inner => "Sub-group by",
        };
        let panel = v_flex().gap_1().child(row().child(label).child(select(
            id("group-by"),
            &now,
            options,
            cx,
            move |this: &mut Self, property, _, cx| this.group_by(which, property, cx),
        )));
        let Some((grouping, property)) =
            grouping.and_then(|grouping| Some((grouping, schema.property(grouping.property)?)))
        else {
            return panel;
        };
        let kind = property.kind.acts_as();
        let units = GroupUnit::for_type(kind);
        let mut beside: Vec<(SharedString, Option<(PropertyId, Total)>)> =
            vec![("Number of rows".into(), None)];
        for number in schema
            .live()
            .filter(|property| property.kind.acts_as() == PropertyType::Number)
        {
            for total in [Total::Sum, Total::Average] {
                let label = format!("{} of {}", total.label(), number.name);
                beside.push((label.into(), Some((number.id, total))));
            }
        }
        let shown = self.shown_keys(which);
        let mut groups: Vec<_> = shown
            .iter()
            .map(|key| self.group_row(which, key.clone(), true, cx))
            .collect();
        let hidden: Vec<_> = match which {
            Which::Outer => self.shown.hidden.iter().map(|(key, _)| key).collect(),
            Which::Inner => grouping.hidden.iter().collect(),
        };
        groups.extend(
            hidden
                .into_iter()
                .map(|key| self.group_row(which, key.clone(), false, cx)),
        );
        panel
            .when(units.len() > 1, |panel| {
                let units = units
                    .iter()
                    .map(|unit| (unit.label(kind).into(), *unit))
                    .collect();
                panel.child(row().child("By").child(select(
                    id("group-unit"),
                    &grouping.unit,
                    units,
                    cx,
                    move |this: &mut Self, unit, _, cx| {
                        this.change_grouping(which, cx, |grouping| {
                            // These belong to groups that are gone now.
                            grouping.unit = unit;
                            grouping.order.clear();
                            grouping.hidden.clear();
                            grouping.closed.clear();
                        });
                    },
                )))
            })
            .child(row().child("Order").child(select(
                id("group-order"),
                &grouping.descending,
                vec![("Ascending".into(), false), ("Descending".into(), true)],
                cx,
                move |this: &mut Self, descending, _, cx| {
                    this.change_grouping(which, cx, |grouping| {
                        grouping.descending = descending;
                        grouping.order.clear();
                    });
                },
            )))
            .child(row().child("Beside the name").child(select(
                id("group-total"),
                &grouping.total,
                beside,
                cx,
                move |this: &mut Self, total, _, cx| {
                    this.change_grouping(which, cx, |grouping| grouping.total = total);
                },
            )))
            .child(
                row().child("Hide empty groups").child(
                    Switch::new(id("hide-empty"))
                        .small()
                        .checked(grouping.hide_empty)
                        .on_click(cx.listener(move |this, is_on: &bool, _, cx| {
                            let is_on = *is_on;
                            this.change_grouping(which, cx, |grouping| grouping.hide_empty = is_on);
                        })),
                ),
            )
            .child(title("Groups", cx).pt_2())
            .children(groups)
    }

    fn group_row(
        &self,
        which: Which,
        key: GroupKey,
        is_shown: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = self.key_label(which, &key, cx);
        let muted = cx.theme().muted_foreground;
        let id = SharedString::from(format!("group-{which:?}-{key:?}"));
        let dragged = DraggedGroup {
            database: self.page,
            which,
            key: key.clone(),
        };
        let toggled = key.clone();
        h_flex()
            .id(id)
            .px_1()
            .py_0p5()
            .gap_1p5()
            .when(!is_shown, |row| row.opacity(0.6))
            .child(symbol("grip-vertical", 0.8, muted))
            .child(div().flex_1().min_w_0().children(label))
            .child(
                Button::new("toggle-group")
                    .ghost()
                    .xsmall()
                    .icon(if is_shown {
                        IconName::Eye
                    } else {
                        IconName::EyeOff
                    })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.toggle_group(which, &toggled, cx)),
                    ),
            )
            .when(is_shown, |row| {
                row.on_drag(dragged, |_, _, _, cx| DragLabel::new("Group".into(), cx))
                    .drag_over::<DraggedGroup>(|style, _, _, cx| style.bg(cx.theme().drop_target))
                    .on_drop(cx.listener(move |this, dragged: &DraggedGroup, _, cx| {
                        if dragged.database == this.page && dragged.which == which {
                            this.move_group(which, &dragged.key, &key, cx);
                        }
                    }))
            })
            .into_any_element()
    }

    // Layout

    fn layout_panel(&self, schema: &Schema, view: &View, cx: &mut Context<Self>) -> Div {
        let layouts = Layout::ALL.into_iter().map(|layout| {
            Button::new(SharedString::from(layout.label()))
                .ghost()
                .small()
                .selected(view.layout == layout)
                .icon(super::menus::icon(layout_icon(layout)))
                .label(layout.label())
                .on_click(cx.listener(move |this, _, _, cx| {
                    let view = this.view;
                    this.change_schema(cx, |schema| schema.set_layout(view, layout));
                }))
        });
        let layouts: Vec<_> = layouts.collect();
        let mut panel = v_flex()
            .gap_1()
            .child(h_flex().flex_wrap().gap_1().children(layouts));
        if matches!(view.layout, Layout::Board | Layout::Gallery) {
            let mut previews = vec![
                ("None".into(), CardPreview::None),
                ("Page cover".into(), CardPreview::Cover),
                ("Page content".into(), CardPreview::Content),
            ];
            let files = schema
                .live()
                .filter(|property| property.kind.kind() == PropertyType::Files);
            previews.extend(files.map(|property| {
                (
                    SharedString::from(property.name.clone()),
                    CardPreview::Files(property.id),
                )
            }));
            panel = panel
                .child(row().child("Card preview").child(select(
                    "card-preview",
                    &view.cards.preview,
                    previews,
                    cx,
                    |this: &mut Self, preview, _, cx| {
                        this.change_view(cx, |view| view.cards.preview = preview);
                    },
                )))
                .child(row().child("Card size").child(select(
                    "card-size",
                    &view.cards.size,
                    labels(CardSize::ALL, CardSize::label),
                    cx,
                    |this: &mut Self, size, _, cx| {
                        this.change_view(cx, |view| view.cards.size = size)
                    },
                )))
                .child(
                    row().child("Fit image").child(
                        Switch::new("fit")
                            .small()
                            .checked(view.cards.fit)
                            .on_click(cx.listener(|this, is_on: &bool, _, cx| {
                                let is_on = *is_on;
                                this.change_view(cx, |view| view.cards.fit = is_on);
                            })),
                    ),
                );
        }
        panel = self.date_layout_settings(panel, schema, view, cx);
        if view.layout == Layout::Chart {
            // A chart has no pages to open.
            return self.chart_settings(panel, schema, view, cx);
        }
        if view.layout == Layout::Form {
            return panel;
        }
        if view.layout == Layout::Board {
            panel = panel.child(
                row().child("Colour columns").child(
                    Switch::new("color-columns")
                        .small()
                        .checked(view.cards.color_columns)
                        .on_click(cx.listener(|this, is_on: &bool, _, cx| {
                            let is_on = *is_on;
                            this.change_view(cx, |view| view.cards.color_columns = is_on);
                        })),
                ),
            );
        }
        if view.layout == Layout::Table {
            let columns = schema.columns(view);
            let is_wrapped = columns.iter().all(|(column, _)| column.wrap);
            panel = panel.child(
                row().child("Wrap all columns").child(
                    Switch::new("wrap-all")
                        .small()
                        .checked(is_wrapped)
                        .on_click(cx.listener(|this, is_on: &bool, _, cx| {
                            let (is_on, view) = (*is_on, this.view);
                            this.change_schema(cx, |schema| {
                                let ids: Vec<_> = schema.live().map(|one| one.id).collect();
                                for id in ids {
                                    schema.change_column(view, id, |column| column.wrap = is_on);
                                }
                            });
                        })),
                ),
            );
        }
        panel.child(row().child("Open pages in").child(select(
            "open-in",
            &view.open_in,
            labels(OpenIn::ALL, OpenIn::label),
            cx,
            |this: &mut Self, how, _, cx| this.change_view(cx, |view| view.open_in = how),
        )))
    }

    // All properties

    fn properties_panel(&self, schema: &Schema, view: &View, cx: &mut Context<Self>) -> Div {
        let can_edit = self.access(cx).properties;
        let rows: Vec<_> = schema
            .columns(view)
            .into_iter()
            .map(|(column, property)| self.property_row(property, column.visible, view, cx))
            .collect();
        let muted = cx.theme().muted_foreground;
        let deleted: Vec<_> = schema
            .deleted()
            .map(|property| {
                let id = property.id;
                h_flex()
                    .px_1()
                    .gap_1p5()
                    .text_color(muted)
                    .child(symbol(type_icon(property.kind.kind()), 0.85, muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(property.name.clone())),
                    )
                    .child(
                        Button::new(SharedString::from(format!("restore-{id}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Undo2)
                            .label("Restore")
                            .disabled(!can_edit)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let page = this.page;
                                this.library.update(cx, |library, cx| {
                                    library.restore_property(page, id, cx);
                                });
                            })),
                    )
            })
            .collect();
        v_flex()
            .gap_0p5()
            .child(title("Properties in this view", cx))
            .children(rows)
            .when(can_edit, |panel| {
                panel.child(
                    Button::new("new-property")
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .label("New property")
                        .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                            this.new_property_menu(None, event.position(), window, cx);
                        })),
                )
            })
            .when(!deleted.is_empty(), |panel| {
                panel
                    .child(title("Deleted properties", cx).pt_2())
                    .children(deleted)
            })
    }

    fn property_row(
        &self,
        property: &Property,
        is_visible: bool,
        view: &View,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = property.id;
        let theme = cx.theme();
        let (hover, muted) = (theme.accent, theme.muted_foreground);
        let name = SharedString::from(property.name.clone());
        let label = name.clone();
        let database = self.page;
        let can_hide = !property.is_title() || view.layout == Layout::Gallery;
        h_flex()
            .id(SharedString::from(format!("property-{id}")))
            .px_1()
            .py_0p5()
            .gap_1p5()
            .rounded(theme.radius)
            .cursor_pointer()
            .hover(move |row| row.bg(hover))
            .child(symbol("grip-vertical", 0.8, muted))
            .child(symbol(type_icon(property.kind.kind()), 0.85, muted))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when(can_hide, |row| {
                row.child(
                    Button::new("toggle")
                        .ghost()
                        .xsmall()
                        .icon(if is_visible {
                            IconName::Eye
                        } else {
                            IconName::EyeOff
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_property(id, cx);
                        })),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(Popup::Panel { place, .. }) = &this.popup
                    && this.access(cx).properties
                {
                    let place = *place;
                    this.open_property(id, place, window, cx);
                }
            }))
            .on_drag(
                DraggedProperty {
                    database,
                    property: id,
                },
                move |_, _, _, cx| DragLabel::new(label.clone(), cx),
            )
            .drag_over::<DraggedProperty>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(move |this, dragged: &DraggedProperty, _, cx| {
                if dragged.database == this.page && !matches!(this.place, Place::Row(_)) {
                    let view = this.view;
                    this.change_schema(cx, |schema| {
                        schema.move_column(view, dragged.property, id);
                    });
                }
            }))
            .into_any_element()
    }
}
