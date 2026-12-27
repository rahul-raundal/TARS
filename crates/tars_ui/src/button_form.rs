//! The window where the steps of a button are put together.

use std::{rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, Context, Div, Entity, SharedString, Subscription, Window, div, prelude::*, px,
    rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputState, Textarea, TextareaState},
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{PageId, PropertyId};
use tars_data::{
    Automation, EditPages, FilterGroup, InsertPlace, Kind, Open, Property, SetCell, SetTo, Step,
    StepType, Variable,
};

use crate::{
    database::{
        FilterChanged, FilterForm, FormulaPlace, act, labels, menu_icon, open_formula, select,
        type_icon,
    },
    icons::symbol,
    library::Library,
    page_picker::{PagePicker, PickEvent, PickFrom},
    value_box::{ValueBox, ValueChanged},
};

pub(crate) type ButtonDone = Rc<dyn Fn(tars_data::Button, &mut Window, &mut App)>;

/// What a button can do depends on where it is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ButtonPlace {
    /// The database of the page or row that has the button, or of the page that
    /// starts an automation.
    pub database: Option<PageId>,
    pub kind: ButtonKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ButtonKind {
    /// Between the blocks of a page.
    Block,
    /// A property of a row.
    Property,
    /// Not a button: the steps of an automation.
    Automation,
}

impl ButtonKind {
    fn can(self, step: StepType) -> bool {
        match self {
            Self::Block => step != StepType::Archive,
            // There is nothing around the button of a row.
            Self::Property => !matches!(step, StepType::Archive | StepType::Insert),
            Self::Automation => Automation::STEPS.contains(&step),
        }
    }
}

/// One value that is set, with its field.
struct SetForm {
    property: PropertyId,
    to: SetTo,
    field: Option<(Entity<ValueBox>, Subscription)>,
}

struct PageField {
    page: Option<PageId>,
    picker: Option<(Entity<PagePicker>, Subscription)>,
}

enum StepForm {
    Insert {
        place: InsertPlace,
        text: Entity<TextareaState>,
    },
    Add {
        database: Option<PageId>,
        set: Vec<SetForm>,
    },
    Edit {
        /// `None` for the page of the button.
        pages: Option<EditIn>,
        set: Vec<SetForm>,
    },
    Archive(Option<EditIn>),
    Notify(Entity<InputState>),
    Confirm(Entity<InputState>),
    Open {
        open: Open,
        page: PageField,
        url: Entity<InputState>,
    },
    Define(Vec<(Entity<InputState>, Arc<str>)>),
}

struct EditIn {
    database: Option<PageId>,
    filter: FilterGroup,
    form: Option<(Entity<FilterForm>, Subscription)>,
}

pub(crate) struct ButtonForm {
    library: Entity<Library>,
    place: ButtonPlace,
    label: Entity<InputState>,
    steps: Vec<StepForm>,
}

pub(crate) fn open_button_form(
    library: Entity<Library>,
    place: ButtonPlace,
    button: &tars_data::Button,
    done: ButtonDone,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| ButtonForm::new(library, place, button, window, cx));
    let label = form.read(cx).label.clone();
    window.open_dialog(cx, move |dialog, window, _| {
        let (form, done) = (form.clone(), done.clone());
        let height = window.viewport_size().height * 0.6;
        dialog
            .title("Button")
            .w(px(640.))
            // Enter in a field must not close it.
            .on_ok(|_, _, _| false)
            .child(
                div()
                    .id("button-form")
                    .max_h(height)
                    .overflow_y_scroll()
                    .child(form.clone()),
            )
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-form")
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(Button::new("save-form").primary().label("Done").on_click(
                        move |_, window, cx| {
                            let button = form.read(cx).button(cx);
                            window.close_dialog(cx);
                            done(button, window, cx);
                        },
                    )),
            )
    });
    label.update(cx, |label, cx| label.focus(window, cx));
}

fn line(label: &'static str) -> Div {
    h_flex()
        .min_h(rems(1.9))
        .gap_2()
        .child(div().flex_none().w(rems(6.)).child(label))
}

impl ButtonForm {
    pub(crate) const fn label(&self) -> &Entity<InputState> {
        &self.label
    }

    pub(crate) fn set_place(&mut self, place: ButtonPlace, cx: &mut Context<Self>) {
        self.place = place;
        cx.notify();
    }

