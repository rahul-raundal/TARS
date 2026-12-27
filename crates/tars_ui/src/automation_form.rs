//! The windows where automations and repeating templates are set up.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, Entity, SharedString, Subscription, Window, div, prelude::*, px,
    rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    switch::Switch,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{AutomationId, PageId, PropertyId, parse_date, parse_time};
use tars_data::{Automation, FilterGroup, Repeat, RepeatUnit, RepeatingTemplate, Trigger, When};

use crate::{
    button_form::{ButtonForm, ButtonKind, ButtonPlace},
    database::{FilterChanged, FilterForm, act, labels, select},
    dates,
    library::Library,
};

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// What a trigger is called in a menu.
fn trigger_label(trigger: Trigger, properties: &[(PropertyId, SharedString)]) -> SharedString {
    match trigger {
        Trigger::Added => "A page is added".into(),
        Trigger::Edited(None) => "Any property is edited".into(),
        Trigger::Edited(Some(id)) => properties
            .iter()
            .find(|(property, _)| *property == id)
            .map_or_else(
                || "A deleted property is edited".into(),
                |(_, name)| format!("“{name}” is edited").into(),
            ),
    }
}

fn properties(library: &Library, database: PageId) -> Vec<(PropertyId, SharedString)> {
    let schema = library.schema(database);
    let live = schema.into_iter().flat_map(|schema| schema.live());
    live.filter(|property| !property.kind.kind().is_automatic())
        .map(|property| (property.id, property.name.to_string().into()))
        .collect()
}

fn line(label: &'static str) -> Div {
    h_flex()
        .min_h(rems(1.9))
        .gap_2()
        .child(div().flex_none().w(rems(6.)).child(label))
}

/// Cancel and the button that saves.
fn buttons(
    save: &'static str,
    on_save: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .justify_end()
        .gap_2()
        .child(
            Button::new("cancel-form")
                .label("Cancel")
                .on_click(|_, window, cx| window.close_dialog(cx)),
        )
        .child(
            Button::new("save-form")
                .primary()
                .label(save)
                .debug_selector(|| "save-automation".into())
                .on_click(move |_, window, cx| on_save(window, cx)),
        )
}

// How often

/// The fields that say how often something happens.
pub(crate) struct RepeatForm {
    unit: RepeatUnit,
    every: Entity<InputState>,
    days: Vec<i8>,
    start: Entity<InputState>,
    time: Entity<InputState>,
}

impl RepeatForm {
    fn new(repeat: &Repeat, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |text: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).default_value(text))
        };
        Self {
            unit: repeat.unit,
            every: field(repeat.every.to_string(), window, cx),
            days: repeat.days.clone(),
            start: field(dates::typed(repeat.start), window, cx),
            time: field(repeat.time.strftime("%H:%M").to_string(), window, cx),
        }
    }

    /// What the fields say, or what is wrong with them.
    fn repeat(&self, cx: &App) -> Result<Repeat, &'static str> {
        let text = |field: &Entity<InputState>| field.read(cx).value();
        let every = text(&self.every).trim().parse::<u32>().ok();
        let every = every.filter(|every| (1..=Repeat::MOST).contains(every));
        Ok(Repeat {
            unit: self.unit,
            every: every.ok_or("Type a number from 1 to 99.")?,
            days: match self.unit {
                RepeatUnit::Week => self.days.clone(),
                RepeatUnit::Day | RepeatUnit::Month | RepeatUnit::Year => Vec::new(),
            },
            start: parse_date(&text(&self.start), dates::today())
                .ok_or("The start is not a date.")?,
            time: parse_time(&text(&self.time)).ok_or("The time must look like 09:00.")?,
        })
    }
}

impl Render for RepeatForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let next = self
            .repeat(cx)
            .ok()
            .and_then(|repeat| repeat.next_after(dates::now_here()));
        let next = next.map(|next| {
            let time = next.time().strftime("%H:%M");
            format!("Next: {} at {time}", dates::typed(next.date()))
        });
        let days = WEEKDAYS.into_iter().zip(1_i8..).map(|(name, day)| {
            let is_on = self.days.contains(&day);
            Button::new(name)
                .xsmall()
                .label(name)
                .map(|button| {
                    if is_on {
                        button.primary()
                    } else {
                        button.ghost()
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if is_on {
                        this.days.retain(|one| *one != day);
                    } else {
                        this.days.push(day);
                    }
                    cx.notify();
                }))
        });
        v_flex()
            .gap_1()
            .text_sm()
            .child(
                line("Every")
                    .child(Input::new(&self.every).small().w(rems(4.)))
                    .child(select(
                        "repeat-unit",
                        &self.unit,
                        labels(RepeatUnit::ALL, RepeatUnit::label),
                        cx,
                        |this: &mut Self, unit, _, cx| {
                            this.unit = unit;
                            cx.notify();
                        },
                    )),
            )
            .when(self.unit == RepeatUnit::Week, |form| {
                form.child(line("On").child(h_flex().gap_0p5().children(days)))
            })
            .child(line("Starting").child(Input::new(&self.start).small().w(rems(9.))))
            .child(line("At").child(Input::new(&self.time).small().w(rems(5.))))
            .children(next.map(|next| div().text_color(cx.theme().muted_foreground).child(next)))
    }
}

