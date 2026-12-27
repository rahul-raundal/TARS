use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use calcard::{
    common::timezone::Tz,
    icalendar::{
        ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarEntry, ICalendarFrequency,
        ICalendarProperty, ICalendarRecurrenceRule, ICalendarStatus, ICalendarValue,
    },
};
use jiff::{
    SignedDuration, ToSpan as _,
    civil::{Date, DateTime, Time},
    tz::TimeZone,
};

use crate::{
    Details, Event, EventKey, Span,
    when::{At, When, Zones, read, without_zone},
};

const DAY_SECONDS: i64 = 24 * 60 * 60;
/// The most times one event can repeat until the days that are shown. Enough for
/// every day in a hundred years, but a rule for every second must end somewhere.
const MOST_TIMES: usize = 40_000;
/// The furthest that a time zone can move a day.
const ZONE_DAYS: i64 = 2;

/// The text is not a calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("this is not a calendar")]
pub struct NotACalendar;

/// How long an event takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Length {
    /// At least one.
    Days(i64),
    Time(SignedDuration),
}

/// An event in the file, which may repeat.
#[derive(Debug)]
struct Series {
    uid: Arc<str>,
    start: When,
    length: Length,
    rule: Option<ICalendarRecurrenceRule>,
    /// When it happens apart from the rule.
    added: Vec<When>,
    /// When it doesn't happen.
    left_out: Vec<When>,
    details: Arc<Details>,
}

/// One time of a repeating event that is different from the others.
#[derive(Debug)]
struct Changed {
    /// When it was first meant to be.
    original: When,
    /// `None` if it was called off.
    now: Option<(When, Length, Arc<Details>)>,
}

/// A calendar file that was read.
#[derive(Debug, Default)]
pub struct Calendar {
    name: Option<Arc<str>>,
    series: Vec<Series>,
    changed: HashMap<Arc<str>, Vec<Changed>>,
    unreadable: usize,
}

impl Calendar {
    /// Reads a calendar file. Slow if it is large.
    ///
    /// # Errors
    ///
    /// If it is something else, such as a web page that asks to sign in.
    /// Single events that can't be read are left out and counted.
    pub fn read(text: &str) -> Result<Self, NotACalendar> {
        let text = text.trim_start_matches('\u{feff}').trim_start();
        let is_calendar = text
            .get(..15)
            .is_some_and(|start| start.eq_ignore_ascii_case("BEGIN:VCALENDAR"));
        if !is_calendar {
            return Err(NotACalendar);
        }
        let file = ICalendar::parse(text).map_err(|_| NotACalendar)?;
        let zones = Zones::of(&file);
        let mut calendar = Self {
            name: name(&file),
            ..Self::default()
        };
        let events = file
            .components
            .iter()
            .filter(|part| part.component_type == ICalendarComponentType::VEvent);
        for event in events {
            if calendar.add(event, &zones).is_none() {
                calendar.unreadable += 1;
            }
        }
        Ok(calendar)
    }

    /// What the owner calls it.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// How many events could not be read.
    pub const fn unreadable(&self) -> usize {
        self.unreadable
    }

    fn add(&mut self, event: &ICalendarComponent, zones: &Zones) -> Option<()> {
        let is_off = event.status() == Some(&ICalendarStatus::Cancelled);
        let time = |property| zones.first(event.property(property)?);
        let original = time(&ICalendarProperty::RecurrenceId);
        let start = time(&ICalendarProperty::Dtstart).or_else(|| original.clone())?;
        let length = length(event, &start, zones);
        let uid: Arc<str> = match event.uid() {
            Some(uid) if !uid.is_empty() => uid.into(),
            // Every event should have one. The start tells most others apart.
            _ => format!("no-id-{}", start.wall()).into(),
        };
        if let Some(original) = original {
            let now = (!is_off).then(|| (start, length, Arc::new(Details::read(event))));
            let changed = self.changed.entry(uid).or_default();
            changed.push(Changed { original, now });
            return Some(());
        }
        if is_off {
            return Some(());
        }
        let rule = event
            .property(&ICalendarProperty::Rrule)
            .and_then(|entry| entry.values.first())
            .and_then(|value| match value {
                ICalendarValue::RecurrenceRule(rule) => Some((**rule).clone()),
                _ => None,
            })
            .map(|rule| with_own_end(rule, &start));
        let times = |property: ICalendarProperty| -> Vec<When> {
            let entries = event.entries.iter().filter(|entry| entry.name == property);
            entries.flat_map(|entry| zones.all(entry)).collect()
        };
        self.series.push(Series {
            uid,
            rule,
            added: times(ICalendarProperty::Rdate),
            left_out: times(ICalendarProperty::Exdate),
            start,
            length,
            details: Arc::new(Details::read(event)),
        });
        Some(())
    }

