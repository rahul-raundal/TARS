//! Settings that have a panel of their own or depend on the kind of property:
//! relations, rollups, formulas, buttons, colours, sub-items, dependencies and
//! templates.

use std::{rc::Rc, sync::Arc};

use gpui::{
    App, ClickEvent, Context, Div, Entity, Pixels, Point, SharedString, Subscription, Window, div,
    prelude::*,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::InputState,
    menu::PopupMenuItem,
    switch::Switch,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{Color, PageId, PropertyId};
use tars_data::{
    CalendarSpan, ColorRule, DateFormat, Filter, FilterGroup, Formula, Layout, Nesting, OpenIn,
    Property, PropertyKind, PropertyType, Relation, Rollup, RollupHow, Rule, Scale, Schema, Shift,
    View,
};

use super::{
    DatabaseView, act,
    filters::{FilterChanged, FilterForm, can_filter},
    formula::{FormulaPlace, open_formula},
    menus::icon,
    panels::{Panel, colors, labels, row, select, title},
};
use crate::{
    automation_form::open_repeat,
    button_form::{ButtonKind, ButtonPlace, open_button_form},
    library::databases::{NewRow, Template},
};

/// The form of each colour rule.
pub(super) type RuleForms = Vec<(Entity<FilterForm>, Subscription)>;

/// The properties of some kinds, to choose one.
fn choices(
    schema: &Schema,
    fits: impl Fn(&Property) -> bool,
) -> Vec<(SharedString, Option<PropertyId>)> {
    let properties = schema.live().filter(|property| fits(property));
    properties
        .map(|property| (property.name.clone().into(), Some(property.id)))
        .collect()
}

fn is_date(property: &Property) -> bool {
    property.kind.acts_as().is_date()
}

/// A setting that is on or off.
pub(super) fn toggle(
    id: &'static str,
    label: impl Into<SharedString>,
    is_on: bool,
    cx: &Context<DatabaseView>,
    change: impl Fn(&mut DatabaseView, bool, &mut Context<DatabaseView>) + 'static,
) -> Div {
    row().child(label.into()).child(
        Switch::new(id)
            .small()
            .checked(is_on)
            .on_click(cx.listener(move |this, is_on: &bool, _, cx| change(this, *is_on, cx))),
    )
}

impl DatabaseView {
    // Relations

    fn change_relation(
        &self,
        id: PropertyId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Relation, &mut bool),
    ) {
        let schema = self.schema(cx);
        let property = schema.as_ref().and_then(|schema| schema.property(id));
        let Some(old) = property.and_then(|property| property.kind.relation()) else {
            return;
        };
        let mut new = old.clone();
        let mut both_ways = old.other.is_some_and(|other| other != id);
        change(&mut new, &mut both_ways);
        let Some(target) = new.database else {
            return;
        };
        let page = self.page;
        self.library.update(cx, |library, cx| {
            library.set_relation(page, id, target, both_ways, new.one, cx);
            // Its rows are needed for their titles.
            library.load_rows(page, cx);
        });
    }

    pub(super) fn relation_settings(
        &self,
        panel: Div,
        id: PropertyId,
        relation: &Relation,
        cx: &mut Context<Self>,
    ) -> Div {
        let library = self.library.read(cx);
        let own = library.source_of(self.page);
        let mut databases: Vec<(SharedString, Option<PageId>)> =
            vec![("This database".into(), Some(own))];
        let others = library.databases_titled("").into_iter();
        databases.extend(others.filter(|note| note.id != own).map(|note| {
            let name = SharedString::from(note.display_title().to_owned());
            (name, Some(note.id))
        }));
        let panel = panel.child(row().child("Related to").child(select(
            "relation-to",
            &relation.database,
            databases,
            cx,
            move |this: &mut Self, database, _, cx| {
                this.change_relation(id, cx, |relation, both_ways| {
                    if relation.database != database {
                        relation.database = database;
                        *both_ways = false;
                    }
                });
            },
        )));
        let Some(target) = relation.database else {
            return panel;
        };
        let name = if target == own {
            "this database as a second property".into()
        } else {
            library.title(target).unwrap_or_default()
        };
        let both_ways = relation.other.is_some_and(|other| other != id);
        panel
            .child(row().child("Limit").child(select(
                "relation-limit",
                &relation.one,
                vec![("No limit".into(), false), ("1 page".into(), true)],
                cx,
                move |this: &mut Self, one, _, cx| {
                    this.change_relation(id, cx, |relation, _| relation.one = one);
                },
            )))
            .child(toggle(
                "relation-both",
                format!("Show on {name}"),
                both_ways,
                cx,
                move |this, is_on, cx| {
                    this.change_relation(id, cx, |_, both_ways| *both_ways = is_on);
                },
            ))
    }

    // Rollups

    fn change_rollup(
        &self,
        id: PropertyId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Rollup),
    ) {
        self.change_property(id, cx, |property| {
            if let PropertyKind::Rollup(rollup) = &mut property.kind {
                change(rollup);
            }
        });
    }

    pub(super) fn rollup_settings(
        &self,
        panel: Div,
        id: PropertyId,
        rollup: &Rollup,
        full: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(schema) = self.schema(cx) else {
            return panel;
        };
        let relations = choices(&schema, |property| {
            let relation = property.kind.relation();
            relation.is_some_and(|relation| relation.database.is_some())
        });
        if relations.is_empty() {
            let muted = cx.theme().muted_foreground;
            return panel.child(
                div()
                    .py_1()
                    .text_color(muted)
                    .child("Add a relation first. A rollup shows something about its pages."),
            );
        }
        let panel = panel.child(row().child("Relation").child(select(
            "rollup-relation",
            &rollup.relation,
            relations,
            cx,
            move |this: &mut Self, relation, _, cx| {
                this.change_rollup(id, cx, |rollup| {
                    rollup.relation = relation;
                    rollup.property = None;
                    rollup.how = RollupHow::Original;
                });
            },
        )));
        let target = rollup
            .relation
            .and_then(|relation| schema.property(relation)?.kind.relation()?.database);
        let Some(target) = target.and_then(|target| self.library.read(cx).schema(target)) else {
            return panel;
        };
        // A rollup can't show another rollup.
        let properties = choices(target, |property| {
            !matches!(
                property.kind.kind(),
                PropertyType::Rollup | PropertyType::Button
            )
        });
        let kind = rollup
            .property
            .and_then(|property| Some(target.property(property)?.kind.acts_as()));
        let panel = panel.child(row().child("Property").child(select(
            "rollup-property",
            &rollup.property,
            properties,
            cx,
            move |this: &mut Self, property, _, cx| {
                this.change_rollup(id, cx, |rollup| {
                    rollup.property = property;
                    rollup.how = RollupHow::Original;
                });
            },
        )));
        let Some(kind) = kind else {
            return panel;
        };
        let panel = panel.child(row().child("Calculate").child(select(
            "rollup-how",
            &rollup.how,
            labels(RollupHow::for_type(kind), RollupHow::label),
            cx,
            move |this: &mut Self, how, _, cx| {
                this.change_rollup(id, cx, |rollup| rollup.how = how);
            },
        )));
        if rollup.is_percent() {
            return panel;
        }
        let result = rollup.how.result(kind);
        self.result_settings(panel, id, Some(result), rollup.dates, full, cx)
    }

    /// How the results of a rollup or formula are written.
    fn result_settings(
        &self,
        panel: Div,
        id: PropertyId,
        result: Option<PropertyType>,
        dates: DateFormat,
        full: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let schema = self.schema(cx);
        let property = schema.as_ref().and_then(|schema| schema.property(id));
        let format = property.and_then(|property| property.kind.number_format());
        match (result, format) {
            (Some(PropertyType::Number), Some(format)) => {
                self.number_settings(panel, id, *format, full, cx)
            }
            (Some(PropertyType::Date), _) => self.date_settings(panel, id, dates, cx),
            _ => panel,
        }
    }

    // Formulas and buttons

    pub(super) fn formula_settings(
        &self,
        panel: Div,
        id: PropertyId,
        formula: &Formula,
        full: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = self.library.read(cx).shown_formula(&formula.source);
        let muted = cx.theme().muted_foreground;
        let mono = cx.theme().mono_font_family.clone();
        let panel = panel
            .when(!shown.is_empty(), |panel| {
                panel.child(
                    div()
                        .px_1()
                        .py_1()
                        .max_h_24()
                        .overflow_hidden()
                        .font_family(mono)
                        .text_xs()
                        .text_color(muted)
                        .child(shown),
                )
            })
            .child(
                Button::new("edit-formula")
                    .small()
                    .icon(icon("sigma"))
                    .label("Edit formula")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.write_formula(id, window, cx);
                    })),
            );
        self.result_settings(panel, id, formula.result, formula.dates, full, cx)
    }

    pub(super) fn write_formula(
        &mut self,
        id: PropertyId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_popup(window, cx);
        let schema = self.schema(cx);
        let property = schema.as_ref().and_then(|schema| schema.property(id));
        let Some(PropertyKind::Formula(formula)) = property.map(|property| &property.kind) else {
            return;
        };
        let place = FormulaPlace {
            library: self.library.clone(),
            database: Some(self.page),
            names: Vec::new(),
        };
        let view = cx.weak_entity();
        let done = Rc::new(move |source: Arc<str>, _: &mut Window, cx: &mut App| {
            // An error here means the view was closed.
            view.update(cx, |this, cx| {
                this.change_property(id, cx, |property| {
                    if let PropertyKind::Formula(formula) = &mut property.kind {
                        formula.source = source;
                    }
                });
            })
            .ok();
        });
        open_formula(place, &formula.source, done, window, cx);
    }

    pub(super) fn button_settings(
        &self,
        panel: Div,
        id: PropertyId,
        button: &tars_data::Button,
        cx: &mut Context<Self>,
    ) -> Div {
        let muted = cx.theme().muted_foreground;
        let count = button.steps.len();
        let text = match count {
            0 => "It does nothing yet.".into(),
            1 => "It does one thing.".into(),
            _ => format!("It does {count} things."),
        };
        panel
            .child(div().px_1().text_color(muted).child(text))
            .child(
                Button::new("edit-button")
                    .small()
                    .icon(icon("square-mouse-pointer"))
                    .label("Edit button")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.edit_button(id, window, cx);
                    })),
            )
    }

    fn edit_button(&mut self, id: PropertyId, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popup(window, cx);
        let schema = self.schema(cx);
        let property = schema.as_ref().and_then(|schema| schema.property(id));
        let Some(PropertyKind::Button(button)) = property.map(|property| &property.kind) else {
            return;
        };
        let place = ButtonPlace {
            database: Some(self.library.read(cx).source_of(self.page)),
            kind: ButtonKind::Property,
        };
        let view = cx.weak_entity();
        let done = Rc::new(
            move |new: tars_data::Button, _: &mut Window, cx: &mut App| {
                // An error here means the view was closed.
                view.update(cx, |this, cx| {
                    this.change_property(id, cx, |property| {
                        property.kind = PropertyKind::Button(new);
                    });
                })
                .ok();
            },
        );
        open_button_form(self.library.clone(), place, button, done, window, cx);
    }

    // Filters inside each other

    pub(super) fn open_advanced(
        &mut self,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let schema = self.schema(cx);
        let Some((schema, view)) = schema
            .as_ref()
            .and_then(|schema| Some((schema, schema.view(self.view)?)))
        else {
            return;
        };
        let mut group = view.advanced.clone();
        if group.rules.is_empty()
            && let Some(first) = schema.live().find(|property| can_filter(property))
        {
            group.rules.push(Rule::One(Filter::new(first)));
        }
        let (library, page) = (self.library.clone(), self.page);
        let form = cx.new(|_| FilterForm::new(library, page, group));
        let changes = cx.subscribe(&form, |this, _, event, cx| {
            let FilterChanged(group) = event;
            let group = group.clone();
            this.change_view(cx, |view| view.advanced = group);
        });
        self.open_panel(
            Panel::Advanced {
                form,
                _changes: changes,
            },
            place,
            window,
            cx,
        );
    }

    // Colours

    pub(super) fn open_colors(
        &mut self,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let forms = self.rule_forms(cx);
        self.open_panel(Panel::Colors(forms), place, window, cx);
    }

    fn rule_forms(&self, cx: &mut Context<Self>) -> RuleForms {
        let schema = self.schema(cx);
        let view = schema.as_ref().and_then(|schema| schema.view(self.view));
        let rules = view.map(|view| view.colors.clone()).unwrap_or_default();
        let forms = rules.into_iter().enumerate().map(|(index, rule)| {
            let (library, page) = (self.library.clone(), self.page);
            let form = cx.new(|_| FilterForm::one(library, page, rule.filter));
            let changes = cx.subscribe(&form, move |this, _, event, cx| {
                let FilterChanged(FilterGroup { rules, .. }) = event;
                if let Some(Rule::One(filter)) = rules.first() {
                    let filter = filter.clone();
                    this.change_rule(index, cx, |rule| rule.filter = filter);
                }
            });
            (form, changes)
        });
        forms.collect()
    }

    fn change_rule(
        &self,
        index: usize,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ColorRule),
    ) {
        self.change_view(cx, |view| {
            if let Some(rule) = view.colors.get_mut(index) {
                change(rule);
            }
        });
    }

    /// Changes which rules there are, and shows them again.
    fn change_rules(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Vec<ColorRule>)) {
        self.change_view(cx, |view| change(&mut view.colors));
        let new = self.rule_forms(cx);
        if let Some(super::Popup::Panel {
            panel: Panel::Colors(forms),
            ..
        }) = &mut self.popup
        {
            *forms = new;
        }
        cx.notify();
    }

    pub(super) fn colors_panel(
        &self,
        schema: &Schema,
        view: &View,
        forms: &RuleForms,
        cx: &mut Context<Self>,
    ) -> Div {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let mut cells = choices(schema, |_| true);
        cells.insert(0, ("Whole row".into(), None));
        let rules = view.colors.iter().zip(forms).enumerate();
        let rules: Vec<_> = rules
            .map(|(index, (rule, (form, _)))| {
                v_flex()
                    .id(("rule", index))
                    .gap_1()
                    .pb_2()
                    .mb_1()
                    .border_b_1()
                    .border_color(border)
                    .child(form.clone())
                    .child(
                        row()
                            .child(select(
                                ("rule-cell", index),
                                &rule.cell,
                                cells.clone(),
                                cx,
                                move |this: &mut Self, cell, _, cx| {
                                    this.change_rule(index, cx, |rule| rule.cell = cell);
                                },
                            ))
                            .child(select(
                                ("rule-color", index),
                                &rule.color,
                                colors(),
                                cx,
                                move |this: &mut Self, color, _, cx| {
                                    this.change_rule(index, cx, |rule| rule.color = color);
                                },
                            ))
                            .child(div().flex_1())
                            .child(
                                Button::new(("rule-delete", index))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Trash)
                                    .tooltip("Remove this rule")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.change_rules(cx, |rules| {
                                            if index < rules.len() {
                                                rules.remove(index);
                                            }
                                        });
                                    })),
                            ),
                    )
            })
            .collect();
        v_flex()
            .gap_1()
            .child(title("Colour rows by a rule", cx))
            .when(rules.is_empty(), |panel| {
                panel.child(
                    div()
                        .px_1()
                        .text_color(muted)
                        .child("If a rule fits, the row or one of its cells gets a colour."),
                )
            })
            .children(rules)
            .child(
                Button::new("add-rule")
                    .ghost()
                    .small()
                    .icon(IconName::Plus)
                    .label("Add a rule")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let schema = this.schema(cx);
                        let first = schema
                            .as_ref()
                            .and_then(|schema| schema.live().find(|one| can_filter(one)));
                        if let Some(filter) = first.map(Filter::new) {
                            this.change_rules(cx, |rules| {
                                rules.push(ColorRule {
                                    filter,
                                    color: Color::Yellow,
                                    cell: None,
                                });
                            });
                        }
                    })),
            )
    }

    // Sub-items and dependencies

    pub(super) fn sub_items_panel(
        &self,
        schema: &Schema,
        view: &View,
        cx: &mut Context<Self>,
    ) -> Div {
        let access = self.access(cx);
        let source = self.library.read(cx).source_of(self.page);
        let is_on = schema.sub_items().is_some();
        let muted = cx.theme().muted_foreground;
        v_flex()
            .gap_1()
            .when(access.properties, |panel| {
                panel.child(toggle(
                    "sub-items",
                    "Sub-items",
                    is_on,
                    cx,
                    move |this, is_on, cx| {
                        this.change_schema(cx, |schema| {
                            if is_on {
                                schema.turn_on_sub_items(source);
                            } else {
                                schema.sub_items = None;
                            }
                        });
                    },
                ))
            })
            .child(
                div()
                    .px_1()
                    .pb_1()
                    .text_xs()
                    .text_color(muted)
                    .child("Rows can have other rows under them."),
            )
            .when(is_on, |panel| {
                panel.child(row().child("Show").child(select(
                    "nesting",
                    &view.nesting,
                    labels(Nesting::ALL, Nesting::label),
                    cx,
                    |this: &mut Self, nesting, _, cx| {
                        this.change_view(cx, |view| view.nesting = nesting);
                    },
                )))
            })
    }

    pub(super) fn dependencies_panel(&self, schema: &Schema, cx: &mut Context<Self>) -> Div {
        let source = self.library.read(cx).source_of(self.page);
        let now = schema.dependencies();
        let muted = cx.theme().muted_foreground;
        let panel = v_flex()
            .gap_1()
            .child(toggle(
                "dependencies",
                "Dependencies",
                now.is_some(),
                cx,
                move |this, is_on, cx| {
                    this.change_schema(cx, |schema| {
                        if is_on {
                            schema.turn_on_dependencies(source);
                        } else {
                            schema.dependencies = None;
                        }
                    });
                },
            ))
            .child(
                div()
                    .px_1()
                    .pb_1()
                    .text_xs()
                    .text_color(muted)
                    .child("Rows can wait for others, and their dates can move along."),
            );
        let Some(now) = now else {
            return panel;
        };
        let dates = choices(schema, |property| {
            property.kind.kind() == PropertyType::Date
        });
        let shifts = labels(Shift::ALL, Shift::label);
        panel
            .child(row().child("Date").child(select(
                "dependency-date",
                &Some(now.date),
                dates,
                cx,
                |this: &mut Self, date, _, cx| {
                    this.change_schema(cx, |schema| {
                        if let (Some(dependencies), Some(date)) = (&mut schema.dependencies, date) {
                            dependencies.date = date;
                        }
                    });
                },
            )))
            .child(title("When a date changes", cx).pt_1())
            .child(select(
                "dependency-shift",
                &now.shift,
                shifts,
                cx,
                |this: &mut Self, shift, _, cx| {
                    this.change_schema(cx, |schema| {
                        if let Some(dependencies) = &mut schema.dependencies {
                            dependencies.shift = shift;
                        }
                    });
                },
            ))
            .child(toggle(
                "avoid-weekends",
                "Avoid weekends",
                now.avoid_weekends,
                cx,
                |this, is_on, cx| {
                    this.change_schema(cx, |schema| {
                        if let Some(dependencies) = &mut schema.dependencies {
                            dependencies.avoid_weekends = is_on;
                        }
                    });
                },
            ))
    }

    // Layouts with dates

    /// Settings that only one layout has.
    pub(super) fn date_layout_settings(
        &self,
        panel: Div,
        schema: &Schema,
        view: &View,
        cx: &mut Context<Self>,
    ) -> Div {
        let dates = choices(schema, is_date);
        match view.layout {
            Layout::Calendar => {
                let shown = schema.date_or_first(view.calendar.date);
                let shown = shown.map(|property| property.id);
                panel
                    .child(row().child("Show by").child(select(
                        "calendar-by",
                        &shown,
                        dates,
                        cx,
                        |this: &mut Self, date, _, cx| {
                            this.change_view(cx, |view| view.calendar.date = date);
                        },
                    )))
                    .child(row().child("Show as").child(select(
                        "calendar-span",
                        &view.calendar.span,
                        labels(CalendarSpan::ALL, CalendarSpan::label),
                        cx,
                        |this: &mut Self, span, _, cx| {
                            this.change_view(cx, |view| view.calendar.span = span);
                        },
                    )))
                    .child(toggle(
                        "calendar-weekends",
                        "Show weekends",
                        view.calendar.weekends,
                        cx,
                        |this, is_on, cx| {
                            this.change_view(cx, |view| view.calendar.weekends = is_on);
                        },
                    ))
            }
            Layout::Timeline => {
                let start = schema.date_or_first(view.timeline.start);
                let start = start.map(|property| property.id);
                let mut ends = dates.clone();
                ends.retain(|(_, id)| *id != start);
                ends.insert(0, ("The same date".into(), None));
                panel
                    .child(row().child("Starts at").child(select(
                        "timeline-start",
                        &start,
                        dates,
                        cx,
                        |this: &mut Self, start, _, cx| {
                            this.change_view(cx, |view| {
                                view.timeline.start = start;
                                if view.timeline.end == start {
                                    view.timeline.end = None;
                                }
                            });
                        },
                    )))
                    .child(row().child("Ends at").child(select(
                        "timeline-end",
                        &view.timeline.end,
                        ends,
                        cx,
                        |this: &mut Self, end, _, cx| {
                            this.change_view(cx, |view| view.timeline.end = end);
                        },
                    )))
                    .child(row().child("Scale").child(select(
                        "timeline-scale",
                        &view.timeline.scale,
                        labels(Scale::ALL, Scale::label),
                        cx,
                        |this: &mut Self, scale, _, cx| {
                            this.change_view(cx, |view| view.timeline.scale = scale);
                        },
                    )))
                    .child(toggle(
                        "timeline-table",
                        "Show the table",
                        view.timeline.table,
                        cx,
                        |this, is_on, cx| {
                            this.change_view(cx, |view| view.timeline.table = is_on);
                        },
                    ))
            }
            Layout::Table
            | Layout::Board
            | Layout::List
            | Layout::Gallery
            | Layout::Chart
            | Layout::Form => panel,
        }
    }

    // Templates

    fn template_names(&self, cx: &App) -> Vec<(PageId, SharedString)> {
        let library = self.library.read(cx);
        let templates = library.templates(self.page).into_iter();
        templates
            .map(|page| {
                let note = library.note(page);
                let name = note.map_or("Untitled", |note| note.display_title());
                (page, SharedString::from(name.to_owned()))
            })
            .collect()
    }

    pub(super) fn template_menu(
        &mut self,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = event.position();
        let templates = self.template_names(cx);
        let access = self.access(cx);
        let schema = self.schema(cx);
        let usual = schema.as_ref().and_then(|schema| schema.template);
        let repeating: Vec<_> = schema
            .iter()
            .flat_map(|schema| schema.repeats.iter().map(|one| one.template))
            .collect();
        let only_here = schema
            .as_ref()
            .and_then(|schema| schema.view(self.view)?.template);
        let view = cx.weak_entity();
        self.open_menu(place, window, cx, |menu, window, cx| {
            let menu = menu.label("New page from a template");
            let menu = templates.iter().fold(menu, |menu, (page, name)| {
                let page = *page;
                menu.item(
                    PopupMenuItem::new(name.clone())
                        .icon(icon("layout-template"))
                        .on_click(act(&view, move |this: &mut Self, window, cx| {
                            this.add_from(Template::Is(page), window, cx);
                        })),
                )
            });
            let menu = menu
                .item(
                    PopupMenuItem::new("Empty page")
                        .icon(icon("file"))
                        .on_click(act(&view, |this: &mut Self, window, cx| {
                            this.add_from(Template::Blank, window, cx);
                        })),
                )
                .separator()
                .item(
                    PopupMenuItem::new("New template")
                        .icon(icon("plus"))
                        .on_click(act(&view, |this: &mut Self, window, cx| {
                            let page = this.page;
                            let new = this
                                .library
                                .update(cx, |library, cx| library.add_template(page, None, cx));
                            if let Some(new) = new {
                                this.open_row(new, OpenIn::Center, window, cx);
                            }
                        })),
                );
            if templates.is_empty() {
                return menu;
            }
            let (all, weak) = (templates.clone(), view.clone());
            let menu = menu.submenu_with_icon(
                Some(icon("pencil")),
                "Edit template",
                window,
                cx,
                move |menu, _, _| {
                    all.iter().fold(menu, |menu, (page, name)| {
                        let page = *page;
                        menu.item(PopupMenuItem::new(name.clone()).on_click(act(
                            &weak,
                            move |this: &mut Self, window, cx| {
                                this.open_row(page, OpenIn::Center, window, cx);
                            },
                        )))
                    })
                },
            );
            let (all, weak) = (templates.clone(), view.clone());
            let can_repeat = access.properties;
            let menu = menu.submenu_with_icon(
                Some(icon("repeat")),
                "Repeat template",
                window,
                cx,
                move |menu, _, _| {
                    all.iter().fold(menu, |menu, (page, name)| {
                        let page = *page;
                        let is_on = repeating.contains(&page);
                        menu.item(
                            PopupMenuItem::new(name.clone())
                                .checked(is_on)
                                .disabled(!can_repeat)
                                .on_click(act(&weak, move |this: &mut Self, window, cx| {
                                    let database = this.library.read(cx).source_of(this.page);
                                    open_repeat(this.library.clone(), database, page, window, cx);
                                })),
                        )
                    })
                },
            );
            let (all, weak) = (templates.clone(), view.clone());
            let menu = menu.submenu_with_icon(
                Some(icon("trash")),
                "Delete template",
                window,
                cx,
                move |menu, _, _| {
                    all.iter().fold(menu, |menu, (page, name)| {
                        let page = *page;
                        menu.item(
                            PopupMenuItem::new(name.clone())
                                .on_click(act(&weak, move |this: &mut Self, _, cx| {
                                    this.trash_rows(&[page], cx)
                                })),
                        )
                    })
                },
            );
            if !access.views {
                return menu;
            }
            // Which template new pages start with, everywhere or in this view.
            [
                ("Use for all new pages", usual, false),
                ("Use in this view", only_here, true),
            ]
            .into_iter()
            .fold(menu.separator(), |menu, (label, now, is_view)| {
                let (all, weak) = (templates.clone(), view.clone());
                menu.submenu_with_icon(Some(icon("star")), label, window, cx, move |menu, _, _| {
                    let none = if is_view { "The usual one" } else { "None" };
                    let all = all.iter().map(|(page, name)| (Some(*page), name.clone()));
                    let all = [(None, none.into())].into_iter().chain(all);
                    all.fold(menu, |menu, (page, name)| {
                        menu.item(PopupMenuItem::new(name).checked(now == page).on_click(act(
                            &weak,
                            move |this: &mut Self, _, cx| {
                                if is_view {
                                    this.change_view(cx, |view| view.template = page);
                                } else {
                                    this.change_schema(cx, |schema| schema.template = page);
                                }
                            },
                        )))
                    })
                })
            })
        });
    }

    fn add_from(&mut self, template: Template, window: &mut Window, cx: &mut Context<Self>) {
        let new = NewRow {
            template,
            ..NewRow::default()
        };
        if let Some(row) = self.add_row(new, cx) {
            self.open_row(row, self.open_in(cx), window, cx);
        }
    }
}