/// Asks how often a template makes a page.
pub(crate) fn open_repeat(
    library: Entity<Library>,
    database: PageId,
    template: PageId,
    window: &mut Window,
    cx: &mut App,
) {
    let schema = library.read(cx).schema(database);
    let old = schema.and_then(|schema| {
        let mut repeats = schema.repeats.iter();
        repeats.find(|one| one.template == template).cloned()
    });
    let is_new = old.is_none();
    let repeat = old.map_or_else(|| Repeat::new(dates::today()), |old| old.repeat);
    let form = cx.new(|cx| RepeatForm::new(&repeat, window, cx));
    let set = move |repeat: Option<Repeat>, cx: &mut App| {
        library.update(cx, |library, cx| {
            library.change_schema(database, cx, |schema| {
                schema.repeats.retain(|one| one.template != template);
                schema
                    .repeats
                    .extend(repeat.map(|repeat| RepeatingTemplate { template, repeat }));
            });
        });
    };
    window.open_dialog(cx, move |dialog, _, cx| {
        let (form, set) = (form.clone(), set.clone());
        let problem = form.read(cx).repeat(cx).err();
        let danger = cx.theme().danger;
        let stop = set.clone();
        // Gives whether it could be saved.
        let save = {
            let form = form.clone();
            Rc::new(move |cx: &mut App| {
                let repeat = form.read(cx).repeat(cx).ok();
                let is_good = repeat.is_some();
                if is_good {
                    set(repeat, cx);
                }
                is_good
            })
        };
        dialog
            .title("Repeat This Template")
            .w(px(420.))
            .on_ok({
                let save = save.clone();
                move |_, _, cx| save(cx)
            })
            .child(
                v_flex()
                    .gap_2()
                    .child(form.clone())
                    .children(problem.map(|why| div().text_sm().text_color(danger).child(why)))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                "If Tars is closed at that time, the page is made the next time \
                                 it opens.",
                            ),
                    )
                    .when(!is_new, |area| {
                        area.child(
                            h_flex().child(
                                Button::new("stop-repeating")
                                    .small()
                                    .label("Stop Repeating")
                                    .on_click(move |_, window, cx| {
                                        stop(None, cx);
                                        window.close_dialog(cx);
                                    }),
                            ),
                        )
                    }),
            )
            .footer(buttons("Done", move |window, cx| {
                if save(cx) {
                    window.close_dialog(cx);
                }
            }))
    });
}

// Automations

/// The automations of one database.
struct AutomationList {
    library: Entity<Library>,
    database: PageId,
    _changes: Subscription,
}

pub(crate) fn open_automations(
    library: Entity<Library>,
    database: PageId,
    window: &mut Window,
    cx: &mut App,
) {
    let database = library.read(cx).source_of(database);
    let list = cx.new(|cx| AutomationList {
        _changes: cx.observe(&library, |_, _, cx| cx.notify()),
        library,
        database,
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog.title("Automations").w(px(520.)).child(list.clone())
    });
}

