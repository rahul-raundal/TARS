//! Calendars and timelines: their settings, and which days are where.

use jiff::{
    ToSpan as _,
    civil::{Date, DateTime, Time},
};
use serde::{Deserialize, Serialize};
use tars_core::PropertyId;

use crate::{DateValue, Moment, Property, PropertyType, Row, Schema, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Calendar {
    /// The first date of the database if there is none.
    pub date: Option<PropertyId>,
    pub span: CalendarSpan,
    pub weekends: bool,
}

impl Default for Calendar {
    fn default() -> Self {
        Self {
            date: None,
            span: CalendarSpan::Month,
            weekends: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarSpan {
    #[default]
    Month,
    Week,
}

impl CalendarSpan {
    pub const ALL: [Self; 2] = [Self::Month, Self::Week];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Month => "Month",
            Self::Week => "Week",
        }
    }

    /// The same place in the next span, or the one before.
    pub fn step(self, date: Date, forward: bool) -> Date {
        let sign = if forward { 1 } else { -1 };
        let moved = match self {
            Self::Month => date.first_of_month().checked_add(sign.months()),
            Self::Week => date.checked_add(sign.weeks()),
        };
        moved.unwrap_or(date)
    }

    /// The weeks that are shown around a day. Each starts on a Monday.
    pub fn weeks(self, around: Date) -> Vec<Date> {
        let first = match self {
            Self::Month => around.first_of_month(),
            Self::Week => around,
        };
        let last = match self {
            Self::Month => around.last_of_month(),
            Self::Week => around,
        };
        let mut weeks = vec![monday(first)];
        while let Some(week) = weeks.last()
            && let Ok(next) = week.checked_add(1.week())
            && next <= last
        {
            weeks.push(next);
        }
        weeks
    }
}

pub fn monday(date: Date) -> Date {
    let back = i64::from(date.weekday().to_monday_zero_offset());
    date.checked_sub(back.days()).unwrap_or(date)
}

/// Days between two dates.
pub fn days_between(from: Date, to: Date) -> i32 {
    (to - from).get_days()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timeline {
    /// The first date of the database if there is none.
    pub start: Option<PropertyId>,
    /// Another property for the end, or else the end of the same one.
    pub end: Option<PropertyId>,
    pub scale: Scale,
    /// Whether a table is beside it.
    pub table: bool,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            start: None,
            end: None,
            scale: Scale::Month,
            table: true,
        }
    }
}

/// How much time a timeline shows at once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    Hours,
    Day,
    Week,
    TwoWeeks,
    #[default]
    Month,
    Quarter,
    Year,
}

impl Scale {
    pub const ALL: [Self; 7] = [
        Self::Hours,
        Self::Day,
        Self::Week,
        Self::TwoWeeks,
        Self::Month,
        Self::Quarter,
        Self::Year,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hours => "Hours",
            Self::Day => "Day",
            Self::Week => "Week",
            Self::TwoWeeks => "2 weeks",
            Self::Month => "Month",
            Self::Quarter => "Quarter",
            Self::Year => "Year",
        }
    }

    /// How wide a day is, in pixels.
    pub const fn day_width(self) -> f32 {
        match self {
            Self::Hours => 1920.,
            Self::Day => 720.,
            Self::Week => 140.,
            Self::TwoWeeks => 72.,
            Self::Month => 36.,
            Self::Quarter => 12.,
            Self::Year => 3.2,
        }
    }

    /// Names for parts of the time that is shown: larger ones, and smaller ones
    /// under them.
    pub fn marks(self, from: Date, to: Date) -> (Vec<Mark>, Vec<Mark>) {
        let every = |first: Date, span: jiff::Span, pattern: &str| -> Vec<Mark> {
            let mut marks = Vec::new();
            let mut at = first.to_datetime(Time::midnight());
            let end = to.to_datetime(Time::midnight());
            // Bounded, in case someone asks for a very long time.
            while at <= end && marks.len() < MOST_MARKS {
                marks.push(Mark {
                    at,
                    label: at.strftime(pattern).to_string(),
                });
                match at.checked_add(span) {
                    Ok(next) => at = next,
                    Err(_) => break,
                }
            }
            marks
        };
        let months = || every(from.first_of_month(), 1.month(), "%B %Y");
        let days = || every(from, 1.day(), "%A %-d %B %Y");
        match self {
            Self::Hours => (days(), every(from, 1.hour(), "%H:%M")),
            Self::Day => (days(), every(from, 3.hours(), "%H:%M")),
            Self::Week | Self::TwoWeeks => (months(), every(from, 1.day(), "%a %-d")),
            Self::Month => (months(), every(from, 1.day(), "%-d")),
            Self::Quarter => (months(), every(monday(from), 1.week(), "%-d")),
            Self::Year => (
                every(from.first_of_year(), 1.year(), "%Y"),
                every(from.first_of_month(), 1.month(), "%b"),
            ),
        }
    }

    /// Whether times of the day can be seen.
    pub const fn has_times(self) -> bool {
        matches!(self, Self::Hours | Self::Day)
    }
}

