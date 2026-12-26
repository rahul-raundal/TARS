//! Tests of calendars, timelines, charts, forms and what joins databases.

use gpui::{MouseDownEvent, MouseUpEvent, PlatformInput};
use jiff::{ToSpan as _, civil::Date};
use tars_data::{
    Button, ChartKind, ChartSpot, Condition, DateValue, Formula, Moment, PropertyKind, Rollup,
    RollupHow, SetCell, SetTo, Step, Total, days_between,
};

use super::*;

fn day(days: i64) -> Date {
    dates::today().checked_add(days.days()).unwrap()
}

fn between(from: i64, to: i64) -> Option<Value> {
    Some(Value::Date(DateValue {
        start: day(from).into(),
        end: Some(day(to).into()),
    }))
}

/// A name for the screen that is only known while the test runs.
fn name(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

impl Harness {
    fn wide(&mut self) {
        self.cx.simulate_resize(gpui::size(px(1700.), px(1000.)));
        self.settle();
    }

    fn row_titled(&self, title: &str) -> PageId {
        self.saved_note(title).id
    }

    fn date_of(&self, title: &str) -> Option<DateValue> {
        let row = self.row_titled(title);
        let id = self.property("Date");
        let view = self.database();
        view.read_with(&self.cx, |view, cx| {
            match view.row(row, cx)?.values.cells.get(&id)? {
                Value::Date(date) => Some(*date),
                _ => None,
            }
        })
    }

    /// What a cell shows, with everything that is worked out.
    fn shown_cell(&self, title: &str, property: &str) -> Option<String> {
        let row = self.row_titled(title);
        let schema = self.schema();
        let property = schema.live().find(|one| &*one.name == property).unwrap();
        let view = self.database();
        view.read_with(&self.cx, |view, cx| {
            let row = view.row(row, cx)?;
            let value = row.cell(property, &clock().zone)?.into_owned();
            Some(property.text(&value, dates::today()))
        })
    }

    fn is_shown(&mut self, name: &'static str) -> bool {
        self.cx.debug_bounds(name).is_some()
    }

    /// Moves the mouse with the button down, by some pixels.
    fn drag_by(&mut self, from: &'static str, by: f32) {
        let none = Modifiers::default();
        let from = self.cx.debug_bounds(from).unwrap().center();
        let left = Some(MouseButton::Left);
        let to = from + gpui::point(px(by), px(0.));
        self.cx.simulate_mouse_move(from, None, none);
        self.cx.simulate_mouse_down(from, MouseButton::Left, none);
        self.cx
            .simulate_mouse_move(from + (to - from) / 2., left, none);
        self.cx.simulate_mouse_move(to, left, none);
        self.cx.simulate_mouse_up(to, MouseButton::Left, none);
        self.settle();
    }
}

#[gpui::test]
async fn a_calendar_shows_rows_on_their_days_and_moves_them(cx: &mut TestAppContext) {
    let (mut window, _) = Harness::with_database(
        cx,
        Layout::Calendar,
        &[("Date", PropertyType::Date)],
        &[
            &[Some(text("Trip")), between(0, 1)],
            &[Some(text("Later")), None],
        ],
    )
    .await;
    window.wide();
    assert!(window.is_shown("on-day-Trip"));
    assert!(!window.is_shown("on-day-Later"));

    // To another day of the same month, at least one day away.
    let first = dates::today().first_of_month();
    let target = first.checked_add(14.days()).unwrap();
    window.drag("on-day-Trip", name(format!("day-{target}")));
    let moved = window.date_of("Trip").unwrap();
    assert!(moved.start.date == target || moved.last().date == target);
    assert_eq!(days_between(moved.start.date, moved.last().date), 1);

    // The button of a day makes a row there, which opens.
    let empty = first.checked_add(3.days()).unwrap();
    window.click(name(format!("add-{empty}")));
    window.wait_for_autosave();
    let note = window.note();
    assert!(note.read_with(&window.cx, |note, _| note.peek().is_some()));

    window.change(|view, _, cx| view.open_in(cx));
    let before = window.is_shown("on-day-Trip");
    assert!(before);
}

#[gpui::test]
async fn bars_of_a_timeline_move_and_push_what_waits_for_them(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Timeline,
        &[("Date", PropertyType::Date)],
        &[
            &[Some(text("Build")), between(1, 3)],
            &[Some(text("Test")), between(4, 5)],
            &[Some(text("Undated")), None],
        ],
    )
    .await;
    window.wide();
    window.update_library(|library, cx| {
        library.change_schema(page, cx, |schema| schema.turn_on_dependencies(page));
    });
    window.settle();
    // Drawing an arrow between them makes the second one wait.
    let build = window.row_titled("Build");
    let test = window.row_titled("Test");
    window.drag("link-Build", "track-Test");
    let blocked_by = window.property("Blocked by");
    let waits = window.database().read_with(&window.cx, |view, cx| {
        view.row(test, cx).unwrap().values.cells[&blocked_by].clone()
    });
    assert_eq!(waits, Value::Pages(vec![build]));

    // One day is 36 pixels wide at first.
    window.drag_by("bar-Build", 72.);
    let build = window.date_of("Build").unwrap();
    assert_eq!((build.start.date, build.last().date), (day(3), day(5)));
    let test = window.date_of("Test").unwrap();
    assert!(test.start.date > day(5), "{test:?}");
    assert_eq!(days_between(test.start.date, test.last().date), 1);

    window.drag_by("end-Build", 36.);
    assert_eq!(window.date_of("Build").unwrap().last().date, day(6));

    // The bars move out of sight and back.
    let before = window.cx.debug_bounds("bar-Build").unwrap().left();
    window.click("later");
    assert_ne!(
        window.cx.debug_bounds("bar-Build").map(|bar| bar.left()),
        Some(before)
    );
    window.click("earlier");
    let after = window.cx.debug_bounds("bar-Build").unwrap().left();
    assert!((after - before).abs() < px(1.));

    // A click in an empty line sets a date.
    window.click("track-Undated");
    assert!(window.date_of("Undated").is_some());
}