impl AutomationList {
    fn change(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Vec<Automation>)) {
        self.library.update(cx, |library, cx| {
            library.change_schema(self.database, cx, |schema| change(&mut schema.automations));
        });
    }

    fn row(
        &self,
        automation: &Automation,
        names: &[(PropertyId, SharedString)],
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let id = automation.id;
        let when: SharedString = match &automation.when {
            When::Every(repeat) => repeat.label().into(),
            When::Page { triggers, all } => {
                let triggers = triggers.iter().map(|one| trigger_label(*one, names));
                let word = if *all { " and " } else { " or " };
                triggers
                    .map(|one| one.to_string())
                    .collect::<Vec<_>>()
                    .join(word)
                    .into()
            }
        };
        let name: SharedString = if automation.name.is_empty() {
            "Automation".into()
        } else {
            automation.name.to_string().into()
        };
        let edited = automation.clone();
        let key = |what: &str| SharedString::from(format!("{what}-{id}"));
        h_flex()
            .py_1p5()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                Switch::new(key("is-on"))
                    .small()
                    .checked(automation.is_on)
                    .on_click(cx.listener(move |this, is_on: &bool, _, cx| {
                        let is_on = *is_on;
                        this.change(cx, |all| {
                            if let Some(one) = all.iter_mut().find(|one| one.id == id) {
                                one.is_on = is_on;
                            }
                        });
                    })),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(name))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(when),
                    ),
            )
            .child(
                Button::new(key("edit"))
                    .ghost()
                    .small()
                    .label("Edit")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        open_form(this.library.clone(), this.database, &edited, window, cx);
                    })),
            )
            .child(
                Button::new(key("delete"))
                    .ghost()
                    .small()
                    .icon(IconName::Trash)
                    .tooltip("Delete")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(cx, |all| all.retain(|one| one.id != id));
                    })),
            )
            .into_any_element()
    }
}

impl Render for AutomationList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library.read(cx);
        let names = properties(library, self.database);
        let schema = library.schema(self.database).cloned();
        let automations = schema.map(|schema| schema.automations.clone());
        let automations = automations.unwrap_or_default();
        let is_empty = automations.is_empty();
        let rows: Vec<_> = automations
            .iter()
            .map(|automation| self.row(automation, &names, cx))
            .collect();
        v_flex()
            .gap_2()
            .text_sm()
            .children(rows)
            .when(is_empty, |list| {
                list.child(div().text_color(cx.theme().muted_foreground).child(
                    "An automation changes pages by itself, when one is added or edited or at \
                     set times. It runs while Tars is open or in the tray.",
                ))
            })
            .child(
                h_flex().child(
                    Button::new("new-automation")
                        .small()
                        .icon(IconName::Plus)
                        .label("New Automation")
                        .debug_selector(|| "new-automation".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            let (library, database) = (this.library.clone(), this.database);
                            open_form(library, database, &Automation::new(), window, cx);
                        })),
                ),
            )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Starts {
    Page,
    Time,
}

/// One automation while it is changed.
struct AutomationForm {
    library: Entity<Library>,
    database: PageId,
    id: AutomationId,
    is_on: bool,
    starts: Starts,
    triggers: Vec<Trigger>,
    all: bool,
    filter: FilterGroup,
    filter_form: Entity<FilterForm>,
    repeat: Entity<RepeatForm>,
    /// Its name and steps, which are the same as those of a button.
    steps: Entity<ButtonForm>,
    _filter_changes: Subscription,
}

fn open_form(
    library: Entity<Library>,
    database: PageId,
    automation: &Automation,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| AutomationForm::new(library, database, automation, window, cx));
    let name = form.read(cx).steps.read(cx).label().clone();
    window.open_dialog(cx, move |dialog, window, _| {
        let form = form.clone();
        let height = window.viewport_size().height * 0.65;
        dialog
            .title("Automation")
            .w(px(640.))
            // Enter in a field must not close it.
            .on_ok(|_, _, _| false)
            .child(
                div()
                    .id("automation-form")
                    .max_h(height)
                    .overflow_y_scroll()
                    .child(form.clone()),
            )
            .footer(buttons("Done", move |window, cx| {
                let is_saved = form.update(cx, |form, cx| form.save(cx));
                if is_saved {
                    window.close_dialog(cx);
                }
            }))
    });
    name.update(cx, |name, cx| name.focus(window, cx));
}

impl AutomationForm {
    fn new(
        library: Entity<Library>,
        database: PageId,
        automation: &Automation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (starts, triggers, all, repeat) = match &automation.when {
            When::Page { triggers, all } => (
                Starts::Page,
                triggers.clone(),
                *all,
                Repeat::new(dates::today()),
            ),
            When::Every(repeat) => (Starts::Time, vec![Trigger::Added], false, repeat.clone()),
        };
        let filter = automation.filter.clone();
        let filter_form = cx.new(|_| FilterForm::new(library.clone(), database, filter.clone()));
        let button = tars_data::Button {
            label: automation.name.clone(),
            steps: automation.steps.clone(),
        };
        let place = Self::place(database, starts);
        Self {
            _filter_changes: cx.subscribe(&filter_form, |this, _, FilterChanged(new), _| {
                this.filter = new.clone();
            }),
            steps: cx.new(|cx| ButtonForm::new(library.clone(), place, &button, window, cx)),
            repeat: cx.new(|cx| RepeatForm::new(&repeat, window, cx)),
            library,
            database,
            id: automation.id,
            is_on: automation.is_on,
            starts,
            triggers,
            all,
            filter,
            filter_form,
        }
    }