/// Where a part of the time starts on a timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub at: DateTime,
    pub label: String,
}

const MOST_MARKS: usize = 400;
const DAY_MINUTES: i64 = 24 * 60;

/// How many days after the start of `origin` something is.
pub fn days_after(origin: Date, at: DateTime) -> f64 {
    let since = at.duration_since(origin.to_datetime(Time::midnight()));
    since.as_secs_f64() / 86_400.
}

fn moved(moment: Moment, minutes: i64) -> Option<Moment> {
    let at = moment.at().checked_add(minutes.minutes()).ok()?;
    Some(Moment {
        date: at.date(),
        time: moment.time.map(|_| at.time()),
    })
}

/// Dates without a time only move by whole days.
fn step(moment: Moment, minutes: i64) -> i64 {
    if moment.time.is_some() {
        return minutes;
    }
    let half = DAY_MINUTES / 2;
    (minutes + half).div_euclid(DAY_MINUTES) * DAY_MINUTES
}

impl DateValue {
    /// The moment after it, which is the next day if there is no time.
    pub fn over(&self) -> DateTime {
        let last = self.last();
        let next = last.date.tomorrow().ok().filter(|_| last.time.is_none());
        next.map_or_else(|| last.at(), |next| next.to_datetime(Time::midnight()))
    }

    /// The same length, but earlier or later. `None` past the end of time.
    pub fn moved(&self, minutes: i64) -> Option<Self> {
        let minutes = step(self.start, minutes);
        let end = match self.end {
            Some(end) => Some(moved(end, minutes)?),
            None => None,
        };
        Some(Self {
            start: moved(self.start, minutes)?,
            end,
            remind: self.remind,
        })
    }

    /// Another start or end. They never change places.
    pub fn resized(&self, is_end: bool, minutes: i64) -> Option<Self> {
        let (start, end) = (self.start, self.last());
        let (start, end) = if is_end {
            (start, moved(end, step(end, minutes))?.max(start))
        } else {
            (moved(start, step(start, minutes))?.min(end), end)
        };
        Some(Self {
            start,
            end: (end != start).then_some(end),
            remind: self.remind,
        })
    }
}

/// An item from one time to another, which can be on several days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lane {
    /// The first day and the last one, from the start of the week.
    pub first: usize,
    pub last: usize,
    /// How far down it is.
    pub lane: usize,
    /// Whether it began before this week, or goes on after it.
    pub from_before: bool,
    pub goes_on: bool,
}

/// Puts items of a week below each other where they would overlap. An item
/// that is not in the week gets `None`.
pub fn lanes(week: Date, items: &[DateValue]) -> Vec<Option<Lane>> {
    let mut placed: Vec<Option<Lane>> = vec![None; items.len()];
    let mut order: Vec<_> = (0..items.len()).collect();
    // Longer items first, so that they stay in one line.
    order.sort_by_key(|index| {
        let item = items[*index];
        let days = days_between(item.start.date, item.last().date);
        (item.start.date.max(week), -days, item.start.time)
    });
    let mut taken: Vec<[bool; 7]> = Vec::new();
    for index in order {
        let item = items[index];
        let start = days_between(week, item.start.date);
        let end = days_between(week, item.last().date);
        if end < 0 || start > 6 {
            continue;
        }
        let first = start.clamp(0, 6) as usize;
        let last = end.clamp(0, 6) as usize;
        let is_free = |days: &[bool; 7]| !days[first..=last].contains(&true);
        let lane = taken.iter().position(is_free).unwrap_or_else(|| {
            taken.push([false; 7]);
            taken.len() - 1
        });
        taken[lane][first..=last].fill(true);
        placed[index] = Some(Lane {
            first,
            last,
            lane,
            from_before: start < 0,
            goes_on: end > 6,
        });
    }
    placed
}

