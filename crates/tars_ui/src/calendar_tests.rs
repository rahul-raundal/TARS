//! Tests of the calendars of other apps. Nothing here uses the internet.

use gpui::{SharedString, TestAppContext};
use jiff::civil::{Date, date};
use tars_calendar::Address;
use tars_core::{CalendarId, plain_text};
use tars_data::CalendarSpan;

use crate::{
    library::calendars::{Download, Refresh},
    main_window::tests::Harness,
};

const WORK: &str = "https://calendar.example/work.ics";
const DAY: Date = date(2026, 1, 5);

fn file(events: &str) -> String {
    let file = format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//t//t\nX-WR-CALNAME:Work\n{events}END:VCALENDAR\n"
    );
    file.replace('\n', "\r\n")
}

fn event(uid: &str, start: &str, more: &str) -> String {
    format!("BEGIN:VEVENT\nUID:{uid}\nDTSTART:{start}\nDURATION:PT30M\n{more}\nEND:VEVENT\n")
}

fn website(address: &Address) -> Result<String, SharedString> {
    match address.secret() {
        WORK => Ok(file(&format!(
            "{}{}",
            event(
                "standup",
                "20260105T093000",
                "SUMMARY:Standup\nLOCATION:Room 4\nRRULE:FREQ=DAILY;COUNT=5"
            ),
            event("lunch", "20260106T120000", "SUMMARY:Lunch"),
        ))),
        "https://calendar.example/busy.ics" => {
            let hours = (8..20).map(|hour| {
                let start = format!("20260107T{hour:02}0000");
                event(&format!("e{hour}"), &start, "SUMMARY:Call")
            });
            Ok(file(&hours.collect::<String>()))
        }
        "https://calendar.example/page" => Ok("<!DOCTYPE html><html></html>".into()),
        _ => Err("The website did not answer.".into()),
    }
}

/// The meeting is an hour later now, and lunch is gone.
fn website_later(_: &Address) -> Result<String, SharedString> {
    Ok(file(&event(
        "standup",
        "20260105T103000",
        "SUMMARY:Standup\nRRULE:FREQ=DAILY;COUNT=5",
    )))
}

fn website_down(_: &Address) -> Result<String, SharedString> {
    Err("The website did not answer.".into())
}

async fn window(cx: &mut TestAppContext) -> Harness {
    let mut window = Harness::new(cx).await;
    window.update_library(|library, _| library.fetch_calendars_with(website));
    window
}

fn add(window: &mut Harness, address: &str) -> Result<CalendarId, SharedString> {
    let added = window.update_library(|library, cx| library.add_calendar(address, cx));
    window.wait_for(added)
}

fn show(window: &mut Harness, span: CalendarSpan, day: Date) {
    window.keys("ctrl-shift-c");
    let calendar = window.calendar();
    calendar.update(&mut window.cx, |view, cx| view.go_to(span, day, cx));
    window.settle();
}

fn shown(window: &mut Harness) -> Vec<String> {
    let calendar = window.calendar();
    calendar.read_with(&window.cx, |view, _| view.shown())
}

#[gpui::test]
async fn a_calendar_is_added_with_its_link(cx: &mut TestAppContext) {
    let mut window = window(cx).await;
    window.click("open-calendar");
    assert!(window.is_shown("calendar-page"));
    window.click("add-first-calendar");
    window.click("calendar-link");
    window
        .cx
        .simulate_input("webcal://calendar.example/work.ics");
    window.click("add-calendar");
    window.settle();
    window.keys("escape");
    show(&mut window, CalendarSpan::Week, DAY);
    assert!(window.is_shown("calendar-week"));
    let events = shown(&mut window);
    assert_eq!(events.len(), 6);
    assert_eq!(events[0], "2026-01-05 09:30 Standup");
    assert_eq!(events[2], "2026-01-06 12:00 Lunch");

    // It is still there without the internet.
    let mut window = window.reopen(cx).await;
    window.update_library(|library, cx| {
        library.fetch_calendars_with(website_down);
        library.refresh_calendars(Refresh::Now, cx);
    });
    show(&mut window, CalendarSpan::Month, DAY);
    assert!(window.is_shown("calendar-month"));
    assert_eq!(shown(&mut window).len(), 6);
    window.update_library(|library, _| {
        let calendar = &library.calendars()[0];
        assert_eq!(calendar.info.name, "Work");
        assert!(calendar.info.fetched_at.is_some());
        assert!(matches!(calendar.download, Download::Failed(_)));
    });
}

#[gpui::test]
async fn a_wrong_link_adds_nothing(cx: &mut TestAppContext) {
    let mut window = window(cx).await;
    for wrong in [
        "my calendar",
        "file:///C:/work.ics",
        "https://calendar.example/page",
        "https://calendar.example/gone",
    ] {
        assert!(add(&mut window, wrong).is_err(), "{wrong}");
    }
    assert!(add(&mut window, WORK).is_ok());
    let again = add(&mut window, WORK).unwrap_err();
    assert_eq!(again.as_ref(), "This calendar is already here.");
    window.update_library(|library, _| assert_eq!(library.calendars().len(), 1));
}