    /// The events from one day to another, both included, as the clock of `here`
    /// shows them. Whole days come first on each day. Slow if there are many
    /// repeating events.
    pub fn between(&self, from: Date, to: Date, here: &TimeZone) -> Vec<Event> {
        let mut events = Vec::new();
        for series in &self.series {
            let changed = self.changed.get(&series.uid).map_or(&[][..], Vec::as_slice);
            // A changed one is where it was moved to, and not where it was.
            let moved: HashSet<_> = changed
                .iter()
                .filter_map(|changed| changed.original.at(here))
                .collect();
            series.add_between(from, to, here, &moved, &mut events);
        }
        let known: HashMap<_, _> = self.series.iter().map(|one| (&one.uid, one)).collect();
        for (uid, changed) in &self.changed {
            let series = known.get(uid);
            for one in changed {
                let Some((start, length, details)) = &one.now else {
                    continue;
                };
                let Some(span) = span(start, *length, here).filter(|span| span.is_within(from, to))
                else {
                    continue;
                };
                // An invitation to one of many comes without the others.
                let occurrence = match series {
                    Some(series) => series.occurrence(&one.original, here),
                    None => convert(&one.original, start).date().to_string().into(),
                };
                events.push(Event {
                    key: EventKey {
                        uid: uid.clone(),
                        occurrence,
                    },
                    span,
                    details: details.clone(),
                });
            }
        }
        Event::sort(&mut events);
        // Some files have the same event twice.
        events.dedup_by(|a, b| a.key == b.key && a.span == b.span);
        events
    }
}

impl Series {
    const fn repeats(&self) -> bool {
        self.rule.is_some() || !self.added.is_empty()
    }

    /// Which one of a repeating event this is. Its day is enough for most, and
    /// stays the same when all of them move to another hour.
    fn occurrence(&self, original: &When, here: &TimeZone) -> Arc<str> {
        if !self.repeats() {
            Arc::default()
        } else if self.rule.as_ref().is_some_and(is_often) {
            moment(original, here)
        } else {
            self.on_own_clock(original).date().to_string().into()
        }
    }

    fn add_between(
        &self,
        from: Date,
        to: Date,
        here: &TimeZone,
        moved: &HashSet<At>,
        events: &mut Vec<Event>,
    ) {
        let left_out: HashSet<_> = self
            .left_out
            .iter()
            .filter_map(|when| when.at(here))
            .collect();
        for wall in self.walls(from, to) {
            let start = self.start.with_wall(wall);
            let Some(span) = span(&start, self.length, here) else {
                continue;
            };
            let is_shown = start.at(here).is_some_and(|at| {
                // Some apps leave out a day, though the event has a time.
                !left_out.contains(&at) && !left_out.contains(&At::Day(wall.date()))
            }) && start.at(here).is_none_or(|at| !moved.contains(&at));
            if is_shown && span.is_within(from, to) {
                events.push(Event {
                    key: EventKey {
                        uid: self.uid.clone(),
                        occurrence: self.occurrence(&start, here),
                    },
                    span,
                    details: self.details.clone(),
                });
            }
        }
    }

