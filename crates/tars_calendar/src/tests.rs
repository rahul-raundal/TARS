use jiff::civil::{date, datetime};

use super::*;

fn file(events: &str) -> String {
    let text = format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Test//EN\nX-WR-CALNAME:Work नोट\n{events}\nEND:VCALENDAR\n"
    );
    text.replace('\n', "\r\n")
}

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

/// When the events of a file start, such as `2026-01-05T10:00:00 Standup`.
fn starts(events: &str, from: Date, to: Date, here: &str) -> Vec<String> {
    let calendar = Calendar::read(&file(events)).unwrap();
    assert_eq!(calendar.unreadable(), 0);
    let events = calendar.between(from, to, &zone(here));
    events
        .iter()
        .map(|event| match event.span {
            Span::Days { first, last } if first == last => {
                format!("{first} {}", event.details.title)
            }
            Span::Days { first, last } => format!("{first}/{last} {}", event.details.title),
            Span::Times { start, .. } => format!("{start} {}", event.details.title),
        })
        .collect()
}

#[test]
fn an_event_has_its_time_place_and_people() {
    let calendar = Calendar::read(&file(
        "BEGIN:VEVENT\nUID:1@google.com\nDTSTART:20260105T043000Z\nDTEND:20260105T050000Z\n\
         SUMMARY:Plan\\, part 1\nLOCATION:Room 4\nSTATUS:TENTATIVE\n\
         DESCRIPTION:<p>Bring <b>tea</b></p><p>Join: https://meet.google.com/abc</p>\n\
         ATTENDEE;CUTYPE=INDIVIDUAL;CN=Asha;PARTSTAT=ACCEPTED:mailto:asha@example.com\n\
         ATTENDEE;CUTYPE=INDIVIDUAL:mailto:ben@example.com\n\
         ATTENDEE;CUTYPE=RESOURCE;CN=Room 4:mailto:room@example.com\nEND:VEVENT",
    ))
    .unwrap();
    assert_eq!(calendar.name(), Some("Work नोट"));
    let day = date(2026, 1, 5);
    let events = calendar.between(day, day, &zone("Asia/Kolkata"));
    let [event] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(
        event.span,
        Span::Times {
            start: datetime(2026, 1, 5, 10, 0, 0, 0),
            end: datetime(2026, 1, 5, 10, 30, 0, 0),
        }
    );
    let details = &event.details;
    assert_eq!(&*details.title, "Plan, part 1");
    assert_eq!(details.place.as_deref(), Some("Room 4"));
    assert_eq!(
        details.about.as_deref(),
        Some("Bring tea\nJoin: https://meet.google.com/abc")
    );
    assert_eq!(
        details.meeting.as_deref(),
        Some("https://meet.google.com/abc")
    );
    assert_eq!(details.people, ["Asha".into(), "ben@example.com".into()]);
    assert!(details.is_tentative);
    assert_eq!(&*event.key.occurrence, "");
}

#[test]
fn an_old_event_that_never_ends_still_happens() {
    let daily = "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=America/New_York:20050101T090000\n\
                 DTEND;TZID=America/New_York:20050101T093000\nRRULE:FREQ=DAILY\n\
                 SUMMARY:Standup\nEND:VEVENT";
    // The clocks go forward in New York on the 8th, and never in India.
    assert_eq!(
        starts(
            daily,
            date(2026, 3, 7),
            date(2026, 3, 9),
            "America/New_York"
        ),
        [
            "2026-03-07T09:00:00 Standup",
            "2026-03-08T09:00:00 Standup",
            "2026-03-09T09:00:00 Standup"
        ]
    );
    assert_eq!(
        starts(daily, date(2026, 3, 7), date(2026, 3, 8), "Asia/Kolkata"),
        ["2026-03-07T19:30:00 Standup", "2026-03-08T18:30:00 Standup"]
    );
}

/// The library compares the end in UTC with the clock on the wall, which loses
/// the last one east of London and adds one west of it.
#[test]
fn the_last_day_of_a_rule_counts_everywhere() {
    let evening = "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=Asia/Kolkata:20260105T200000\n\
                   DURATION:PT1H\nRRULE:FREQ=DAILY;UNTIL=20260107T182959Z\nSUMMARY:Yoga\nEND:VEVENT";
    let all = |events, here| starts(events, date(2026, 1, 1), date(2026, 1, 31), here);
    assert_eq!(all(evening, "Asia/Kolkata").len(), 3);
    let night = "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=America/New_York:20260105T010000\n\
                 DURATION:PT1H\nRRULE:FREQ=DAILY;UNTIL=20260108T045959Z\nSUMMARY:Backup\nEND:VEVENT";
    assert_eq!(all(night, "America/New_York").len(), 3);
    let days = "BEGIN:VEVENT\nUID:a\nDTSTART;VALUE=DATE:20260105\n\
                RRULE:FREQ=DAILY;UNTIL=20260107\nSUMMARY:Trip\nEND:VEVENT";
    assert_eq!(all(days, "Asia/Kolkata").len(), 3);
}