#[gpui::test]
async fn a_click_in_a_chart_shows_the_rows_behind_it(cx: &mut TestAppContext) {
    let (mut window, _) = Harness::with_database(
        cx,
        Layout::Chart,
        &[
            ("Status", PropertyType::Status),
            ("Cost", PropertyType::Number),
        ],
        &[
            &[Some(text("A")), None, Some(Value::Number(5.))],
            &[Some(text("B")), None, Some(Value::Number(7.))],
        ],
    )
    .await;
    window.wide();
    assert!(window.is_shown("chart-picture"));
    let cost = window.property("Cost");
    let shown = window.change(|view, _, cx| {
        view.change_view(cx, |view| view.chart.value = Some((cost, Total::Sum)));
        view.refresh(cx);
        view.shown.chart.clone().unwrap()
    });
    assert_eq!(shown.parts[0].sum(), 12.);
    let spot = ChartSpot::Part {
        part: 0,
        split: None,
    };
    window.change(move |view, _, cx| view.click_chart(spot, cx));
    assert!(window.is_shown("behind-A") && window.is_shown("behind-B"));
    window.click("close-rows");
    assert!(!window.is_shown("behind-A"));

    // Hiding the only group with rows leaves the others.
    let key = shown.parts[0].key.clone();
    window.change(|view, _, cx| view.toggle_part(&key, false, cx));
    let left = window.change(|view, _, _| view.shown.chart.clone().unwrap());
    assert_eq!(left.hidden.len(), 1);
    window.click("show-hidden");
    let all = window.change(|view, _, _| view.shown.chart.clone().unwrap());
    assert!(all.hidden.is_empty());
    for kind in ChartKind::ALL {
        window.change(|view, _, cx| {
            view.change_view(cx, |view| view.chart.kind = kind);
        });
        let has_drawing = window.change(|view, _, cx| view.chart_file(cx).is_some());
        assert!(has_drawing, "{kind:?}");
    }
}