    pub(crate) fn new(
        library: Entity<Library>,
        place: ButtonPlace,
        button: &tars_data::Button,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hint = match place.kind {
            ButtonKind::Block | ButtonKind::Property => "What the button says",
            ButtonKind::Automation => "Name of the automation",
        };
        let label = Self::input(&button.label, hint, window, cx);
        let steps = button
            .steps
            .iter()
            .map(|step| Self::step(step, window, cx))
            .collect();
        Self {
            library,
            place,
            label,
            steps,
        }
    }

    pub(crate) fn name_box(&self) -> Input {
        Input::new(&self.label).small()
    }

    fn input(
        text: &str,
        hint: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(hint)
                .default_value(text.to_owned())
        })
    }

    fn step(step: &Step, window: &mut Window, cx: &mut Context<Self>) -> StepForm {
        let set_forms = |set: &[SetCell]| {
            let forms = set.iter().map(|cell| SetForm {
                property: cell.property,
                to: cell.to.clone(),
                field: None,
            });
            forms.collect()
        };
        let edit_in = |pages: &EditPages| match pages {
            EditPages::This => None,
            EditPages::In { database, filter } => Some(EditIn {
                database: *database,
                filter: filter.clone(),
                form: None,
            }),
        };
        match step {
            Step::Insert { place, text } => StepForm::Insert {
                place: *place,
                text: cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(2, 10)
                        .placeholder("Markdown, such as “- [ ] ” for a to-do")
                        .default_value(text.to_string())
                }),
            },
            Step::Add { database, set } => StepForm::Add {
                database: *database,
                set: set_forms(set),
            },
            Step::Edit { pages, set } => StepForm::Edit {
                pages: edit_in(pages),
                set: set_forms(set),
            },
            Step::Archive(pages) => StepForm::Archive(edit_in(pages)),
            Step::Notify { text } => {
                StepForm::Notify(Self::input(text, "What it says", window, cx))
            }
            Step::Confirm { text } => {
                StepForm::Confirm(Self::input(text, "The question", window, cx))
            }
            Step::Open(open) => {
                let (page, url) = match open {
                    Open::Page(page) => (*page, ""),
                    Open::Url(url) => (None, &**url),
                    Open::Added => (None, ""),
                };
                StepForm::Open {
                    open: open.clone(),
                    page: PageField { page, picker: None },
                    url: Self::input(url, "https://…", window, cx),
                }
            }
            Step::Define(variables) => {
                let variables = variables.iter().map(|variable| {
                    let name = Self::input(&variable.name, "Name", window, cx);
                    (name, variable.formula.clone())
                });
                StepForm::Define(variables.collect())
            }
        }
    }

    pub(crate) fn button(&self, cx: &App) -> tars_data::Button {
        let steps = self.steps.iter().map(|step| Self::read_step(step, cx));
        tars_data::Button {
            label: self.label.read(cx).value().trim().into(),
            steps: steps.collect(),
        }
    }

    fn read_step(step: &StepForm, cx: &App) -> Step {
        let cells = |set: &[SetForm]| {
            let cells = set.iter().map(|one| SetCell {
                property: one.property,
                to: one.to.clone(),
            });
            cells.collect()
        };
        let read_pages = |pages: &Option<EditIn>| match pages {
            None => EditPages::This,
            Some(pages) => EditPages::In {
                database: pages.database,
                filter: pages.filter.clone(),
            },
        };
        match step {
            StepForm::Insert { place, text } => Step::Insert {
                place: *place,
                text: text.read(cx).value().to_string().into(),
            },
            StepForm::Add { database, set } => Step::Add {
                database: *database,
                set: cells(set),
            },
            StepForm::Edit { pages, set } => Step::Edit {
                pages: read_pages(pages),
                set: cells(set),
            },
            StepForm::Archive(pages) => Step::Archive(read_pages(pages)),
            StepForm::Notify(text) => Step::Notify {
                text: text.read(cx).value().trim().into(),
            },
            StepForm::Confirm(text) => Step::Confirm {
                text: text.read(cx).value().trim().into(),
            },
            StepForm::Open { open, page, url } => Step::Open(match open {
                Open::Page(_) => Open::Page(page.page),
                Open::Url(_) => Open::Url(url.read(cx).value().trim().into()),
                Open::Added => Open::Added,
            }),
            StepForm::Define(variables) => {
                let variables = variables.iter().map(|(name, formula)| Variable {
                    name: name.read(cx).value().trim().into(),
                    formula: formula.clone(),
                });
                Step::Define(variables.collect())
            }
        }
    }

    /// The variables that a step can use, with what they are.
    fn names_before(&self, step: usize, before: usize, cx: &App) -> Vec<(Arc<str>, Kind)> {
        let library = self.library.read(cx);
        let own: Vec<_> = self.place.database.into_iter().collect();
        let world = library.world_of(&own);
        let database = self.place.database.unwrap_or_else(PageId::new);
        let mut names: Vec<(Arc<str>, Kind)> = Vec::new();
        for (index, form) in self.steps.iter().enumerate().take(step + 1) {
            let StepForm::Define(variables) = form else {
                continue;
            };
            let count = if index == step {
                before
            } else {
                variables.len()
            };
            for (name, formula) in variables.iter().take(count) {
                let shown = library.shown_formula(formula);
                let program = world.read(&shown, database, &names);
                let kind = program.map_or(Kind::Any, |program| program.kind().clone());
                names.push((name.read(cx).value().trim().into(), kind));
            }
        }
        names.retain(|(name, _)| !name.is_empty());
        names
    }

    fn databases(&self, cx: &App) -> Vec<(SharedString, Option<PageId>)> {
        let library = self.library.read(cx);
        let databases = library.databases_titled("").into_iter();
        databases
            .map(|note| {
                let name = SharedString::from(note.display_title().to_owned());
                (name, Some(note.id))
            })
            .collect()
    }

    /// The properties that a step can set.
    fn properties(&self, database: Option<PageId>, cx: &App) -> Vec<Property> {
        let library = self.library.read(cx);
        let schema = database.and_then(|database| library.schema(database));
        let live = schema.into_iter().flat_map(|schema| schema.live());
        live.filter(|property| !property.kind.kind().is_automatic())
            .cloned()
            .collect()
    }

    fn sets(&mut self, step: usize) -> Option<&mut Vec<SetForm>> {
        match self.steps.get_mut(step)? {
            StepForm::Add { set, .. } | StepForm::Edit { set, .. } => Some(set),
            StepForm::Insert { .. }
            | StepForm::Archive(_)
            | StepForm::Notify(_)
            | StepForm::Confirm(_)
            | StepForm::Open { .. }
            | StepForm::Define(_) => None,
        }
    }

    /// Which pages a step changes, where `None` is the page of the button.
    fn pages_mut(&mut self, step: usize) -> Option<&mut Option<EditIn>> {
        match self.steps.get_mut(step)? {
            StepForm::Edit { pages, .. } | StepForm::Archive(pages) => Some(pages),
            StepForm::Insert { .. }
            | StepForm::Add { .. }
            | StepForm::Notify(_)
            | StepForm::Confirm(_)
            | StepForm::Open { .. }
            | StepForm::Define(_) => None,
        }
    }

    /// The database whose rows a step changes.
    fn target(&self, step: usize) -> Option<PageId> {
        match self.steps.get(step)? {
            StepForm::Add { database, .. } => *database,
            StepForm::Edit { pages, .. } | StepForm::Archive(pages) => match pages {
                Some(pages) => pages.database,
                None => self.place.database,
            },
            StepForm::Notify(_)
            | StepForm::Insert { .. }
            | StepForm::Confirm(_)
            | StepForm::Open { .. }
            | StepForm::Define(_) => None,
        }
    }

    fn set_line(
        &mut self,
        step: usize,
        index: usize,
        property: &Property,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let target = self.target(step)?;
        let library = self.library.clone();
        let muted = cx.theme().muted_foreground;
        let id = property.id;
        let is_formula = {
            let one = self.sets(step)?.get(index)?;
            matches!(one.to, SetTo::Formula(_))
        };
        let value: AnyElement = if is_formula {
            let one = self.sets(step)?.get(index)?;
            let SetTo::Formula(source) = one.to.clone() else {
                return None;
            };
            let shown = library.read(cx).shown_formula(&source);
            let is_empty = shown.is_empty();
            let is_add = matches!(self.steps.get(step), Some(StepForm::Add { .. }));
            // For a new page, it is about the page that has the button.
            let about = if is_add {
                self.place.database
            } else {
                Some(target)
            };
            Button::new(("set-formula", index))
                .small()
                .icon(menu_icon("sigma"))
                .child(div().max_w(rems(14.)).truncate().child(if is_empty {
                    "Write a formula".into()
                } else {
                    shown
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let place = FormulaPlace {
                        library: this.library.clone(),
                        database: about,
                        names: this.names_before(step, 0, cx),
                    };
                    let form = cx.weak_entity();
                    let done = Rc::new(move |new: Arc<str>, _: &mut Window, cx: &mut App| {
                        // An error here means the window was closed.
                        form.update(cx, |this, cx| {
                            let one = this.sets(step).and_then(|set| set.get_mut(index));
                            if let Some(one) = one {
                                one.to = SetTo::Formula(new);
                            }
                            cx.notify();
                        })
                        .ok();
                    });
                    open_formula(place, &source, done, window, cx);
                }))
                .into_any_element()
        } else {
            let one = self.sets(step)?.get_mut(index)?;
            let field = match &one.field {
                Some((field, _)) => field.clone(),
                None => {
                    let value = match &one.to {
                        SetTo::Value(value) => value.clone(),
                        SetTo::Formula(_) => None,
                    };
                    let field = cx.new(|_| ValueBox::new(library, target, id, value));
                    let changes = cx.subscribe(&field, move |this, _, event, _| {
                        let ValueChanged(value) = event;
                        let set = this.sets(step).into_iter().flatten();
                        if let Some(one) = set.into_iter().find(|one| one.property == id) {
                            one.to = SetTo::Value(value.clone());
                        }
                    });
                    one.field = Some((field.clone(), changes));
                    field
                }
            };
            div().flex_1().min_w_0().child(field).into_any_element()
        };
        let button = |id: (&'static str, usize), icon: gpui_component::Icon, hint: &'static str| {
            Button::new(id).ghost().xsmall().icon(icon).tooltip(hint)
        };
        Some(
            h_flex()
                .w_full()
                .gap_2()
                .child(
                    h_flex()
                        .flex_none()
                        .w(rems(9.))
                        .gap_1p5()
                        .child(symbol(type_icon(property.kind.kind()), 0.85, muted))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(SharedString::from(property.name.clone())),
                        ),
                )
                .child(div().flex_1().min_w_0().child(value))
                .child(
                    button(
                        ("set-how", index),
                        menu_icon(if is_formula { "pencil" } else { "sigma" }),
                        if is_formula {
                            "Choose a value instead"
                        } else {
                            "Use a formula instead"
                        },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let one = this.sets(step).and_then(|set| set.get_mut(index));
                        if let Some(one) = one {
                            one.field = None;
                            one.to = if is_formula {
                                SetTo::Value(None)
                            } else {
                                SetTo::Formula("".into())
                            };
                        }
                        cx.notify();
                    })),
                )
                .child(
                    button(("set-remove", index), menu_icon("x"), "Remove").on_click(cx.listener(
                        move |this, _, _, cx| {
                            if let Some(set) = this.sets(step) {
                                set.remove(index);
                            }
                            cx.notify();
                        },
                    )),
                )
                .into_any_element(),
        )
    }

    fn set_lines(&mut self, step: usize, cx: &mut Context<Self>) -> Div {
        let properties = self.properties(self.target(step), cx);
        let used: Vec<_> = self
            .sets(step)
            .into_iter()
            .flatten()
            .map(|one| one.property)
            .collect();
        let lines: Vec<_> = used
            .iter()
            .enumerate()
            .filter_map(|(index, id)| {
                let property = properties.iter().find(|one| one.id == *id)?;
                self.set_line(step, index, property, cx)
            })
            .collect();
        let free: Vec<_> = properties
            .into_iter()
            .filter(|property| !used.contains(&property.id))
            .collect();
        let form = cx.weak_entity();
        v_flex()
            .gap_1()
            .children(lines)
            .when(!free.is_empty(), |area| {
                area.child(
                    h_flex().child(
                        Button::new("set-more")
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .label("Set a property")
                            .dropdown_menu(move |menu, _, _| {
                                free.iter()
                                    .fold(menu, |menu, property| {
                                        let id = property.id;
                                        menu.item(
                                            PopupMenuItem::new(SharedString::from(
                                                property.name.clone(),
                                            ))
                                            .icon(menu_icon(type_icon(property.kind.kind())))
                                            .on_click(act(&form, move |this: &mut Self, _, cx| {
                                                if let Some(set) = this.sets(step) {
                                                    set.push(SetForm {
                                                        property: id,
                                                        to: SetTo::Value(None),
                                                        field: None,
                                                    });
                                                }
                                                cx.notify();
                                            })),
                                        )
                                    })
                                    .scrollable(true)
                            }),
                    ),
                )
            })
    }

    fn filter_form(&mut self, step: usize, cx: &mut Context<Self>) -> Option<Entity<FilterForm>> {
        let library = self.library.clone();
        let pages = self.pages_mut(step)?.as_mut()?;
        if let Some((form, _)) = &pages.form {
            return Some(form.clone());
        }
        let (database, filter) = (pages.database?, pages.filter.clone());
        let form = cx.new(|_| FilterForm::new(library, database, filter));
        let changes = cx.subscribe(&form, move |this, _, event, _| {
            let FilterChanged(new) = event;
            if let Some(Some(pages)) = this.pages_mut(step) {
                pages.filter = new.clone();
            }
        });
        pages.form = Some((form.clone(), changes));
        Some(form)
    }

    fn choose_page(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let Some(StepForm::Open { page, .. }) = self.steps.get_mut(step) else {
            return;
        };
        if page.picker.take().is_some() {
            return cx.notify();
        }
        let chosen = page.page.into_iter().collect();
        let picker =
            cx.new(|cx| PagePicker::new(library, PickFrom::Pages, chosen, true, window, cx));
        picker.update(cx, |picker, cx| picker.focus(window, cx));
        let picked = cx.subscribe(&picker, move |this, _, event, cx| {
            if let Some(StepForm::Open { page, .. }) = this.steps.get_mut(step) {
                match event {
                    PickEvent::Changed(pages) => page.page = pages.first().copied(),
                    PickEvent::Done => {}
                    PickEvent::Open(_) => return,
                }
                page.picker = None;
            }
            cx.notify();
        });
        page.picker = Some((picker, picked));
        cx.notify();
    }

    fn body(&mut self, step: usize, cx: &mut Context<Self>) -> AnyElement {
        let databases = self.databases(cx);
        let own = self.place.database;
        let Some(form) = self.steps.get(step) else {
            return div().into_any_element();
        };
        match form {
            StepForm::Insert { place, text } => v_flex()
                .gap_1()
                .child(line("Where").child(select(
                    "insert-place",
                    place,
                    labels(InsertPlace::ALL, InsertPlace::label),
                    cx,
                    move |this: &mut Self, new, _, cx| {
                        if let Some(StepForm::Insert { place, .. }) = this.steps.get_mut(step) {
                            *place = new;
                        }
                        cx.notify();
                    },
                )))
                .child(Textarea::new(text).small())
                .into_any_element(),
            StepForm::Add { database, .. } => {
                let chosen = select(
                    "add-to",
                    database,
                    databases,
                    cx,
                    move |this: &mut Self, new, _, cx| {
                        if let Some(StepForm::Add { database, set }) = this.steps.get_mut(step) {
                            *database = new;
                            set.clear();
                        }
                        cx.notify();
                    },
                );
                let is_ready = database.is_some();
                v_flex()
                    .gap_1()
                    .child(line("Database").child(chosen))
                    .when(is_ready, |area| area.child(self.set_lines(step, cx)))
                    .into_any_element()
            }
            StepForm::Edit { pages, .. } | StepForm::Archive(pages) => {
                let now = pages.as_ref().map(|pages| pages.database);
                let mut options: Vec<(SharedString, Option<Option<PageId>>)> = databases
                    .into_iter()
                    .map(|(name, page)| (name, Some(page)))
                    .collect();
                if own.is_some() {
                    options.insert(0, ("This page".into(), None));
                }
                let chosen = select(
                    "edit-in",
                    &now,
                    options,
                    cx,
                    move |this: &mut Self, new, _, cx| {
                        if let Some(pages) = this.pages_mut(step) {
                            *pages = new.map(|database| EditIn {
                                database,
                                filter: FilterGroup::default(),
                                form: None,
                            });
                        }
                        if let Some(set) = this.sets(step) {
                            set.clear();
                        }
                        cx.notify();
                    },
                );
                let is_ready = now.unwrap_or(own).is_some();
                let is_edit = matches!(form, StepForm::Edit { .. });
                let filter = self.filter_form(step, cx);
                let hint = cx.theme().muted_foreground;
                v_flex()
                    .gap_1()
                    .child(line("Pages in").child(chosen))
                    .when_some(filter, |area, filter| {
                        area.child(
                            div()
                                .text_color(hint)
                                .child("Only pages that fit. All of them without a filter."),
                        )
                        .child(filter)
                    })
                    .when(is_ready && is_edit, |area| {
                        area.child(self.set_lines(step, cx))
                    })
                    .into_any_element()
            }
            StepForm::Confirm(text) | StepForm::Notify(text) => {
                Input::new(text).small().into_any_element()
            }
            StepForm::Open { open, page, url } => {
                let now = match open {
                    Open::Page(_) => 0,
                    Open::Added => 1,
                    Open::Url(_) => 2,
                };
                let options = vec![
                    ("A page".into(), 0),
                    ("The page that was added".into(), 1),
                    ("A web address".into(), 2),
                ];
                let chosen = select(
                    "open-what",
                    &now,
                    options,
                    cx,
                    move |this: &mut Self, new: i32, _, cx| {
                        if let Some(StepForm::Open { open, .. }) = this.steps.get_mut(step) {
                            *open = match new {
                                0 => Open::Page(None),
                                1 => Open::Added,
                                _ => Open::Url("".into()),
                            };
                        }
                        cx.notify();
                    },
                );
                let area = v_flex().gap_1().child(line("Open").child(chosen));
                match open {
                    Open::Page(_) => {
                        let library = self.library.read(cx);
                        let note = page.page.and_then(|page| library.note(page));
                        let name = note
                            .map_or("Choose a page", |note| note.display_title())
                            .to_owned();
                        let picker = page.picker.as_ref().map(|(picker, _)| picker.clone());
                        area.child(
                            line("Page").child(
                                Button::new("choose-page")
                                    .small()
                                    .label(name)
                                    .dropdown_caret(true)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.choose_page(step, window, cx);
                                    })),
                            ),
                        )
                        .children(picker)
                    }
                    Open::Added => area,
                    Open::Url(_) => area.child(Input::new(url).small()),
                }
                .into_any_element()
            }
            StepForm::Define(variables) => {
                let lines: Vec<_> = variables
                    .iter()
                    .enumerate()
                    .map(|(index, (name, formula))| {
                        let shown = self.library.read(cx).shown_formula(formula);
                        let source = formula.clone();
                        h_flex()
                            .gap_2()
                            .child(Input::new(name).small().w(rems(9.)))
                            .child("=")
                            .child(
                                Button::new(("variable", index))
                                    .small()
                                    .icon(menu_icon("sigma"))
                                    .child(div().max_w(rems(16.)).truncate().child(
                                        if shown.is_empty() {
                                            "Write a formula".into()
                                        } else {
                                            shown
                                        },
                                    ))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.write_variable(step, index, &source, window, cx);
                                    })),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new(("variable-remove", index))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::X)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(StepForm::Define(variables)) =
                                            this.steps.get_mut(step)
                                        {
                                            variables.remove(index);
                                        }
                                        cx.notify();
                                    })),
                            )
                    })
                    .collect();
                let count = variables.len();
                v_flex()
                    .gap_1()
                    .children(lines)
                    .child(
                        h_flex().child(
                            Button::new("variable-add")
                                .ghost()
                                .small()
                                .icon(IconName::Plus)
                                .label("Add a variable")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let name = format!("variable{}", count + 1);
                                    let name = Self::input(&name, "Name", window, cx);
                                    if let Some(StepForm::Define(variables)) =
                                        this.steps.get_mut(step)
                                    {
                                        variables.push((name, "".into()));
                                    }
                                    cx.notify();
                                })),
                        ),
                    )
                    .into_any_element()
            }
        }
    }

    fn write_variable(
        &self,
        step: usize,
        index: usize,
        source: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = FormulaPlace {
            library: self.library.clone(),
            database: self.place.database,
            names: self.names_before(step, index, cx),
        };
        let form = cx.weak_entity();
        let done = Rc::new(move |new: Arc<str>, _: &mut Window, cx: &mut App| {
            // An error here means the window was closed.
            form.update(cx, |this, cx| {
                if let Some(StepForm::Define(variables)) = this.steps.get_mut(step)
                    && let Some((_, formula)) = variables.get_mut(index)
                {
                    *formula = new;
                }
                cx.notify();
            })
            .ok();
        });
        open_formula(place, source, done, window, cx);
    }

    /// Changes the order or number of steps. Their fields know the steps by
    /// number, so they are made again.
    fn rearrange(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<Step>),
    ) {
        let mut steps = self.button(cx).steps;
        change(&mut steps);
        self.steps = steps
            .iter()
            .map(|step| Self::step(step, window, cx))
            .collect();
        cx.notify();
    }
}

