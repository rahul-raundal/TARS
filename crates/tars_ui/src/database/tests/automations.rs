//! Tests of what a database does on its own.

use std::{cell::RefCell, ops::Range, rc::Rc, time::Duration};

use futures_channel::oneshot;
use jiff::civil::{DateTime, date};
use tars_core::Remind;
use tars_data::{
    Automation, DateValue, EditPages, FilterGroup, Moment, Repeat, RepeatingTemplate, Rule,
    SetCell, SetTo, Step, Trigger, When,
};

use super::*;
use crate::{
    desktop::{Desktop, DesktopOptions, Notice, quick_note, set_desktop},
    library::tick,
};

/// Remembers what it was asked to show.
#[derive(Default)]
struct Recorder(RefCell<Vec<(String, String)>>);

impl Desktop for Recorder {
    fn notify(&self, notice: Notice) {
        let notice = (notice.title.to_string(), notice.text.to_string());
        self.0.borrow_mut().push(notice);
    }

    fn set_options(&self, _: &DesktopOptions) {}

    fn check_spelling(&self, _: String) -> oneshot::Receiver<Vec<Range<usize>>> {
        oneshot::channel().1
    }

    fn spelling_suggestions(&self, _: String) -> oneshot::Receiver<Vec<String>> {
        oneshot::channel().1
    }

    fn learn_word(&self, _: String, _: bool) {}
}

impl Harness {
    fn time_is(&mut self, now: DateTime) {
        let library = self.library();
        self.cx.update(|_, cx| tick(&library, now, cx)).detach();
        self.settle();
    }

    fn automate(&mut self, page: PageId, automation: Automation) {
        self.update_library(|library, cx| {
            library.change_schema(page, cx, |schema| schema.automations.push(automation));
        });
    }

    fn wait_for_automations(&mut self) {
        self.cx.executor().advance_clock(Duration::from_secs(4));
        self.settle();
    }

    fn titles(&self) -> Vec<String> {
        let mut titles: Vec<_> = self.rows().into_iter().flatten().collect();
        titles.sort();
        titles
    }
}

fn set(property: PropertyId, to: &str) -> Step {
    Step::Edit {
        pages: EditPages::This,
        set: vec![SetCell {
            property,
            to: SetTo::Value(Some(text(to))),
        }],
    }
}

#[gpui::test]
async fn an_automation_follows_edits_that_fit(cx: &mut TestAppContext) {
    let properties = [("Stage", PropertyType::Text), ("Log", PropertyType::Text)];
    let rows: [&[Option<Value>]; 2] = [
        &[Some(text("One")), None, None],
        &[Some(text("Two")), None, None],
    ];
    let (mut window, page) = Harness::with_database(cx, Layout::Table, &properties, &rows).await;
    let (stage, log) = (window.property("Stage"), window.property("Log"));
    let filter = Filter {
        value: FilterValue::Text("done".into()),
        ..Filter::new(window.schema().property(stage).unwrap())
    };
    window.automate(
        page,
        Automation {
            when: When::Page {
                triggers: vec![Trigger::Edited(Some(stage))],
                all: false,
            },
            filter: FilterGroup {
                rules: vec![Rule::One(filter)],
                ..FilterGroup::default()
            },
            steps: vec![set(log, "finished")],
            ..Automation::new()
        },
    );
    // This one would run for ever if automations could start each other.
    window.automate(
        page,
        Automation {
            when: When::Page {
                triggers: vec![Trigger::Edited(Some(log))],
                all: false,
            },
            steps: vec![set(stage, "again")],
            ..Automation::new()
        },
    );
    let edit = |window: &mut Harness, title: &str, to: &str| {
        let change = CellChange {
            row: window.saved_note(title).id,
            property: stage,
            value: Some(text(to)),
        };
        window.update_library(|library, cx| {
            let edit = Edit {
                cells: vec![change],
                ..Edit::default()
            };
            library.edit_database(page, edit, cx);
        });
    };
    edit(&mut window, "One", "done");
    edit(&mut window, "Two", "started");
    window.wait_for_automations();
    window.wait_for_automations();
    let saved = |title, property| window.saved_cell(page, title, property);
    assert_eq!(saved("One", "Log").as_deref(), Some("finished"));
    assert_eq!(saved("One", "Stage").as_deref(), Some("done"));
    assert_eq!(saved("Two", "Log"), None);
}

#[gpui::test]
async fn a_new_page_is_archived_and_told_about(cx: &mut TestAppContext) {
    let desktop = Rc::new(Recorder::default());
    cx.update(|cx| set_desktop(cx, desktop.clone()));
    let (mut window, page) = Harness::with_database(cx, Layout::Table, &[], &[]).await;
    window.automate(
        page,
        Automation {
            steps: vec![
                Step::Notify {
                    text: "It is new".into(),
                },
                Step::Archive(EditPages::This),
            ],
            ..Automation::new()
        },
    );
    window.click("new-0");
    window.cx.simulate_input("Fresh");
    window.keys("enter");
    window.wait_for_automations();
    let shown = desktop.0.borrow().clone();
    assert_eq!(shown, [("Fresh".to_owned(), "It is new".to_owned())]);
    assert!(window.saved_note("Fresh").archived_at.is_some());
    assert!(window.titles().is_empty());
}