#[gpui::test]
async fn a_form_adds_a_row_once_everything_needed_is_answered(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Form,
        &[
            ("Status", PropertyType::Status),
            ("Reason", PropertyType::Text),
            ("Hours", PropertyType::Number),
        ],
        &[],
    )
    .await;
    window.wide();
    let schema = window.schema();
    let status = schema.live().find(|one| &*one.name == "Status").unwrap();
    let done = status
        .kind
        .choices()
        .iter()
        .find(|choice| &*choice.name == "Done")
        .unwrap()
        .id;
    let (status, reason) = (status.id, window.property("Reason"));
    window.change(|view, _, cx| {
        view.change_form(cx, |form| {
            for question in &mut form.questions {
                question.required = question.property != status;
                if question.property == reason {
                    question.when = Some(Condition {
                        question: status,
                        any_of: vec![done],
                    });
                }
            }
        });
    });
    assert!(!window.is_shown("ask-Reason"));
    window.click("answer-Done");
    assert!(window.is_shown("ask-Reason"));

    window.click("submit");
    assert!(window.is_shown("problem-Name") && window.is_shown("problem-Reason"));
    window.click("field-Name");
    window.keys("N e w");
    window.click("field-Reason");
    window.keys("y");
    window.click("field-Hours");
    window.keys("x");
    window.click("submit");
    assert!(window.is_shown("problem-Hours"));
    window.keys("backspace");
    window.click("field-Hours");
    window.keys("ctrl-a 3");
    window.click("submit");
    assert!(window.is_shown("thanks"));
    window.wait_for_autosave();
    assert_eq!(
        window.saved_cell(page, "New", "Status").as_deref(),
        Some("Done")
    );
    assert_eq!(
        window.saved_cell(page, "New", "Reason").as_deref(),
        Some("y")
    );
    assert_eq!(
        window.saved_cell(page, "New", "Hours").as_deref(),
        Some("3")
    );

    // The questions themselves can be changed.
    window.click("ask-again");
    window.click("edit-form");
    window.click("remove-Reason");
    window.click("fill-form");
    window.click("answer-Done");
    assert!(!window.is_shown("ask-Reason"));
}

#[gpui::test]
async fn a_linked_database_shows_the_same_rows_in_its_own_way(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[("Cost", PropertyType::Number)],
        &[&[Some(text("A")), None], &[Some(text("B")), None]],
    )
    .await;
    window.write_note("Overview", "");
    window.wait_for_autosave();
    let overview = window.saved_note("Overview").id;
    window.update_library(|library, cx| library.link_database(overview, page, cx));
    window.settle();
    window.open_note("Projects");
    window.open_note("Overview");
    assert_eq!(window.rows(), [["A", "B"]]);
    // A filter here is not one there, but a new property is.
    let title = window.property("Name");
    window.change(|view, _, cx| {
        let schema = view.schema(cx).unwrap();
        let mut filter = Filter::new(schema.property(title).unwrap());
        filter.value = FilterValue::Text("A".into());
        view.change_view(cx, |view| view.filters.push(filter));
        view.change_schema(cx, |schema| schema.add_property(PropertyType::Checkbox));
        let new = NewRow {
            title: "A2".into(),
            ..NewRow::default()
        };
        view.add_row(new, cx);
    });
    assert_eq!(window.rows(), [["A", "A2"]]);
    window.open_note("Projects");
    assert_eq!(window.rows(), [["A", "B", "A2"]]);
    assert_eq!(window.schema().live().count(), 3);
}

#[gpui::test]
async fn relations_rollups_and_formulas_follow_the_other_database(cx: &mut TestAppContext) {
    let (mut window, tasks) = Harness::with_database(
        cx,
        Layout::Table,
        &[
            ("Hours", PropertyType::Number),
            ("Project", PropertyType::Relation),
        ],
        &[
            &[Some(text("Draw")), Some(Value::Number(2.)), None],
            &[Some(text("Paint")), Some(Value::Number(3.)), None],
        ],
    )
    .await;
    window.wide();
    window.write_note("Plans", "");
    window.wait_for_autosave();
    let plans = window.saved_note("Plans").id;
    let house = window.update_library(|library, cx| {
        library.turn_into_database(plans, Schema::new(Layout::Table), cx);
        let view = library.schema(plans).unwrap().views[0].id;
        let new = NewRow {
            title: "House".into(),
            ..NewRow::default()
        };
        library.add_row(plans, view, new, cx).unwrap()
    });
    window.open_note("Projects");
    let project = window.property("Project");
    window.update_library(|library, cx| {
        library.set_relation(tasks, project, plans, true, false, cx);
    });
    window.settle();
    let (draw, paint) = (window.row_titled("Draw"), window.row_titled("Paint"));
    window.change(|view, _, cx| {
        for row in [draw, paint] {
            view.edit(
                Edit::cell(row, project, Some(Value::Pages(vec![house]))),
                cx,
            );
        }
    });
    assert_eq!(
        window.shown_cell("Draw", "Project").as_deref(),
        Some("House")
    );

    // The other side has both, and adds up their hours.
    let hours = window.property("Hours");
    window.open_note("Plans");
    let schema = window.schema();
    let back = schema
        .live()
        .find(|one| {
            one.kind
                .relation()
                .is_some_and(|one| one.database == Some(tasks))
        })
        .unwrap()
        .id;
    window.change(|view, _, cx| {
        view.change_schema(cx, |schema| {
            let sum = schema.add_property(PropertyType::Rollup);
            let sum = schema.property_mut(sum).unwrap();
            sum.name = "Sum".into();
            if let PropertyKind::Rollup(rollup) = &mut sum.kind {
                *rollup = Rollup {
                    relation: Some(back),
                    property: Some(hours),
                    how: RollupHow::Total(Total::Sum),
                    ..rollup.clone()
                };
            }
            let double = schema.add_property(PropertyType::Formula);
            let double = schema.property_mut(double).unwrap();
            double.name = "Double".into();
            if let PropertyKind::Formula(formula) = &mut double.kind {
                *formula = Formula {
                    source: "2 * 21".into(),
                    ..formula.clone()
                };
            }
        });
    });
    assert_eq!(window.shown_cell("House", "Sum").as_deref(), Some("5"));
    assert_eq!(window.shown_cell("House", "Double").as_deref(), Some("42"));

    // Unlinking on this side also does so on the other one.
    window.change(|view, _, cx| {
        view.edit(Edit::cell(house, back, Some(Value::Pages(vec![draw]))), cx);
    });
    assert_eq!(window.shown_cell("House", "Sum").as_deref(), Some("2"));
    window.open_note("Projects");
    assert_eq!(window.shown_cell("Paint", "Project"), None);
}