#[test]
fn single_times_can_be_left_out_moved_and_called_off() {
    let events = "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=Asia/Kolkata:20260105T100000\n\
         DTEND;TZID=Asia/Kolkata:20260105T110000\nRRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=5\n\
         EXDATE;TZID=Asia/Kolkata:20260112T100000\nSUMMARY:Review\nEND:VEVENT\n\
         BEGIN:VEVENT\nUID:a\nRECURRENCE-ID;TZID=Asia/Kolkata:20260119T100000\n\
         DTSTART;TZID=Asia/Kolkata:20260121T150000\nDTEND;TZID=Asia/Kolkata:20260121T160000\n\
         SUMMARY:Review (moved)\nEND:VEVENT\n\
         BEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20260126T043000Z\nSTATUS:CANCELLED\n\
         DTSTART;TZID=Asia/Kolkata:20260126T100000\nSUMMARY:Review\nEND:VEVENT";
    let january = |from, to| {
        starts(
            events,
            date(2026, 1, from),
            date(2026, 1, to),
            "Asia/Kolkata",
        )
    };
    assert_eq!(
        january(1, 31),
        [
            "2026-01-05T10:00:00 Review",
            "2026-01-21T15:00:00 Review (moved)"
        ]
    );
    // Each day by itself gives the same.
    assert!(january(19, 19).is_empty());
    assert_eq!(january(21, 21).len(), 1);
    assert_eq!(
        starts(events, date(2026, 2, 1), date(2026, 2, 28), "Asia/Kolkata"),
        ["2026-02-02T10:00:00 Review"]
    );
}

/// A note belongs to one time of an event, also after it was moved.
#[test]
fn a_moved_event_keeps_its_key() {
    let normal = "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=Asia/Kolkata:20260105T100000\n\
                  DURATION:PT1H\nRRULE:FREQ=WEEKLY\nSUMMARY:x\nEND:VEVENT";
    let moved = format!(
        "{normal}\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20260112T043000Z\n\
         DTSTART:20260113T043000Z\nDURATION:PT1H\nSUMMARY:x\nEND:VEVENT"
    );
    let keys = |text: &str| -> Vec<_> {
        let calendar = Calendar::read(&file(text)).unwrap();
        let events = calendar.between(date(2026, 1, 5), date(2026, 1, 19), &zone("Asia/Kolkata"));
        events.into_iter().map(|event| event.key).collect()
    };
    assert_eq!(keys(normal), keys(&moved));
    assert_eq!(&*keys(normal)[1].occurrence, "2026-01-12");
    // All of them an hour later.
    let later = normal.replace("T100000", "T110000");
    assert_eq!(keys(normal), keys(&later));
    // Those that come many times a day are told apart.
    let often = normal.replace("FREQ=WEEKLY", "FREQ=DAILY;BYHOUR=10,15");
    let often = keys(&often);
    assert_eq!(&*often[0].occurrence, "2026-01-05T04:30:00Z");
    assert_ne!(often[0], often[1]);
}

#[test]
fn old_rules_land_on_the_same_days_as_young_ones() {
    // Counting makes the rule go through every time since the start.
    let days = |start: &str, rule: &str, count: &str| {
        let event = format!(
            "BEGIN:VEVENT\nUID:a\nDTSTART:{start}T090000\nDURATION:PT1H\n\
             RRULE:{rule}{count}\nSUMMARY:x\nEND:VEVENT"
        );
        starts(&event, date(2026, 1, 1), date(2026, 2, 28), "UTC")
    };
    for rule in [
        "FREQ=DAILY",
        "FREQ=DAILY;INTERVAL=3",
        "FREQ=DAILY;INTERVAL=2;BYDAY=MO,WE",
        "FREQ=WEEKLY",
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,SU",
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,SU;WKST=SU",
        "FREQ=WEEKLY;INTERVAL=5;BYDAY=TU",
        "FREQ=MONTHLY;BYDAY=-1FR",
    ] {
        for start in ["20190103", "20210606", "20251228", "20260110"] {
            let all = days(start, rule, ";COUNT=9000");
            assert!(!all.is_empty());
            assert_eq!(days(start, rule, ""), all, "{rule} from {start}");
        }
    }
}

#[test]
fn a_changed_one_late_in_the_evening_keeps_its_day() {
    // It is the next day already in UTC.
    let events = "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=America/New_York:20260105T200000\n\
                  DURATION:PT1H\nRRULE:FREQ=WEEKLY\nSUMMARY:x\nEND:VEVENT\n\
                  BEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20260113T010000Z\n\
                  DTSTART:20260114T010000Z\nDURATION:PT1H\nSUMMARY:x\nEND:VEVENT";
    let calendar = Calendar::read(&file(events)).unwrap();
    let day = date(2026, 1, 13);
    let events = calendar.between(day, day, &zone("America/New_York"));
    assert_eq!(events.len(), 1);
    assert_eq!(&*events[0].key.occurrence, "2026-01-12");
}