#[gpui::test]
async fn a_template_repeats_once_for_the_time_that_was_missed(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(cx, Layout::Table, &[], &[]).await;
    let template = window.update_library(|library, cx| {
        let template = library.add_template(page, None, cx).unwrap();
        library.set_title(template, "Journal".into(), cx);
        library.change_schema(page, cx, |schema| {
            schema.repeats.push(RepeatingTemplate {
                template,
                repeat: Repeat::new(date(2026, 1, 1)),
            });
        });
        template
    });
    window.time_is(date(2026, 1, 5).at(12, 0, 0, 0));
    assert!(window.titles().is_empty());
    window.time_is(date(2026, 1, 6).at(8, 59, 0, 0));
    assert!(window.titles().is_empty());
    window.time_is(date(2026, 1, 6).at(9, 0, 10, 0));
    assert_eq!(window.titles(), ["Journal"]);
    // Tars was closed for days, but one page is enough.
    let mut window = window.reopen(cx).await;
    window.open_note("Projects");
    window.time_is(date(2026, 1, 10).at(9, 30, 0, 0));
    assert_eq!(window.titles(), ["Journal", "Journal"]);
    // A template that is deleted stops.
    window.update_library(|library, cx| library.trash_note(template, cx));
    window.time_is(date(2026, 1, 11).at(9, 30, 0, 0));
    assert_eq!(window.titles().len(), 2);
}

#[gpui::test]
async fn an_automation_runs_at_a_set_time(cx: &mut TestAppContext) {
    let rows: [&[Option<Value>]; 1] = [&[Some(text("Old")), None]];
    let properties = [("Log", PropertyType::Text)];
    let (mut window, page) = Harness::with_database(cx, Layout::Table, &properties, &rows).await;
    let log = window.property("Log");
    window.automate(
        page,
        Automation {
            when: When::Every(Repeat::new(date(2026, 1, 1))),
            steps: vec![Step::Edit {
                pages: EditPages::In {
                    database: Some(page),
                    filter: FilterGroup::default(),
                },
                set: vec![SetCell {
                    property: log,
                    to: SetTo::Value(Some(text("checked"))),
                }],
            }],
            ..Automation::new()
        },
    );
    window.time_is(date(2026, 1, 5).at(8, 0, 0, 0));
    assert_eq!(window.saved_cell(page, "Old", "Log"), None);
    window.time_is(date(2026, 1, 5).at(9, 0, 0, 0));
    assert_eq!(
        window.saved_cell(page, "Old", "Log").as_deref(),
        Some("checked")
    );
}

#[gpui::test]
async fn reminders_are_shown_once(cx: &mut TestAppContext) {
    let desktop = Rc::new(Recorder::default());
    cx.update(|cx| set_desktop(cx, desktop.clone()));
    let rows: [&[Option<Value>]; 1] = [&[Some(text("Dentist")), None]];
    let properties = [("When", PropertyType::Date)];
    let (mut window, page) = Harness::with_database(cx, Layout::Table, &properties, &rows).await;
    let day = date(2026, 5, 4);
    window.time_is(day.at(0, 0, 0, 0));
    let change = CellChange {
        row: window.saved_note("Dentist").id,
        property: window.property("When"),
        value: Some(Value::Date(DateValue {
            remind: Some(Remind(30)),
            ..DateValue::on(Moment {
                date: day,
                time: Some(jiff::civil::time(15, 0, 0, 0)),
            })
        })),
    };
    window.update_library(|library, cx| {
        let edit = Edit {
            cells: vec![change],
            ..Edit::default()
        };
        library.edit_database(page, edit, cx);
    });
    window.time_is(day.at(14, 29, 0, 0));
    assert!(desktop.0.borrow().is_empty());
    window.time_is(day.at(14, 31, 0, 0));
    window.time_is(day.at(16, 0, 0, 0));
    let shown = desktop.0.borrow().clone();
    assert_eq!(shown, [("Reminder".to_owned(), "Dentist".to_owned())]);
}

#[gpui::test]
async fn a_quick_note_is_kept_in_its_folder(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    let library = window.library();
    window.cx.update(|_, cx| quick_note(&library, cx));
    window.settle();
    let folder = window.saved().folders[0].clone();
    assert_eq!(folder.name, "Quick Notes");
    // The same one opens again, until a new one is wanted.
    window.cx.update(|_, cx| quick_note(&library, cx));
    window.settle();
    let count = |window: &Harness| {
        let notes = window.saved().notes;
        notes
            .iter()
            .filter(|note| note.folder == Some(folder.id))
            .count()
    };
    assert_eq!(count(&window), 1);
    assert_eq!(window.cx.windows().len(), 2);
    window.update_library(|library, cx| {
        library.update_settings(cx, |settings| settings.quick_note_is_new = true);
    });
    window.cx.update(|_, cx| quick_note(&library, cx));
    window.settle();
    assert_eq!(count(&window), 2);
    assert_eq!(window.saved().folders.len(), 1);
}