#[gpui::test]
async fn a_relation_cell_finds_pages_by_typing(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[("Friend", PropertyType::Relation)],
        &[&[Some(text("Ann")), None], &[Some(text("Bob")), None]],
    )
    .await;
    window.wide();
    let friend = window.property("Friend");
    window.update_library(|library, cx| {
        library.set_relation(page, friend, page, false, false, cx);
    });
    window.settle();
    window.click("cell-Ann-Friend");
    window.keys("b o");
    window.keys("enter");
    window.keys("escape");
    assert_eq!(window.shown_cell("Ann", "Friend").as_deref(), Some("Bob"));
    window.keys("ctrl-z");
    assert_eq!(window.shown_cell("Ann", "Friend"), None);
}

#[gpui::test]
async fn sub_items_open_under_their_parent(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[],
        &[&[Some(text("Big"))], &[Some(text("Other"))]],
    )
    .await;
    window.update_library(|library, cx| {
        library.change_schema(page, cx, |schema| schema.turn_on_sub_items(page));
    });
    window.settle();
    let big = window.row_titled("Big");
    window.change(|view, window, cx| view.add_child(big, window, cx));
    window.keys("S m a l l enter");
    window.wait_for_autosave();
    // Only the parent is in the list itself.
    assert_eq!(window.rows(), [["Big", "Other"]]);
    assert!(window.is_shown("cell-Small-Name"));
    window.click(name(format!("toggle-row-{big}")));
    assert!(!window.is_shown("cell-Small-Name"));

    // Deleting the parent deletes what is under it, and undo brings it back.
    window.change(|view, _, cx| view.trash_rows(&[big], cx));
    assert!(window.saved_note("Small").deleted_at.is_some());
    window.keys("ctrl-z");
    assert!(window.saved_note("Small").deleted_at.is_none());
}

#[gpui::test]
async fn new_rows_start_like_their_template(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[("Cost", PropertyType::Number)],
        &[&[Some(text("A")), Some(Value::Number(9.))]],
    )
    .await;
    let first = window.row_titled("A");
    let template = window
        .update_library(|library, cx| library.add_template(page, Some(first), cx))
        .unwrap();
    window.settle();
    // It is not among the rows.
    assert_eq!(window.rows(), [["A"]]);
    window.change(|view, _, cx| {
        let new = NewRow {
            template: Template::Is(template),
            title: "B".into(),
            ..NewRow::default()
        };
        view.add_row(new, cx);
    });
    assert_eq!(window.rows(), [["A", "B"]]);
    assert_eq!(window.shown_cell("B", "Cost").as_deref(), Some("9"));
}

#[gpui::test]
async fn a_button_in_a_row_changes_the_row(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[
            ("Date", PropertyType::Date),
            ("Finish", PropertyType::Button),
        ],
        &[&[Some(text("A")), None, None]],
    )
    .await;
    window.wide();
    let (date, finish) = (window.property("Date"), window.property("Finish"));
    let steps = vec![Step::Edit {
        pages: tars_data::EditPages::This,
        set: vec![SetCell {
            property: date,
            to: SetTo::Formula("now()".into()),
        }],
    }];
    window.update_library(|library, cx| {
        library.change_schema(page, cx, |schema| {
            schema.property_mut(finish).unwrap().kind = PropertyKind::Button(Button {
                label: "Finish".into(),
                steps,
            });
        });
    });
    window.settle();
    let row = window.row_titled("A");
    window.click(name(format!("button-Finish-{row}")));
    window.settle();
    let date = window.date_of("A").unwrap();
    assert_eq!(date.start.date, dates::today());
    assert!(matches!(date.start, Moment { time: Some(_), .. }));
    // One press is one step back.
    window.change(|view, window, cx| view.focus.focus(window, cx));
    window.keys("ctrl-z");
    assert_eq!(window.date_of("A"), None);
}

