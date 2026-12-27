use jiff::{
    Timestamp,
    civil::{Date, DateTime},
    tz::TimeZone,
};
use tars_core::DateGroup;

/// How long notes stay in Recently Deleted.
pub(crate) const DAYS_IN_TRASH: i64 = 30;
const MILLIS_PER_DAY: i64 = 24 * 60 * 60 * 1000;

pub(crate) fn today() -> Date {
    local_date(Timestamp::now())
}

/// The time that the clock on the wall shows.
pub(crate) fn now_here() -> DateTime {
    TimeZone::system().to_datetime(Timestamp::now())
}

/// A date as the user can type it, such as `6 Mar 2026`.
pub(crate) fn typed(date: Date) -> String {
    date.strftime("%-d %b %Y").to_string()
}

pub(crate) fn local_date(time: Timestamp) -> Date {
    time.to_zoned_datetime(TimeZone::system()).date()
}

/// The short date in a note's row: a time for today, then a weekday, then a date.
pub(crate) fn short(time: Timestamp, today: Date) -> String {
    let time = time.to_zoned_datetime(TimeZone::system());
    let format = match DateGroup::new(time.date(), today) {
        DateGroup::Today => "%H:%M",
        DateGroup::Yesterday => return "Yesterday".into(),
        DateGroup::Previous7Days => "%A",
        DateGroup::Previous30Days | DateGroup::Month(_) => "%-d %b",
        DateGroup::Year(_) => "%-d %b %Y",
    };
    time.strftime(format).to_string()
}

/// The full date at the top of a note.
pub(crate) fn long(time: Timestamp) -> String {
    time.to_zoned_datetime(TimeZone::system())
        .strftime("%-d %B %Y at %H:%M")
        .to_string()
}

/// Such as `6 March 2026`.
pub(crate) fn day(time: Timestamp) -> String {
    local_date(time).strftime("%-d %B %Y").to_string()
}

/// Notes deleted before this moment are removed for good.
pub(crate) fn trash_limit(now: Timestamp) -> Option<Timestamp> {
    Timestamp::from_millisecond(now.as_millisecond() - DAYS_IN_TRASH * MILLIS_PER_DAY).ok()
}

pub(crate) fn days_left(deleted_at: Timestamp, now: Timestamp) -> i64 {
    let elapsed = now.as_millisecond() - deleted_at.as_millisecond();
    (DAYS_IN_TRASH - elapsed / MILLIS_PER_DAY).clamp(0, DAYS_IN_TRASH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleted_notes_count_down_from_30_days() {
        let day = MILLIS_PER_DAY / 1000;
        let at = |seconds| Timestamp::from_second(seconds).unwrap();
        assert_eq!(days_left(at(0), at(0)), 30);
        assert_eq!(days_left(at(0), at(day * 29 + 1)), 1);
        assert_eq!(days_left(at(0), at(day * 40)), 0);
        assert_eq!(trash_limit(at(day * 30)), Some(at(0)));
    }

    #[test]
    fn older_dates_show_more_detail() {
        let today = local_date(Timestamp::now());
        let old = Timestamp::from_second(1_000_000_000).unwrap();
        assert!(short(old, today).ends_with("2001"));
        assert!(short(Timestamp::now(), today).contains(':'));
    }
}