#[gpui::test]
async fn a_note_stays_with_its_event(cx: &mut TestAppContext) {
    let mut window = window(cx).await;
    add(&mut window, WORK).unwrap();
    show(&mut window, CalendarSpan::Week, date(2026, 1, 6));
    window.click("event-Lunch");
    assert!(window.is_shown("event-details"));
    window.keys("escape");
    assert!(!window.is_shown("event-details"));
    window.click("event-Lunch");
    window.click("event-note");
    assert_eq!(window.selected_title().as_deref(), Some("Lunch"));
    window.wait_for_autosave();

    // The second standup of the week, which moves by an hour.
    let note_of_second = |window: &mut Harness| {
        window.update_library(|library, cx| {
            let file = library.shown_calendars()[0].file.clone();
            let zone = jiff::tz::TimeZone::UTC;
            let day = date(2026, 1, 6);
            let events = file.between(day, day, &zone);
            let standup = events
                .iter()
                .find(|event| &*event.details.title == "Standup");
            library.note_about(standup.unwrap(), cx)
        })
    };
    let note = note_of_second(&mut window);
    let blocks = window
        .store
        .run_blocking(move |database| database.blocks(note));
    let text = plain_text(&blocks.unwrap());
    assert!(text.contains("Room 4"), "{text}");

    let mut window = window.reopen(cx).await;
    window.update_library(|library, cx| {
        library.fetch_calendars_with(website_later);
        library.refresh_calendars(Refresh::Now, cx);
    });
    show(&mut window, CalendarSpan::Week, DAY);
    let events = shown(&mut window);
    assert_eq!(events.len(), 5);
    assert_eq!(events[1], "2026-01-06 10:30 Standup");
    assert_eq!(note_of_second(&mut window), note);
    // A note in Recently Deleted is not opened again.
    window.update_library(|library, cx| library.trash_note(note, cx));
    assert_ne!(note_of_second(&mut window), note);
}

#[gpui::test]
async fn calendars_are_hidden_and_removed(cx: &mut TestAppContext) {
    let mut window = window(cx).await;
    let work = add(&mut window, WORK).unwrap();
    let busy = add(&mut window, "https://calendar.example/busy.ics").unwrap();
    show(&mut window, CalendarSpan::Month, DAY);
    assert_eq!(shown(&mut window).len(), 18);
    // More than there is place for.
    window.click("more-events-2026-01-07");
    assert!(window.is_shown("day-events"));
    window.keys("escape");
    window.update_library(|library, cx| {
        let colors: Vec<_> = library.calendars().iter().map(|c| c.info.color).collect();
        assert_ne!(colors[0], colors[1]);
        library.change_calendar(busy, cx, |calendar| calendar.is_shown = false);
    });
    assert_eq!(shown(&mut window).len(), 6);

    window.click("calendars");
    assert!(window.is_shown("calendar-list"));
    window.keys("escape");
    window.update_library(|library, cx| library.remove_calendar(work, cx));
    assert!(shown(&mut window).is_empty());
    let mut window = window.reopen(cx).await;
    window.update_library(|library, _| {
        assert_eq!(library.calendars().len(), 1);
        assert_eq!(library.calendars()[0].info.id, busy);
        assert!(!library.calendars()[0].info.is_shown);
    });
}

#[gpui::test]
async fn a_month_shows_what_there_is_place_for_at_once(cx: &mut TestAppContext) {
    let mut window = window(cx).await;
    add(&mut window, WORK).unwrap();
    // All events are there before the page is drawn for the first time.
    let calendar = window.calendar();
    calendar.update(&mut window.cx, |view, cx| {
        view.go_to(CalendarSpan::Month, DAY, cx);
    });
    window.settle();
    window.click("open-calendar");
    assert!(window.is_shown("event-Lunch"));
    assert!(!window.is_shown("more-events-2026-01-06"));
}

#[gpui::test]
async fn the_calendar_is_used_with_the_keys(cx: &mut TestAppContext) {
    let mut window = window(cx).await;
    add(&mut window, WORK).unwrap();
    show(&mut window, CalendarSpan::Month, DAY);
    assert_eq!(shown(&mut window).len(), 6);
    window.keys("right right");
    assert!(shown(&mut window).is_empty());
    window.keys("left left w");
    assert!(window.is_shown("calendar-week"));
    window.keys("m");
    assert!(window.is_shown("calendar-month"));
    // A day opens its week.
    window.click("calendar-day-2026-01-20");
    assert!(window.is_shown("calendar-week"));
    assert!(shown(&mut window).is_empty());
    // The choice is kept, and a note opened from elsewhere leaves the calendar.
    window.write_note("Garden", "some words");
    assert!(!window.is_shown("calendar-page"));
    window.keys("ctrl-shift-c");
    assert!(window.is_shown("calendar-week"));
}

#[gpui::test]
async fn the_sidebar_opens_the_calendar(cx: &mut TestAppContext) {
    let mut window = window(cx).await;
    add(&mut window, WORK).unwrap();
    window.click("calendar-row");
    assert!(window.is_shown("calendar-page"));
    // Its keys work at once.
    window.keys("w");
    assert!(window.is_shown("calendar-week"));

    // The arrow keys go through it, and on to what is below and above.
    window.write_note("Garden", "some words");
    window.keys("shift-f6 shift-f6");
    for keys in ["down down", "down up", "up down"] {
        window.keys(keys);
        assert!(window.is_shown("calendar-page"), "{keys}");
    }
    window.keys("down");
    assert!(!window.is_shown("calendar-page"));
}