    /// When it starts, on its own clock. Only those that can be on the days from
    /// `from` to `to`.
    fn walls(&self, from: Date, to: Date) -> BTreeSet<DateTime> {
        let days = match self.length {
            Length::Days(days) => days,
            Length::Time(length) => length.as_secs() / DAY_SECONDS + 1,
        };
        let from = from
            .checked_sub((days.saturating_add(ZONE_DAYS)).min(100_000).days())
            .unwrap_or(Date::MIN)
            .to_datetime(Time::midnight());
        let to = to
            .checked_add(ZONE_DAYS.days())
            .unwrap_or(Date::MAX)
            .to_datetime(Time::MAX);
        let added = self.added.iter().map(|when| match when {
            // A day that is added to an event with a time keeps that time.
            When::Day(day) => day.to_datetime(self.start.wall().time()),
            When::Floating(_) | When::Zoned(..) => self.on_own_clock(when),
        });
        let mut walls: BTreeSet<_> = [self.start.wall()].into_iter().chain(added).collect();
        if let Some(rule) = &self.rule {
            walls.extend(repeat(self.start.wall(), rule, from, to));
        }
        walls.retain(|wall| (from..=to).contains(wall));
        walls
    }

    fn on_own_clock(&self, when: &When) -> DateTime {
        convert(when, &self.start)
    }
}

/// The day and time of `when` on the clock that `like` uses.
fn convert(when: &When, like: &When) -> DateTime {
    match (when, like) {
        (When::Zoned(_, from), When::Zoned(_, to)) if from != to => match when.at(to) {
            Some(At::Time(time)) => to.to_datetime(time),
            Some(At::Day(_)) | None => when.wall(),
        },
        _ => when.wall(),
    }
}

/// A rule ends at a time in UTC, but it is worked out on the clock of the event.
fn with_own_end(mut rule: ICalendarRecurrenceRule, start: &When) -> ICalendarRecurrenceRule {
    let until = rule.until.as_ref().and_then(|until| read(until, None));
    rule.until = until.map(|until| {
        without_zone(match until {
            // The whole last day counts.
            When::Day(day) => day.at(23, 59, 59, 0),
            When::Floating(_) | When::Zoned(..) => convert(&until, start),
        })
    });
    rule
}

/// When a rule that starts at `start` happens, up to `to`.
fn repeat(
    start: DateTime,
    rule: &ICalendarRecurrenceRule,
    from: DateTime,
    to: DateTime,
) -> Vec<DateTime> {
    let mut rule = rule.clone();
    let until = match rule.until.as_ref().and_then(|until| read(until, None)) {
        Some(until) => until.wall().min(to),
        None => to,
    };
    if until < start || until < from {
        return Vec::new();
    }
    // A rule that counts must be worked out from its start to its end.
    let start = if rule.count.is_none() {
        rule.until = Some(without_zone(until));
        nearer(start, &rule, from)
    } else {
        start
    };
    let entry = |name, value| ICalendarEntry {
        name,
        params: Vec::new(),
        values: vec![value],
    };
    let file = ICalendar {
        components: vec![ICalendarComponent {
            component_type: ICalendarComponentType::VEvent,
            entries: vec![
                entry(
                    ICalendarProperty::Dtstart,
                    ICalendarValue::PartialDateTime(Box::new(without_zone(start))),
                ),
                entry(
                    ICalendarProperty::Rrule,
                    ICalendarValue::RecurrenceRule(Box::new(rule)),
                ),
            ],
            component_ids: Vec::new(),
        }],
    };
    let times = file.expand_dates(Tz::Floating, MOST_TIMES).events;
    times
        .into_iter()
        .filter_map(|event| {
            let seconds = event.start.naive_local().and_utc().timestamp();
            let time = jiff::Timestamp::from_second(seconds).ok()?;
            Some(TimeZone::UTC.to_datetime(time))
        })
        .collect()
}