const fn step_icon(kind: StepType) -> &'static str {
    match kind {
        StepType::Insert => "list",
        StepType::Add => "file-plus",
        StepType::Edit => "pencil",
        StepType::Confirm => "circle-question-mark",
        StepType::Open => "arrow-up-right",
        StepType::Archive => "archive",
        StepType::Notify => "bell",
        StepType::Define => "variable",
    }
}

impl Render for ButtonForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, border, radius) = (theme.muted_foreground, theme.border, theme.radius);
        let count = self.steps.len();
        let kinds: Vec<_> = self
            .steps
            .iter()
            .map(|step| Self::read_step(step, cx).kind())
            .collect();
        let steps: Vec<_> =
            kinds
                .into_iter()
                .enumerate()
                .map(|(index, kind)| {
                    let button = |id: &'static str, icon: IconName, hint: &'static str| {
                        Button::new(id).ghost().xsmall().icon(icon).tooltip(hint)
                    };
                    let body = self.body(index, cx);
                    v_flex()
                        .id(("step", index))
                        .debug_selector(|| format!("step-{index}"))
                        .p_2()
                        .gap_1p5()
                        .rounded(radius)
                        .border_1()
                        .border_color(border)
                        .child(
                            h_flex()
                                .gap_1p5()
                                .child(symbol(step_icon(kind), 0.9, muted))
                                .child(
                                    div()
                                        .flex_1()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(kind.label()),
                                )
                                .when(index > 0, |row| {
                                    row.child(
                                        button("up", IconName::ArrowUp, "Do this earlier")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.rearrange(window, cx, |steps| {
                                                    steps.swap(index - 1, index);
                                                });
                                            })),
                                    )
                                })
                                .when(index + 1 < count, |row| {
                                    row.child(
                                        button("down", IconName::ArrowDown, "Do this later")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.rearrange(window, cx, |steps| {
                                                    steps.swap(index, index + 1);
                                                });
                                            })),
                                    )
                                })
                                .child(
                                    button("remove", IconName::Trash, "Remove this step").on_click(
                                        cx.listener(move |this, _, window, cx| {
                                            this.rearrange(window, cx, |steps| {
                                                steps.remove(index);
                                            });
                                        }),
                                    ),
                                ),
                        )
                        .child(body)
                })
                .collect();
        let form = cx.weak_entity();
        let place = self.place.kind;
        let hint = match place {
            ButtonKind::Block | ButtonKind::Property => {
                "Add what should happen when the button is clicked."
            }
            ButtonKind::Automation => "Add what should happen.",
        };
        v_flex()
            .gap_2()
            .text_sm()
            .children(match place {
                ButtonKind::Block | ButtonKind::Property => Some(self.name_box()),
                // Its form shows the name at the top.
                ButtonKind::Automation => None,
            })
            .when(count == 0, |area| {
                area.child(div().text_color(muted).child(hint))
            })
            .children(steps)
            .child(
                h_flex().child(
                    Button::new("add-step")
                        .small()
                        .icon(IconName::Plus)
                        .label("Add a step")
                        .dropdown_menu(move |menu, _, _| {
                            let kinds = StepType::ALL.into_iter();
                            kinds
                                .filter(|kind| place.can(*kind))
                                .fold(menu, |menu, kind| {
                                    menu.item(
                                        PopupMenuItem::new(kind.label())
                                            .icon(menu_icon(step_icon(kind)))
                                            .on_click(act(
                                                &form,
                                                move |this: &mut Self, window, cx| {
                                                    let step = Step::new(kind);
                                                    let step = Self::step(&step, window, cx);
                                                    this.steps.push(step);
                                                    cx.notify();
                                                },
                                            )),
                                    )
                                })
                        }),
                ),
            )
    }
}