#[test]
fn whole_days_stay_on_their_days_in_every_zone() {
    let events = "BEGIN:VEVENT\nUID:a\nDTSTART;VALUE=DATE:20260130\nDTEND;VALUE=DATE:20260202\n\
         SUMMARY:Trip\nEND:VEVENT\n\
         BEGIN:VEVENT\nUID:b\nDTSTART;VALUE=DATE:20200229\nRRULE:FREQ=YEARLY\n\
         SUMMARY:Birthday\nEND:VEVENT";
    for here in ["Pacific/Auckland", "Asia/Kolkata", "America/Los_Angeles"] {
        assert_eq!(
            starts(events, date(2026, 2, 1), date(2026, 2, 28), here),
            ["2026-01-30/2026-02-01 Trip"]
        );
        // Every fourth year, as the day is only there then.
        assert_eq!(
            starts(events, date(2028, 2, 1), date(2028, 2, 29), here),
            ["2028-02-29 Birthday"]
        );
    }
}

#[test]
fn zones_that_only_outlook_knows_are_understood() {
    let zone = |name: &str| {
        format!(
            "BEGIN:VTIMEZONE\nTZID:{name}\nBEGIN:STANDARD\nDTSTART:16010101T000000\n\
             TZOFFSETFROM:+0530\nTZOFFSETTO:+0530\nEND:STANDARD\nEND:VTIMEZONE\n\
             BEGIN:VEVENT\nUID:a\nDTSTART;TZID={name}:20260105T100000\n\
             DTEND;TZID={name}:20260105T110000\nSUMMARY:x\nEND:VEVENT"
        )
    };
    let day = date(2026, 1, 5);
    for name in ["India Standard Time", "Customized Time Zone"] {
        assert_eq!(
            starts(&zone(name), day, day, "Etc/UTC"),
            ["2026-01-05T04:30:00 x"],
            "{name}"
        );
    }
    // Without a zone it is the same time everywhere.
    let floating = "BEGIN:VEVENT\nUID:a\nDTSTART:20260105T100000\nSUMMARY:x\nEND:VEVENT";
    for here in ["Etc/UTC", "Asia/Kolkata"] {
        assert_eq!(starts(floating, day, day, here), ["2026-01-05T10:00:00 x"]);
    }
}

#[test]
fn events_over_midnight_and_on_added_days_are_found() {
    let events = "BEGIN:VEVENT\nUID:a\nDTSTART:20260105T220000Z\nDTEND:20260106T020000Z\n\
         RDATE:20260110T220000Z\nSUMMARY:Night\nEND:VEVENT\n\
         BEGIN:VEVENT\nUID:b\nDTSTART:20260104T200000Z\nDTEND:20260106T000000Z\n\
         SUMMARY:Until midnight\nEND:VEVENT";
    let on = |day| starts(events, date(2026, 1, day), date(2026, 1, day), "Etc/UTC");
    assert_eq!(on(6), ["2026-01-05T22:00:00 Night"]);
    assert_eq!(
        on(5),
        [
            "2026-01-04T20:00:00 Until midnight",
            "2026-01-05T22:00:00 Night"
        ]
    );
    assert_eq!(on(11), ["2026-01-10T22:00:00 Night"]);
}

#[test]
fn bad_files_and_events_do_no_harm() {
    for text in [
        "",
        "<!DOCTYPE html><html>Sign in</html>",
        "BEGIN:VCARD\r\n",
        "नमस्ते नमस्ते",
    ] {
        assert_eq!(Calendar::read(text).err(), Some(NotACalendar), "{text}");
    }
    let calendar = Calendar::read(&file(
        "BEGIN:VEVENT\nUID:a\nSUMMARY:No time\nEND:VEVENT\n\
         BEGIN:VEVENT\nUID:b\nDTSTART:20269999T990000Z\nSUMMARY:Bad time\nEND:VEVENT\n\
         BEGIN:VEVENT\nUID:c\nDTSTART:20260105T100000Z\nRRULE:FREQ=SECONDLY\n\
         SUMMARY:Too often\nEND:VEVENT\n\
         BEGIN:VEVENT\nUID:d\nDTSTART:20260105T100000Z\nDTEND:20260104T100000Z\n\
         RRULE:FREQ=DAILY;INTERVAL=0\nSUMMARY:Backwards\nEND:VEVENT",
    ))
    .unwrap();
    assert_eq!(calendar.unreadable(), 2);
    let day = date(2026, 1, 5);
    let events = calendar.between(day, day, &TimeZone::UTC);
    assert!(events.len() <= MOST_TIMES + 1);
    let backwards = events.iter().find(|event| &*event.key.uid == "d").unwrap();
    let at = datetime(2026, 1, 5, 10, 0, 0, 0);
    assert_eq!(backwards.span, Span::Times { start: at, end: at });
    // The ends of time.
    calendar.between(Date::MIN, Date::MIN, &TimeZone::UTC);
    calendar.between(Date::MAX, Date::MAX, &TimeZone::UTC);
}