/// A later start that gives the same days and times from `from` on, so that
/// years of a daily event don't have to be gone through. It is before `from`
/// itself, because a start counts even if the rule would leave it out.
fn nearer(start: DateTime, rule: &ICalendarRecurrenceRule, from: DateTime) -> DateTime {
    let step = i64::from(rule.interval.unwrap_or(1).max(1));
    let step = match rule.freq {
        ICalendarFrequency::Daily => step,
        ICalendarFrequency::Weekly => step * 7,
        // These are few, or have steps that days don't fit into.
        ICalendarFrequency::Yearly
        | ICalendarFrequency::Monthly
        | ICalendarFrequency::Hourly
        | ICalendarFrequency::Minutely
        | ICalendarFrequency::Secondly => return start,
    };
    let days = from.duration_since(start).as_secs() / DAY_SECONDS;
    let steps = days / step - 1;
    if steps < 1 {
        return start;
    }
    start.checked_add((steps * step).days()).unwrap_or(start)
}

fn length(event: &ICalendarComponent, start: &When, zones: &Zones) -> Length {
    let end = event
        .property(&ICalendarProperty::Dtend)
        .and_then(|entry| zones.first(entry));
    let duration = event
        .property(&ICalendarProperty::Duration)
        .and_then(|entry| entry.values.first())
        .and_then(|value| match value {
            ICalendarValue::Duration(duration) => Some(duration.as_seconds().max(0)),
            _ => None,
        });
    if let When::Day(first) = start {
        // The end is the day after the last one.
        let days = match (end, duration) {
            (Some(end), _) => i64::from((end.wall().date() - *first).get_days()),
            (None, Some(seconds)) => seconds / DAY_SECONDS,
            (None, None) => 1,
        };
        return Length::Days(days.max(1));
    }
    let utc = TimeZone::UTC;
    let between = end.and_then(|end| match (start.at(&utc)?, end.at(&utc)?) {
        (At::Time(start), At::Time(end)) => Some(end.duration_since(start)),
        (At::Day(_), _) | (_, At::Day(_)) => None,
    });
    let length = between.or_else(|| duration.map(SignedDuration::from_secs));
    Length::Time(length.unwrap_or_default().max(SignedDuration::ZERO))
}

fn span(start: &When, length: Length, here: &TimeZone) -> Option<Span> {
    match (start.at(here)?, length) {
        (At::Day(first), Length::Days(days)) => Some(Span::Days {
            first,
            last: first.checked_add((days - 1).days()).ok()?,
        }),
        (At::Day(first), Length::Time(_)) => Some(Span::Days { first, last: first }),
        (At::Time(start), length) => {
            let length = match length {
                Length::Time(length) => length,
                Length::Days(days) => SignedDuration::from_hours(days.checked_mul(24)?),
            };
            Some(Span::Times {
                start: here.to_datetime(start),
                end: here.to_datetime(start.checked_add(length).ok()?),
            })
        }
    }
}

/// The exact moment. The same on every computer, except for times without a zone.
fn moment(when: &When, here: &TimeZone) -> Arc<str> {
    match (when, when.at(here)) {
        (When::Floating(time), _) => time.to_string().into(),
        (_, Some(At::Day(day))) => day.to_string().into(),
        (_, Some(At::Time(time))) => time.to_string().into(),
        (_, None) => Arc::default(),
    }
}

/// Whether a rule can happen more than once on a day.
fn is_often(rule: &ICalendarRecurrenceRule) -> bool {
    let many = [&rule.byhour, &rule.byminute, &rule.bysecond];
    rule.freq > ICalendarFrequency::Daily || many.iter().any(|times| times.len() > 1)
}

fn name(file: &ICalendar) -> Option<Arc<str>> {
    let root = file.components.first()?;
    let entry = root.entries.iter().find(|entry| match &entry.name {
        ICalendarProperty::Name => true,
        ICalendarProperty::Other(name) => name.eq_ignore_ascii_case("X-WR-CALNAME"),
        _ => false,
    })?;
    let name = entry.values.first()?.as_text()?.trim();
    (!name.is_empty()).then(|| name.into())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
