//! The box that changes the value of one cell.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, ExternalPaths, PathPromptOptions, SharedString,
    Stateful, Subscription, Task, Window, div, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    calendar::{Calendar, CalendarEvent, CalendarState, Date as Picked},
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{DropdownMenu as _, PopupMenuItem},
    switch::Switch,
    v_flex,
};
use tars_core::{Color, OptionId, PageId, PropertyId, Remind, is_safe_link, normalize_link};
use tars_data::{
    CellFile, Choice, DateValue, Edit, Moment, Property, PropertyType, StatusGroup, Value,
    new_choice, parse_moment,
};
use tars_editor::NewFile;

use super::cell::{choice_tag, color_label, popup_box};
use crate::{
    actions::{self, CellClose, CellDown, CellNextField, CellPreviousField, CellUp},
    date_box::remind_button,
    dates,
    icons::symbol,
    library::{Library, databases::clock, files},
    page_picker::{PagePicker, PickEvent, PickFrom},
    theme,
};

/// Where the selection goes when a cell is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum After {
    Stay,
    Down,
    Next,
    Previous,
}

pub(crate) enum CellEvent {
    Closed(After),
    /// The new value, if it isn't the one of a row.
    Changed(Option<Value>),
    /// A page that a relation leads to.
    Open(PageId),
}

enum Body {
    /// A title, number, address and so on.
    Line(Entity<InputState>),
    Text(Entity<TextareaState>),
    Choices {
        search: Entity<InputState>,
        highlighted: usize,
    },
    Date {
        start: Entity<InputState>,
        end: Entity<InputState>,
        calendar: Entity<CalendarState>,
        has_end: bool,
        remind: Option<Remind>,
    },
    Files {
        address: Entity<InputState>,
        adding: Option<Task<()>>,
        problem: Option<SharedString>,
    },
    Pages(Entity<PagePicker>),
}

/// What is being changed.
enum Target {
    Cell(PageId),
    /// Something else that takes the same values, such as an answer in a form.
    Held(Option<Value>),
}

