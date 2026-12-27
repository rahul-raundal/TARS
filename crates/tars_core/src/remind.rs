//! Reminders about a date.

use jiff::{
    ToSpan as _,
    civil::{Date, DateTime, Time},
};
use serde::{Deserialize, Serialize};

const DAY: u32 = 24 * 60;

/// How long before a date to remind the user of it, in minutes.
///
/// A date without a time counts as 9 in the morning.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Remind(pub u32);

impl Remind {
    /// The choices for a date with a time.
    pub const WITH_TIME: [Self; 9] = [
        Self(0),
        Self(5),
        Self(10),
        Self(15),
        Self(30),
        Self(60),
        Self(120),
        Self(DAY),
        Self(2 * DAY),
    ];
    /// The choices for a date without one.
    pub const WITHOUT_TIME: [Self; 4] = [Self(0), Self(DAY), Self(2 * DAY), Self(7 * DAY)];

    pub const fn choices(has_time: bool) -> &'static [Self] {
        if has_time {
            &Self::WITH_TIME
        } else {
            &Self::WITHOUT_TIME
        }
    }

    pub fn label(self, has_time: bool) -> String {
        let count = |count: u32, unit: &str| {
            let plural = if count == 1 { "" } else { "s" };
            format!("{count} {unit}{plural} before")
        };
        let label = match self.0 {
            0 if has_time => return "At the time".into(),
            0 => "On the day".into(),
            minutes if minutes.is_multiple_of(7 * DAY) => count(minutes / (7 * DAY), "week"),
            minutes if minutes.is_multiple_of(DAY) => count(minutes / DAY, "day"),
            minutes if minutes.is_multiple_of(60) => count(minutes / 60, "hour"),
            minutes => count(minutes, "minute"),
        };
        if has_time {
            label
        } else {
            format!("{label}, 09:00")
        }
    }

    /// When to remind, as clocks show it. `None` before the start of time.
    pub fn at(self, date: Date, time: Option<Time>) -> Option<DateTime> {
        date.to_datetime(time.unwrap_or(Time::constant(9, 0, 0, 0)))
            .checked_sub(i64::from(self.0).minutes())
            .ok()
    }
}

/// Reads "tomorrow at 9:30" and the like. A time may follow any date that
/// [`crate::parse_date`] knows, or stand alone for the next time it is so late.
pub fn parse_moment(text: &str, now: DateTime) -> Option<(Date, Option<Time>)> {
    let text = text.trim();
    if let Some(date) = crate::parse_date(text, now.date()) {
        return Some((date, None));
    }
    // "9 pm" is two words, so both ways to split are tried.
    let starts = text.char_indices().filter(|(_, char)| *char == ' ');
    for (at, _) in starts {
        let (date, time) = (&text[..at], &text[at + 1..]);
        let date = date.trim().trim_end_matches(" at").trim_end_matches(',');
        if let (Some(date), Some(time)) = (crate::parse_date(date, now.date()), parse_time(time)) {
            return Some((date, Some(time)));
        }
    }
    let time = parse_time(text.strip_prefix("at ").unwrap_or(text))?;
    let date = if time > now.time() {
        now.date()
    } else {
        now.date().tomorrow().ok()?
    };
    Some((date, Some(time)))
}

/// "9:30", "9am", "9 pm" or "21:00". A number alone is not a time.
pub fn parse_time(text: &str) -> Option<Time> {
    let text = text.trim().to_lowercase();
    let (number, half) = match (text.strip_suffix("am"), text.strip_suffix("pm")) {
        (Some(number), _) => (number.trim(), Some(0)),
        (_, Some(number)) => (number.trim(), Some(12)),
        (None, None) => (text.as_str(), None),
    };
    let (hour, minute) = match number.split_once([':', '.']) {
        Some((hour, minute)) if minute.len() == 2 => (hour, minute.parse().ok()?),
        Some(_) => return None,
        None if half.is_some() => (number, 0),
        None => return None,
    };
    let hour: i8 = hour.parse().ok()?;
    let hour = match half {
        Some(half) => (1..=12).contains(&hour).then_some(hour % 12 + half)?,
        None => hour,
    };
    Time::new(hour, minute, 0, 0).ok()
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};

    use super::*;

    #[test]
    fn moments_are_read_as_people_type_them() {
        // A Saturday.
        let now = date(2026, 12, 26).at(15, 0, 0, 0);
        let (today, tomorrow) = (date(2026, 12, 26), date(2026, 12, 27));
        let at = |hour, minute| Some(time(hour, minute, 0, 0));
        for (text, expected) in [
            ("tomorrow", Some((tomorrow, None))),
            ("tomorrow at 9:30", Some((tomorrow, at(9, 30)))),
            ("Tomorrow, 9 PM", Some((tomorrow, at(21, 0)))),
            ("tomorrow 12am", Some((tomorrow, at(0, 0)))),
            ("next wednesday 8:05", Some((date(2026, 12, 30), at(8, 5)))),
            ("5pm", Some((today, at(17, 0)))),
            ("at 9:00", Some((tomorrow, at(9, 0)))),
            ("9", None),
            ("13pm", None),
            ("tomorrow 25:00", None),
            ("buy milk", None),
            ("", None),
        ] {
            assert_eq!(parse_moment(text, now), expected, "{text}");
        }
    }

    #[test]
    fn a_date_without_a_time_reminds_in_the_morning() {
        let day = date(2026, 3, 1);
        let at = |minutes, time| Remind(minutes).at(day, time).unwrap().to_string();
        assert_eq!(at(0, None), "2026-03-01T09:00:00");
        assert_eq!(at(DAY, None), "2026-02-28T09:00:00");
        assert_eq!(at(30, Some(time(0, 15, 0, 0))), "2026-02-28T23:45:00");
        assert_eq!(Remind(0).label(false), "On the day, 09:00");
        assert_eq!(Remind(60).label(true), "1 hour before");
        assert_eq!(Remind(2 * DAY).label(true), "2 days before");
    }
}