impl Schema {
    /// The date that a calendar or timeline uses: the chosen one, or the first.
    pub fn date_or_first(&self, chosen: Option<PropertyId>) -> Option<&Property> {
        let is_date = |property: &&Property| property.kind.acts_as().is_date();
        chosen
            .and_then(|id| self.property(id))
            .filter(is_date)
            .or_else(|| {
                let own = |property: &&Property| property.kind.kind() == PropertyType::Date;
                self.live().find(own).or_else(|| self.live().find(is_date))
            })
    }
}

/// The time of a row, from one property or from two.
pub fn time_of_row(
    row: &Row,
    start: &Property,
    end: Option<&Property>,
    zone: &jiff::tz::TimeZone,
) -> Option<DateValue> {
    let date = |property: &Property| match row.cell(property, zone).as_deref() {
        Some(Value::Date(date)) => Some(*date),
        _ => None,
    };
    let from = date(start);
    let Some(end) = end else {
        return from;
    };
    let from = from?;
    let end = date(end).map(|end| end.last());
    let date = DateValue {
        start: from.start,
        end: end.filter(|end| *end != from.start),
        remind: None,
    };
    Some(date.in_order())
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};

    use super::*;

    fn timed(day: i8, hour: i8) -> Moment {
        Moment {
            date: date(2026, 12, day),
            time: Some(time(hour, 0, 0, 0)),
        }
    }

    #[test]
    fn dates_move_by_days_and_times_by_minutes() {
        let days = DateValue {
            start: date(2026, 12, 30).into(),
            end: Some(date(2027, 1, 2).into()),
            remind: None,
        };
        // Less than half a day is not a move.
        assert_eq!(days.moved(600), Some(days));
        let moved = days.moved(-900).unwrap();
        assert_eq!(moved.start.date, date(2026, 12, 29));
        assert_eq!(moved.last().date, date(2027, 1, 1));
        let meeting = DateValue {
            start: timed(5, 22),
            end: Some(timed(5, 23)),
            remind: None,
        };
        let moved = meeting.moved(90).unwrap();
        assert_eq!(moved.start.time, Some(time(23, 30, 0, 0)));
        assert_eq!(moved.last().date, date(2026, 12, 6));
    }

    #[test]
    fn an_end_never_goes_before_the_start() {
        let one = DateValue::on(date(2026, 12, 5).into());
        let longer = one.resized(true, 2 * DAY_MINUTES).unwrap();
        assert_eq!(longer.last().date, date(2026, 12, 7));
        assert_eq!(longer.resized(true, -9 * DAY_MINUTES), Some(one));
        let late = longer.resized(false, 9 * DAY_MINUTES).unwrap();
        assert_eq!(late, DateValue::on(date(2026, 12, 7).into()));
        assert_eq!(one.over(), date(2026, 12, 6).at(0, 0, 0, 0));
        assert_eq!(DateValue::on(timed(5, 9)).over(), timed(5, 9).at());
    }

    #[test]
    fn every_scale_names_its_parts() {
        let (from, to) = (date(2026, 12, 30), date(2027, 1, 14));
        for scale in Scale::ALL {
            let (large, small) = scale.marks(from, to);
            assert!(!large.is_empty() && small.len() >= large.len(), "{scale:?}");
            // Nothing is left without a name at the start.
            assert!(days_after(from, large[0].at) <= 0.);
        }
        let (large, small) = Scale::Month.marks(from, to);
        let large: Vec<_> = large.iter().map(|mark| mark.label.as_str()).collect();
        assert_eq!(large, ["December 2026", "January 2027"]);
        assert_eq!((small[0].label.as_str(), small.len()), ("30", 16));
    }
}