pub(crate) struct CellEditor {
    library: Entity<Library>,
    database: PageId,
    target: Target,
    property: PropertyId,
    body: Body,
    is_done: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CellEvent> for CellEditor {}

/// An option in the list, or a new one with this name.
enum Offered {
    Choice(Choice),
    New(String),
}

impl CellEditor {
    /// `None` if the property fills itself in, or its value is just toggled.
    pub(crate) fn open(
        library: Entity<Library>,
        database: PageId,
        row: PageId,
        property: &Property,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Option<Entity<Self>> {
        let kind = property.kind.kind();
        if kind.is_automatic() || kind == PropertyType::Checkbox {
            return None;
        }
        let property = property.clone();
        let target = Target::Cell(row);
        Some(cx.new(|cx| Self::new(library, database, target, &property, window, cx)))
    }

    /// Edits a value that is in no row. It is sent back with every change.
    pub(crate) fn hold(
        library: Entity<Library>,
        database: PageId,
        property: &Property,
        value: Option<Value>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Option<Entity<Self>> {
        let kind = property.kind.kind();
        if kind.is_automatic() || kind == PropertyType::Checkbox {
            return None;
        }
        let property = property.clone();
        let target = Target::Held(value);
        Some(cx.new(|cx| Self::new(library, database, target, &property, window, cx)))
    }

    fn value_of(library: &Library, target: &Target, property: &Property) -> Option<Value> {
        match target {
            Target::Cell(row) => {
                let row = library.row(*row)?;
                if property.kind.relation().is_some() {
                    return row.values.cells.get(&property.id).cloned();
                }
                Some(row.cell(property, &clock().zone)?.into_owned())
            }
            Target::Held(value) => value.clone(),
        }
    }

    fn new(
        library: Entity<Library>,
        database: PageId,
        target: Target,
        property: &Property,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let value = Self::value_of(library.read(cx), &target, property);
        let today = dates::today();
        let mut subscriptions = Vec::new();
        let line =
            |text: String, hint: &'static str, window: &mut Window, cx: &mut Context<Self>| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(hint)
                        .default_value(text)
                })
            };
        let body = match property.kind.kind() {
            PropertyType::Text => {
                let text = value.as_ref().map(|value| property.text(value, today));
                let state = cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(1, 12)
                        .submit_on_enter(true)
                        .default_value(text.unwrap_or_default())
                });
                state.update(cx, |state, cx| {
                    state.focus(window, cx);
                    let end = state.value().len();
                    state.set_selections(vec![(end..end, false)], cx);
                });
                subscriptions.push(cx.subscribe_in(&state, window, |this, _, event, _, cx| {
                    if let InputEvent::PressEnter { shift: false, .. } = event {
                        this.finish(After::Down, cx);
                    }
                }));
                Body::Text(state)
            }
            PropertyType::Title
            | PropertyType::Number
            | PropertyType::Url
            | PropertyType::Email
            | PropertyType::Phone
            | PropertyType::Place => {
                let text = match &value {
                    // Without its format, so that it can be typed over.
                    Some(Value::Number(number)) => plain_number(property, *number),
                    Some(value) => property.text(value, today),
                    None => String::new(),
                };
                let state = line(text, "Empty", window, cx);
                state.update(cx, |state, cx| {
                    let all = 0..state.value().len();
                    state.focus(window, cx);
                    state.set_selections(vec![(all, false)], cx);
                });
                subscriptions.push(cx.subscribe_in(&state, window, |this, _, event, _, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.finish(After::Down, cx);
                    }
                }));
                Body::Line(state)
            }
            PropertyType::Select | PropertyType::MultiSelect | PropertyType::Status => {
                let search = line(String::new(), "Search for an option", window, cx);
                search.update(cx, |search, cx| search.focus(window, cx));
                subscriptions.push(cx.subscribe_in(&search, window, Self::search_event));
                Body::Choices {
                    search,
                    highlighted: 0,
                }
            }
            PropertyType::Date => {
                let date = match value {
                    Some(Value::Date(date)) => Some(date),
                    _ => None,
                };
                let start = line(moment_text(date.map(|date| date.start)), "Date", window, cx);
                let end = line(
                    moment_text(date.and_then(|date| date.end)),
                    "End date",
                    window,
                    cx,
                );
                let calendar = cx.new(|cx| CalendarState::new(window, cx));
                calendar.update(cx, |calendar, cx| {
                    calendar.set_date(
                        picked(date, date.is_some_and(|date| date.end.is_some())),
                        window,
                        cx,
                    );
                });
                start.update(cx, |start, cx| start.focus(window, cx));
                for field in [&start, &end] {
                    subscriptions.push(cx.subscribe_in(field, window, Self::date_event));
                }
                subscriptions.push(cx.subscribe_in(
                    &calendar,
                    window,
                    |this, _, CalendarEvent::Selected(picked), window, cx| {
                        this.pick_date(picked, window, cx);
                    },
                ));
                Body::Date {
                    start,
                    end,
                    calendar,
                    has_end: date.is_some_and(|date| date.end.is_some()),
                    remind: date.and_then(|date| date.remind),
                }
            }
            PropertyType::Relation => {
                let chosen = match value {
                    Some(Value::Pages(pages)) => pages,
                    _ => Vec::new(),
                };
                let relation = property.kind.relation();
                let only_one = relation.is_some_and(|relation| relation.one);
                let from = relation.and_then(|relation| relation.database);
                let from = PickFrom::Rows(from.unwrap_or(database));
                let itself = match target {
                    Target::Cell(row) => Some(row),
                    Target::Held(_) => None,
                };
                let picker = cx.new(|cx| {
                    let picker =
                        PagePicker::new(library.clone(), from, chosen, only_one, window, cx);
                    match itself {
                        Some(row) => picker.without(row, cx),
                        None => picker,
                    }
                });
                picker.update(cx, |picker, cx| picker.focus(window, cx));
                subscriptions.push(cx.subscribe(&picker, |this, _, event, cx| match event {
                    PickEvent::Changed(pages) => {
                        let value = (!pages.is_empty()).then(|| Value::Pages(pages.clone()));
                        this.set(value, cx);
                    }
                    PickEvent::Done => this.finish(After::Down, cx),
                    PickEvent::Open(page) => cx.emit(CellEvent::Open(*page)),
                }));
                Body::Pages(picker)
            }
            PropertyType::Files
            | PropertyType::Checkbox
            | PropertyType::CreatedTime
            | PropertyType::EditedTime
            | PropertyType::UniqueId
            | PropertyType::Rollup
            | PropertyType::Formula
            | PropertyType::Button => {
                let address = line(String::new(), "Paste a link, then press Enter", window, cx);
                address.update(cx, |address, cx| address.focus(window, cx));
                subscriptions.push(cx.subscribe_in(
                    &address,
                    window,
                    |this, _, event, window, cx| {
                        if let InputEvent::PressEnter { .. } = event {
                            this.add_link(window, cx);
                        }
                    },
                ));
                Body::Files {
                    address,
                    adding: None,
                    problem: None,
                }
            }
        };
        // Options can change in another window.
        subscriptions.push(cx.observe(&library, |_, _, cx| cx.notify()));
        Self {
            library,
            database,
            target,
            property: property.id,
            body,
            is_done: false,
            _subscriptions: subscriptions,
        }
    }

    fn property(&self, cx: &Context<Self>) -> Option<Property> {
        let library = self.library.read(cx);
        library
            .schema(self.database)?
            .property(self.property)
            .cloned()
    }

    fn value(&self, cx: &Context<Self>) -> Option<Value> {
        let property = self.property(cx)?;
        Self::value_of(self.library.read(cx), &self.target, &property)
    }

    fn set(&mut self, value: Option<Value>, cx: &mut Context<Self>) {
        if self.value(cx) == value {
            return;
        }
        let row = match &mut self.target {
            Target::Cell(row) => *row,
            Target::Held(held) => {
                held.clone_from(&value);
                cx.emit(CellEvent::Changed(value));
                return cx.notify();
            }
        };
        let edit = Edit::cell(row, self.property, value);
        self.library.update(cx, |library, cx| {
            library.edit_database(self.database, edit, cx)
        });
    }

    /// Saves what was typed. Text that doesn't fit the property is left out.
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_done {
            return;
        }
        self.is_done = true;
        let Some(property) = self.property(cx) else {
            return;
        };
        match &self.body {
            Body::Line(state) => {
                let text = state.read(cx).value().trim().to_owned();
                if let Target::Cell(row) = self.target
                    && property.is_title()
                {
                    let old = self.library.read(cx).note(row);
                    if old.is_some_and(|note| note.title != text) {
                        let edit = Edit {
                            titles: vec![(row, text.into())],
                            ..Edit::default()
                        };
                        self.library.update(cx, |library, cx| {
                            library.edit_database(self.database, edit, cx);
                        });
                    }
                    return;
                }
                match property.parse(&text, dates::today()) {
                    Some(value) => self.set(Some(value), cx),
                    None if text.is_empty() => self.set(None, cx),
                    None => {}
                }
            }
            Body::Text(state) => {
                let text = state.read(cx).value();
                let text = text.trim_end();
                self.set((!text.is_empty()).then(|| Value::Text(text.into())), cx);
            }
            Body::Date { .. } => self.save_date(cx),
            // These are saved with every click.
            Body::Choices { .. } | Body::Files { .. } | Body::Pages(_) => {}
        }
    }

    fn finish(&mut self, after: After, cx: &mut Context<Self>) {
        self.save(cx);
        cx.emit(CellEvent::Closed(after));
    }

    // Options

    fn offered(&self, search: &Entity<InputState>, cx: &Context<Self>) -> Vec<Offered> {
        let Some(property) = self.property(cx) else {
            return Vec::new();
        };
        let typed = search.read(cx).value().trim().to_owned();
        let lower = typed.to_lowercase();
        let mut offered: Vec<_> = property
            .kind
            .choices()
            .iter()
            .filter(|choice| choice.name.to_lowercase().contains(&lower))
            .cloned()
            .map(Offered::Choice)
            .collect();
        let is_new = !typed.is_empty() && property.kind.choice_named(&typed).is_none();
        if is_new && self.can_change_options(cx) {
            offered.push(Offered::New(typed));
        }
        offered
    }

    fn can_change_options(&self, cx: &Context<Self>) -> bool {
        let schema = self.library.read(cx).schema(self.database);
        schema.is_some_and(|schema| !schema.locked)
    }

    fn search_event(
        &mut self,
        search: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                if let Body::Choices { highlighted, .. } = &mut self.body {
                    *highlighted = 0;
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let Body::Choices { highlighted, .. } = self.body else {
                    return;
                };
                let search = search.clone();
                match self.offered(&search, cx).into_iter().nth(highlighted) {
                    Some(offered) => self.pick(&offered, window, cx),
                    None => self.finish(After::Down, cx),
                }
            }
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    /// Chooses an option, or removes it from a multi-select that has it.
    fn pick(&mut self, offered: &Offered, window: &mut Window, cx: &mut Context<Self>) {
        let Some(property) = self.property(cx) else {
            return;
        };
        let mut schema = None;
        let id = match offered {
            Offered::Choice(choice) => choice.id,
            Offered::New(name) => {
                let choice = new_choice(name, property.kind.choices(), StatusGroup::ToDo);
                let id = choice.id;
                let Some(old) = self.library.read(cx).schema(self.database) else {
                    return;
                };
                let mut new = tars_data::Schema::clone(old);
                let choices = new
                    .property_mut(self.property)
                    .and_then(|property| property.kind.choices_mut());
                if let Some(choices) = choices {
                    choices.push(choice);
                }
                schema = Some(Arc::new(new));
                id
            }
        };
        let is_multiple = property.kind.kind() == PropertyType::MultiSelect;
        let value = if is_multiple {
            let mut ids = match self.value(cx) {
                Some(Value::Choices(ids)) => ids,
                _ => Vec::new(),
            };
            match ids.iter().position(|other| *other == id) {
                Some(index) => _ = ids.remove(index),
                None => ids.push(id),
            }
            (!ids.is_empty()).then_some(Value::Choices(ids))
        } else {
            Some(Value::Choice(id))
        };
        let edit = match self.target {
            // One edit, so a new option goes away again with its value.
            Target::Cell(row) => Edit {
                schema,
                ..Edit::cell(row, self.property, value)
            },
            Target::Held(_) => {
                self.set(value, cx);
                Edit {
                    schema,
                    ..Edit::default()
                }
            }
        };
        self.library.update(cx, |library, cx| {
            library.edit_database(self.database, edit, cx)
        });
        if is_multiple {
            if let Body::Choices { search, .. } = &self.body {
                search.update(cx, |search, cx| search.set_value("", window, cx));
            }
            cx.notify();
        } else {
            self.finish(After::Stay, cx);
        }
    }

    fn change_choice(
        &self,
        id: OptionId,
        change: impl FnOnce(&mut Vec<Choice>, usize),
        cx: &mut Context<Self>,
    ) {
        self.library.update(cx, |library, cx| {
            library.change_schema(self.database, cx, |schema| {
                let choices = schema
                    .property_mut(self.property)
                    .and_then(|property| property.kind.choices_mut());
                if let Some(choices) = choices
                    && let Some(index) = choices.iter().position(|choice| choice.id == id)
                {
                    change(choices, index);
                }
            });
        });
    }

    fn move_highlight(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = match &self.body {
            Body::Choices { search, .. } => self.offered(&search.clone(), cx).len(),
            Body::Pages(picker) => {
                return picker.update(cx, |picker, cx| picker.move_highlight(by, cx));
            }
            Body::Line(_) | Body::Text(_) | Body::Date { .. } | Body::Files { .. } => return,
        };
        if let Body::Choices { highlighted, .. } = &mut self.body
            && count > 0
        {
            *highlighted = (*highlighted + count).saturating_add_signed(by) % count;
            cx.notify();
        }
    }

    fn choice_row(
        &self,
        index: usize,
        offered: Offered,
        is_highlighted: bool,
        is_status: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let hover = theme.accent;
        let muted = theme.muted_foreground;
        let editor = cx.weak_entity();
        let menu = match &offered {
            Offered::Choice(choice) if self.can_change_options(cx) => {
                let (id, color, group) = (choice.id, choice.color, choice.group);
                Some(
                    Button::new(("option-menu", index))
                        .ghost()
                        .xsmall()
                        .icon(gpui_kit_assets::IconName::Ellipsis)
                        .dropdown_menu(move |menu, _, _| {
                            let change = |change: fn(&mut Vec<Choice>, usize)| {
                                let editor = editor.clone();
                                move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                                    // An error here means the box was closed.
                                    editor
                                        .update(cx, |editor, cx| {
                                            editor.change_choice(id, change, cx)
                                        })
                                        .ok();
                                }
                            };
                            let mut menu = menu
                                .item(PopupMenuItem::new("Move up").on_click(change(
                                    |choices, index| {
                                        choices.swap(index, index.saturating_sub(1));
                                    },
                                )))
                                .item(PopupMenuItem::new("Move down").on_click(change(
                                    |choices, index| {
                                        let last = choices.len() - 1;
                                        choices.swap(index, (index + 1).min(last));
                                    },
                                )))
                                .item(PopupMenuItem::new("Delete").danger().on_click(change(
                                    |choices, index| {
                                        choices.remove(index);
                                    },
                                )));
                            if is_status {
                                menu = menu.separator().label("Group");
                                for new in StatusGroup::ALL {
                                    let editor = editor.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(new.label())
                                            .checked(new == group)
                                            .on_click(move |_, _, cx| {
                                                // An error here means the box was closed.
                                                editor
                                                    .update(cx, |editor, cx| {
                                                        editor.change_choice(
                                                            id,
                                                            |choices, index| {
                                                                choices[index].group = new
                                                            },
                                                            cx,
                                                        );
                                                    })
                                                    .ok();
                                            }),
                                    );
                                }
                            }
                            menu = menu.separator().label("Colour");
                            for new in Color::ALL {
                                let editor = editor.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(color_label(new))
                                        .checked(new == color)
                                        .on_click(move |_, _, cx| {
                                            // An error here means the box was closed.
                                            editor
                                                .update(cx, |editor, cx| {
                                                    editor.change_choice(
                                                        id,
                                                        |choices, index| choices[index].color = new,
                                                        cx,
                                                    );
                                                })
                                                .ok();
                                        }),
                                );
                            }
                            menu
                        }),
                )
            }
            Offered::Choice(_) | Offered::New(_) => None,
        };
        let label = match &offered {
            Offered::Choice(choice) => h_flex().min_w_0().child(choice_tag(choice, is_status, cx)),
            Offered::New(name) => h_flex()
                .min_w_0()
                .gap_1()
                .child(div().text_color(muted).child("Create"))
                .child(super::cell::tag(name.clone(), Color::Grey, cx)),
        };
        h_flex()
            .id(("option", index))
            .px_1p5()
            .py_1()
            .gap_2()
            .rounded(theme.radius)
            .cursor_pointer()
            .when(is_highlighted, |row| row.bg(hover))
            .hover(move |row| row.bg(hover))
            .child(div().flex_1().min_w_0().child(label))
            .children(menu)
            .on_click(cx.listener(move |this, _, window, cx| this.pick(&offered, window, cx)))
    }

    fn choices(
        &self,
        search: &Entity<InputState>,
        highlighted: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let property = self.property(cx);
        let is_status = property
            .as_ref()
            .is_some_and(|property| property.kind.kind() == PropertyType::Status);
        let chosen = match self.value(cx) {
            Some(Value::Choices(ids)) => ids,
            Some(Value::Choice(id)) => vec![id],
            _ => Vec::new(),
        };
        let muted = cx.theme().muted_foreground;
        let tags: Vec<_> = property
            .iter()
            .flat_map(|property| {
                let choices = property.kind.choices().iter();
                choices.filter(|choice| chosen.contains(&choice.id))
            })
            .map(|choice| {
                let id = choice.id;
                h_flex()
                    .max_w_full()
                    .gap_0p5()
                    .child(choice_tag(choice, is_status, cx))
                    .when(!is_status, |row| {
                        row.child(
                            div()
                                .id(SharedString::from(format!("remove-{id}")))
                                .cursor_pointer()
                                .child(symbol("x", 0.75, muted))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let value = match this.value(cx) {
                                        Some(Value::Choices(mut ids)) => {
                                            ids.retain(|other| *other != id);
                                            (!ids.is_empty()).then_some(Value::Choices(ids))
                                        }
                                        _ => None,
                                    };
                                    this.set(value, cx);
                                })),
                        )
                    })
            })
            .collect();
        let offered = self.offered(search, cx);
        let is_empty = offered.is_empty();
        let rows: Vec<_> = offered
            .into_iter()
            .enumerate()
            .map(|(index, offered)| {
                self.choice_row(index, offered, index == highlighted, is_status, cx)
            })
            .collect();
        v_flex()
            .w(rems(17.))
            .p_1p5()
            .gap_1()
            .when(!tags.is_empty(), |area| {
                area.child(h_flex().flex_wrap().gap_1().px_1().py_0p5().children(tags))
            })
            .child(Input::new(search).small())
            .child(
                div()
                    .px_1p5()
                    .pt_1()
                    .text_xs()
                    .text_color(muted)
                    .child(if is_empty {
                        "Type a name to make an option"
                    } else {
                        "Select an option or create one"
                    }),
            )
            .child(
                v_flex()
                    .id("options")
                    .max_h(rems(18.))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    // Dates

    fn date_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => self.finish(After::Down, cx),
            InputEvent::Change => {
                let date = self.typed_date(cx);
                if let Body::Date {
                    calendar, has_end, ..
                } = &self.body
                    && date.is_some()
                {
                    let picked = picked(date, *has_end);
                    calendar.update(cx, |calendar, cx| calendar.set_date(picked, window, cx));
                }
                cx.notify();
            }
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    /// The date in the fields, or `None` if the first one is not a date.
    fn typed_date(&self, cx: &Context<Self>) -> Option<DateValue> {
        let Body::Date {
            start,
            end,
            has_end,
            remind,
            ..
        } = &self.body
        else {
            return None;
        };
        let today = dates::today();
        let read = |field: &Entity<InputState>| parse_moment(&field.read(cx).value(), today);
        let start = read(start)?;
        let end = has_end.then(|| read(end)).flatten();
        let remind = *remind;
        Some(DateValue { start, end, remind }.in_order())
    }

    fn save_date(&mut self, cx: &mut Context<Self>) {
        let Body::Date { start, .. } = &self.body else {
            return;
        };
        let is_empty = start.read(cx).value().trim().is_empty();
        match self.typed_date(cx) {
            Some(date) => self.set(Some(Value::Date(date)), cx),
            None if is_empty => self.set(None, cx),
            None => {}
        }
    }

    fn pick_date(&mut self, picked: &Picked, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.typed_date(cx);
        let Body::Date { start, end, .. } = &self.body else {
            return;
        };
        // The times stay when another day is picked.
        let time = old.and_then(|old| old.start.time);
        let end_time = old.and_then(|old| old.end).and_then(|end| end.time);
        let moment = |date, time| Moment { date, time };
        let first = picked.start().map(|date| moment(date, time));
        let last = picked.end().map(|date| moment(date, end_time.or(time)));
        start.update(cx, |start, cx| {
            start.set_value(moment_text(first), window, cx)
        });
        end.update(cx, |end, cx| end.set_value(moment_text(last), window, cx));
        self.save_date(cx);
    }

    fn change_date(
        &mut self,
        change: impl FnOnce(&mut DateValue),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut date = self
            .typed_date(cx)
            .unwrap_or_else(|| DateValue::on(dates::today().into()));
        change(&mut date);
        let Body::Date {
            start,
            end,
            calendar,
            has_end,
            remind,
        } = &mut self.body
        else {
            return;
        };
        *has_end = date.end.is_some();
        *remind = date.remind;
        let picked = picked(Some(date), *has_end);
        start.update(cx, |start, cx| {
            start.set_value(moment_text(Some(date.start)), window, cx);
        });
        end.update(cx, |end, cx| {
            end.set_value(moment_text(date.end), window, cx)
        });
        calendar.update(cx, |calendar, cx| calendar.set_date(picked, window, cx));
        self.save_date(cx);
        cx.notify();
    }

    fn date(
        &self,
        start: &Entity<InputState>,
        end: &Entity<InputState>,
        calendar: &Entity<CalendarState>,
        has_end: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let date = self.typed_date(cx);
        let has_time = date.is_some_and(|date| date.start.time.is_some());
        let setting = |label: &'static str, switch: Switch| {
            h_flex()
                .px_1()
                .justify_between()
                .child(label)
                .child(switch.small())
        };
        v_flex()
            .p_2()
            .gap_2()
            .child(
                h_flex()
                    .gap_1()
                    .child(Input::new(start).small().w(rems(8.5)))
                    .when(has_end, |row| {
                        row.child(Input::new(end).small().w(rems(8.5)))
                    }),
            )
            .child(Calendar::new(calendar).small())
            .child(setting(
                "End date",
                Switch::new("end-date")
                    .checked(has_end)
                    .on_click(cx.listener(|this, is_on: &bool, window, cx| {
                        let is_on = *is_on;
                        this.change_date(|date| date.end = is_on.then_some(date.start), window, cx);
                    })),
            ))
            .child(setting(
                "Include time",
                Switch::new("include-time")
                    .checked(has_time)
                    .on_click(cx.listener(|this, is_on: &bool, window, cx| {
                        let time = is_on.then(|| jiff::civil::time(9, 0, 0, 0));
                        this.change_date(
                            |date| {
                                date.start.time = time;
                                if let Some(end) = &mut date.end {
                                    end.time = time;
                                }
                            },
                            window,
                            cx,
                        );
                    })),
            ))
            .child(self.remind_choice(date.and_then(|date| date.remind), has_time, cx))
            .child(
                Button::new("clear-date")
                    .ghost()
                    .small()
                    .label("Clear")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set(None, cx);
                        this.is_done = true;
                        cx.emit(CellEvent::Closed(After::Stay));
                    })),
            )
    }

    fn remind_choice(&self, now: Option<Remind>, has_time: bool, cx: &Context<Self>) -> Div {
        let this = cx.weak_entity();
        h_flex()
            .px_1()
            .justify_between()
            .child("Remind")
            .child(remind_button(now, has_time, move |remind, window, cx| {
                // An error here means the box was closed.
                this.update(cx, |this, cx| {
                    this.change_date(|date| date.remind = remind, window, cx);
                })
                .ok();
            }))
    }

    // Files

    fn files_now(&self, cx: &Context<Self>) -> Vec<CellFile> {
        match self.value(cx) {
            Some(Value::Files(files)) => files,
            _ => Vec::new(),
        }
    }

    fn change_files(&mut self, change: impl FnOnce(&mut Vec<CellFile>), cx: &mut Context<Self>) {
        let mut files = self.files_now(cx);
        change(&mut files);
        self.set((!files.is_empty()).then_some(Value::Files(files)), cx);
    }

    fn add_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Body::Files {
            address, problem, ..
        } = &mut self.body
        else {
            return;
        };
        let typed = address.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            return self.finish(After::Down, cx);
        }
        let Some(link) = normalize_link(&typed).filter(|link| is_safe_link(link)) else {
            *problem = Some("This is not a web address.".into());
            return cx.notify();
        };
        *problem = None;
        address.update(cx, |address, cx| address.set_value("", window, cx));
        self.change_files(|files| files.push(CellFile::Link(link.as_str().into())), cx);
    }

    fn add_files(&mut self, new: Vec<NewFile>, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let copies: Vec<_> = library.update(cx, |library, cx| {
            new.into_iter()
                .map(|file| library.add_file(file, cx))
                .collect()
        });
        let task = cx.spawn(async move |this, cx| {
            let mut stored = Vec::new();
            let mut failed = None;
            for copy in copies {
                match copy.await {
                    Ok(file) => stored.push(CellFile::Stored(file)),
                    Err(reason) => failed = Some(reason),
                }
            }
            // An error here means the box was closed.
            this.update(cx, |this, cx| {
                if let Body::Files {
                    adding, problem, ..
                } = &mut this.body
                {
                    *adding = None;
                    *problem = failed;
                }
                this.change_files(|files| files.extend(stored), cx);
                cx.notify();
            })
            .ok();
        });
        if let Body::Files { adding, .. } = &mut self.body {
            *adding = Some(task);
        }
        cx.notify();
    }

    fn choose_files(cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let new = paths.into_iter().map(NewFile::Path).collect();
                // An error here means the box was closed.
                this.update(cx, |this, cx| this.add_files(new, cx)).ok();
            }
        })
        .detach();
    }

    fn file_row(&self, index: usize, file: CellFile, cx: &mut Context<Self>) -> Stateful<Div> {
        let hover = cx.theme().accent;
        let muted = cx.theme().muted_foreground;
        let name = SharedString::from(file.name().clone());
        let icon = match file {
            CellFile::Stored(_) => "paperclip",
            CellFile::Link(_) => "link",
        };
        let editor = cx.weak_entity();
        let library = self.library.clone();
        let opened = file.clone();
        let opens = library.clone();
        h_flex()
            .id(("file", index))
            .px_1p5()
            .py_1()
            .gap_2()
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .hover(move |row| row.bg(hover))
            .child(symbol(icon, 0.875, muted))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                Button::new(("file-menu", index))
                    .ghost()
                    .xsmall()
                    .icon(gpui_kit_assets::IconName::Ellipsis)
                    .dropdown_menu(move |menu, _, _| {
                        let change = |change: fn(&mut Vec<CellFile>, usize)| {
                            let editor = editor.clone();
                            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                                // An error here means the box was closed.
                                editor
                                    .update(cx, |editor, cx| {
                                        editor.change_files(
                                            |files| {
                                                if index < files.len() {
                                                    change(files, index);
                                                }
                                            },
                                            cx,
                                        );
                                    })
                                    .ok();
                            }
                        };
                        let menu = match &file {
                            CellFile::Stored(stored) => {
                                let (library, stored) = (library.clone(), stored.clone());
                                menu.item(PopupMenuItem::new("Download").on_click(
                                    move |_, _, cx| files::save_file(&library, &stored, cx),
                                ))
                            }
                            CellFile::Link(_) => menu,
                        };
                        menu.item(
                            PopupMenuItem::new("Move up").on_click(change(|files, index| {
                                files.swap(index, index.saturating_sub(1))
                            })),
                        )
                        .item(
                            PopupMenuItem::new("Move down").on_click(change(|files, index| {
                                let last = files.len() - 1;
                                files.swap(index, (index + 1).min(last));
                            })),
                        )
                        .item(
                            PopupMenuItem::new("Delete").danger().on_click(change(
                                |files, index| {
                                    files.remove(index);
                                },
                            )),
                        )
                    }),
            )
            .on_click(move |_, _, cx| open_cell_file(&opens, &opened, cx))
    }

    fn files(
        &self,
        address: &Entity<InputState>,
        is_adding: bool,
        problem: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Div {
        let files = self.files_now(cx);
        let rows: Vec<_> = files
            .into_iter()
            .enumerate()
            .map(|(index, file)| self.file_row(index, file, cx))
            .collect();
        v_flex()
            .w(rems(20.))
            .p_1p5()
            .gap_1()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                let new = paths.paths().iter().cloned().map(NewFile::Path).collect();
                this.add_files(new, cx);
            }))
            .child(
                v_flex()
                    .id("files")
                    .max_h(rems(16.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                Button::new("choose-files")
                    .small()
                    .w_full()
                    .loading(is_adding)
                    .label("Choose files or drop them here")
                    .on_click(cx.listener(|_, _, _, cx| Self::choose_files(cx))),
            )
            .child(Input::new(address).small())
            .children(
                problem.map(|problem| div().px_1().text_color(cx.theme().danger).child(problem)),
            )
    }
}