    /// At set times there is no page that the steps could be about.
    fn place(database: PageId, starts: Starts) -> ButtonPlace {
        ButtonPlace {
            database: (starts == Starts::Page).then_some(database),
            kind: ButtonKind::Automation,
        }
    }

    /// Gives whether it could be saved.
    fn save(&self, cx: &mut Context<Self>) -> bool {
        let when = match self.starts {
            Starts::Page if self.triggers.is_empty() => return false,
            Starts::Page => When::Page {
                triggers: self.triggers.clone(),
                all: self.all,
            },
            Starts::Time => match self.repeat.read(cx).repeat(cx) {
                Ok(repeat) => When::Every(repeat),
                Err(_) => return false,
            },
        };
        let button = self.steps.read(cx).button(cx);
        let automation = Automation {
            id: self.id,
            name: button.label,
            is_on: self.is_on,
            when,
            filter: self.filter.clone(),
            steps: button.steps,
        };
        self.library.update(cx, |library, cx| {
            library.change_schema(self.database, cx, |schema| {
                let mut all = schema.automations.iter_mut();
                match all.find(|one| one.id == automation.id) {
                    Some(old) => *old = automation,
                    None => schema.automations.push(automation),
                }
            });
        });
        true
    }

    fn page_starts(&self, cx: &Context<Self>) -> AnyElement {
        let names = properties(self.library.read(cx), self.database);
        let rows: Vec<_> = self
            .triggers
            .iter()
            .enumerate()
            .map(|(index, trigger)| {
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(trigger_label(*trigger, &names)))
                    .child(
                        Button::new(("remove-trigger", index))
                            .ghost()
                            .xsmall()
                            .icon(IconName::X)
                            .tooltip("Remove")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.triggers.remove(index);
                                cx.notify();
                            })),
                    )
            })
            .collect();
        let form = cx.weak_entity();
        let used = self.triggers.clone();
        let several = self.triggers.len() > 1;
        v_flex()
            .gap_1()
            .children(rows)
            .when(several, |area| {
                area.child(line("Needs").child(select(
                    "needs-all",
                    &self.all,
                    vec![
                        ("Any of these".into(), false),
                        ("All of these".into(), true),
                    ],
                    cx,
                    |this: &mut Self, all, _, cx| {
                        this.all = all;
                        cx.notify();
                    },
                )))
            })
            .child(
                h_flex().child(
                    Button::new("add-trigger")
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .label("Add a trigger")
                        .dropdown_menu(move |menu, _, _| {
                            let each = names.iter().map(|(id, _)| Trigger::Edited(Some(*id)));
                            [Trigger::Added, Trigger::Edited(None)]
                                .into_iter()
                                .chain(each)
                                .filter(|trigger| !used.contains(trigger))
                                .fold(menu, |menu, trigger| {
                                    let label = trigger_label(trigger, &names);
                                    menu.item(PopupMenuItem::new(label).on_click(act(
                                        &form,
                                        move |this: &mut Self, _, cx| {
                                            this.triggers.push(trigger);
                                            cx.notify();
                                        },
                                    )))
                                })
                                .scrollable(true)
                        }),
                ),
            )
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child("Only for pages that fit. All of them without a filter."),
            )
            .child(self.filter_form.clone())
            .into_any_element()
    }
}

impl Render for AutomationForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let starts = match self.starts {
            Starts::Page => self.page_starts(cx),
            Starts::Time => self.repeat.clone().into_any_element(),
        };
        let heading = |text: &'static str| {
            div()
                .pt_1()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(text)
        };
        let problem = match self.starts {
            Starts::Page if self.triggers.is_empty() => Some("Add at least one trigger."),
            Starts::Page => None,
            Starts::Time => self.repeat.read(cx).repeat(cx).err(),
        };
        v_flex()
            .gap_2()
            .text_sm()
            .child(self.steps.read(cx).name_box())
            .child(heading("When"))
            .child(select(
                "starts",
                &self.starts,
                vec![
                    ("Something happens to a page".into(), Starts::Page),
                    ("At set times".into(), Starts::Time),
                ],
                cx,
                |this: &mut Self, starts, _, cx| {
                    this.starts = starts;
                    let place = Self::place(this.database, starts);
                    this.steps
                        .update(cx, |steps, cx| steps.set_place(place, cx));
                    cx.notify();
                },
            ))
            .child(starts)
            .children(problem.map(|why| div().text_color(cx.theme().danger).child(why)))
            .child(heading("Do"))
            .child(self.steps.clone())
    }
}