#[gpui::test]
async fn many_cells_are_filled_at_once(cx: &mut TestAppContext) {
    let (mut window, _) = Harness::with_database(
        cx,
        Layout::Table,
        &[("Cost", PropertyType::Number), ("Text", PropertyType::Text)],
        &[
            &[Some(text("A")), Some(Value::Number(4.)), Some(text("x"))],
            &[Some(text("B")), None, None],
            &[Some(text("C")), None, None],
        ],
    )
    .await;
    window.wide();
    let (a, cost) = (window.row_titled("A"), window.property("Cost"));
    window.change(|view, window, cx| {
        view.selected = Some((a, cost));
        view.focus.focus(window, cx);
    });
    window.keys("shift-right shift-down shift-down ctrl-d");
    for title in ["B", "C"] {
        assert_eq!(window.shown_cell(title, "Cost").as_deref(), Some("4"));
        assert_eq!(window.shown_cell(title, "Text").as_deref(), Some("x"));
    }
    // All of it is one step back.
    window.keys("ctrl-z");
    assert_eq!(window.shown_cell("C", "Cost"), None);
    assert_eq!(window.shown_cell("B", "Text"), None);
}

#[gpui::test]
async fn a_board_can_have_groups_in_both_directions(cx: &mut TestAppContext) {
    let (mut window, _) = Harness::with_database(
        cx,
        Layout::Board,
        &[
            ("Status", PropertyType::Status),
            ("Paid", PropertyType::Checkbox),
        ],
        &[
            &[Some(text("A")), None, Some(Value::Checked)],
            &[Some(text("B")), None, None],
        ],
    )
    .await;
    window.wide();
    let paid = window.property("Paid");
    window.change(|view, _, cx| {
        view.group_by(crate::database::panels::Which::Inner, Some(paid), cx);
    });
    let groups = window.change(|view, _, _| {
        let first = &view.shown.groups[0];
        first
            .inner
            .iter()
            .map(|one| one.rows.len())
            .collect::<Vec<_>>()
    });
    assert_eq!(groups, [1, 1]);
    assert!(window.is_shown("card-A") && window.is_shown("card-B"));
    // Into the last column, in the lane of the other card.
    let lane = window.change(|view, _, _| {
        let inner = &view.shown.groups[0].inner;
        let is_b = |row: &PageId| view.shown.groups[0].inner[0].rows.contains(row);
        usize::from(!inner[1].rows.iter().any(is_b))
    });
    window.drag("card-A", name(format!("board-column-2-{}", 1 - lane)));
    assert!(window.shown_cell("A", "Status").is_some());
}

#[gpui::test]
async fn a_click_from_the_title_to_a_value_edits_the_value(cx: &mut TestAppContext) {
    let (mut window, _) =
        Harness::with_database(cx, Layout::Table, &[("Text", PropertyType::Text)], &[]).await;
    window.wide();
    window.cx.update(|window, _| window.activate_window());
    window.change(|view, window, cx| {
        let row = view.add_row(NewRow::default(), cx).unwrap();
        view.open_row(row, OpenIn::Side, window, cx);
    });
    // The title of the new row has the focus, and is not saved yet.
    window.cx.simulate_input("Fresh");
    let name = window.cx.debug_bounds("name-Text").unwrap();
    let value = gpui::point(name.right() + px(30.), name.center().y);
    // So fast that nothing is drawn between pressing and letting go.
    window.cx.update(|window, cx| {
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position: value,
            click_count: 1,
            ..MouseDownEvent::default()
        };
        let up = MouseUpEvent {
            button: MouseButton::Left,
            position: value,
            click_count: 1,
            ..MouseUpEvent::default()
        };
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
    });
    window.settle();
    assert!(window.is_shown("cell-editor"));
    window.wait_for_autosave();
    assert!(window.is_shown("cell-editor"));
    window.cx.simulate_input("typed");
    window.keys("enter");
    assert_eq!(window.shown_cell("Fresh", "Text").as_deref(), Some("typed"));
}