/// Opens a file of a cell with another app.
pub(super) fn open_cell_file(library: &Entity<Library>, file: &CellFile, cx: &mut gpui::App) {
    match file {
        CellFile::Stored(file) => files::open_file(library, file, cx),
        CellFile::Link(link) => cx.open_url(link),
    }
}

fn plain_number(property: &Property, number: f64) -> String {
    let is_percent = matches!(
        &property.kind,
        tars_data::PropertyKind::Number(format) if format.style == tars_data::NumberStyle::Percent
    );
    if is_percent {
        property.text(&Value::Number(number), dates::today())
    } else {
        number.to_string()
    }
}

/// A date that [`parse_moment`] reads again.
fn moment_text(moment: Option<Moment>) -> String {
    let Some(moment) = moment else {
        return String::new();
    };
    let date = dates::typed(moment.date);
    match moment.time {
        Some(time) => format!("{date} {}", time.strftime("%H:%M")),
        None => date,
    }
}

fn picked(date: Option<DateValue>, has_end: bool) -> Picked {
    let start = date.map(|date| date.start.date);
    if has_end {
        Picked::Range(start, date.and_then(|date| date.end).map(|end| end.date))
    } else {
        Picked::Single(start)
    }
}

impl Render for CellEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = match &self.body {
            Body::Line(state) => div()
                .w(rems(18.))
                .p_1()
                .child(Input::new(state).small())
                .into_any_element(),
            Body::Text(state) => div()
                .w(rems(20.))
                .p_1()
                .child(Textarea::new(state).small())
                .into_any_element(),
            Body::Choices {
                search,
                highlighted,
            } => {
                let (search, highlighted) = (search.clone(), *highlighted);
                self.choices(&search, highlighted, cx).into_any_element()
            }
            Body::Date {
                start,
                end,
                calendar,
                has_end,
                ..
            } => {
                let (start, end) = (start.clone(), end.clone());
                let (calendar, has_end) = (calendar.clone(), *has_end);
                self.date(&start, &end, &calendar, has_end, cx)
                    .into_any_element()
            }
            Body::Files {
                address,
                adding,
                problem,
            } => {
                let (address, is_adding) = (address.clone(), adding.is_some());
                self.files(&address, is_adding, problem.clone(), cx)
                    .into_any_element()
            }
            Body::Pages(picker) => div()
                .w(rems(18.))
                .p_1p5()
                .child(picker.clone())
                .into_any_element(),
        };
        popup_box(cx)
            .debug_selector(|| "cell-editor".into())
            .key_context(match &self.body {
                Body::Choices { .. } | Body::Pages(_) => actions::CELL_OPTIONS,
                Body::Line(_) | Body::Text(_) | Body::Date { .. } | Body::Files { .. } => {
                    actions::CELL_EDITOR
                }
            })
            .on_action(cx.listener(|this, _: &CellClose, _, cx| this.finish(After::Stay, cx)))
            .on_action(cx.listener(|this, _: &CellNextField, _, cx| this.finish(After::Next, cx)))
            .on_action(cx.listener(|this, _: &CellPreviousField, _, cx| {
                this.finish(After::Previous, cx);
            }))
            .on_action(cx.listener(|this, _: &CellDown, _, cx| this.move_highlight(1, cx)))
            .on_action(cx.listener(|this, _: &CellUp, _, cx| this.move_highlight(-1, cx)))
            .border_color(theme::link(cx).opacity(0.5))
            .child(content)
    }
}
