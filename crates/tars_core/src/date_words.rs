//! Dates that people type, such as "tomorrow" and "next Wednesday".

use jiff::{
    ToSpan as _,
    civil::{Date, Time, Weekday},
};

const WEEKDAYS: [(&str, Weekday); 7] = [
    ("monday", Weekday::Monday),
    ("tuesday", Weekday::Tuesday),
    ("wednesday", Weekday::Wednesday),
    ("thursday", Weekday::Thursday),
    ("friday", Weekday::Friday),
    ("saturday", Weekday::Saturday),
    ("sunday", Weekday::Sunday),
];
const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
/// Typing this much of a name is enough, such as "wed" or "dec".
const SHORTEST: usize = 3;

/// How a date reads in the text. Days near `today` get a word.
pub fn date_label(date: Date, today: Date) -> String {
    match (date - today).get_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        _ => date.strftime("%-d %B %Y").to_string(),
    }
}

/// Like [`date_label`], with the time if there is one.
pub fn moment_label(date: Date, time: Option<Time>, today: Date) -> String {
    let date = date_label(date, today);
    match time {
        Some(time) => format!("{date} {}", time.strftime("%H:%M")),
        None => date,
    }
}

/// Reads a date, or `None` if the text is not one yet.
pub fn parse_date(text: &str, today: Date) -> Option<Date> {
    let text = text.trim().to_lowercase().replace(',', " ");
    let words: Vec<&str> = text.split_whitespace().collect();
    match words[..] {
        [word] => one_word(word, today),
        ["next", "week"] => today.checked_add(1.week()).ok(),
        ["next", "month"] => today.checked_add(1.month()).ok(),
        ["next", "year"] => today.checked_add(1.year()).ok(),
        ["last", "week"] => today.checked_sub(1.week()).ok(),
        ["last", "month"] => today.checked_sub(1.month()).ok(),
        ["last", "year"] => today.checked_sub(1.year()).ok(),
        // The one in the week after this one, as people usually mean it.
        ["next", day] => {
            let start =
                today.checked_sub(i64::from(today.weekday().to_monday_zero_offset()).days());
            let days = 7 + i64::from(weekday(day)?.to_monday_zero_offset());
            start.ok()?.checked_add(days.days()).ok()
        }
        ["last", day] => today.nth_weekday(-1, weekday(day)?).ok(),
        ["this", day] => one_word(day, today),
        ["in", count, unit] => {
            let count: i64 = match count {
                "a" | "an" | "one" => 1,
                count => count
                    .parse()
                    .ok()
                    .filter(|count| (0..10_000).contains(count))?,
            };
            let span = match unit.strip_suffix('s').unwrap_or(unit) {
                "day" => count.days(),
                "week" => count.weeks(),
                "month" => count.months(),
                "year" => count.years(),
                _ => return None,
            };
            today.checked_add(span).ok()
        }
        [first, second] => day_and_month(first, second, None, today),
        [first, second, year] => day_and_month(first, second, Some(year), today),
        _ => None,
    }
}

fn one_word(word: &str, today: Date) -> Option<Date> {
    match word {
        "today" | "now" => Some(today),
        "tomorrow" => today.tomorrow().ok(),
        "yesterday" => today.yesterday().ok(),
        _ => match weekday(word) {
            Some(day) => today.nth_weekday(1, day).ok(),
            None => numbers(word, today),
        },
    }
}

fn weekday(word: &str) -> Option<Weekday> {
    WEEKDAYS
        .into_iter()
        .find(|(name, _)| word.len() >= SHORTEST && name.starts_with(word))
        .map(|(_, day)| day)
}

/// "2026-12-27", "27/12" or "27.12.2026". The day comes first, except in the
/// form that starts with a year.
fn numbers(word: &str, today: Date) -> Option<Date> {
    let parts: Vec<i16> = word
        .split(['-', '/', '.'])
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let (year, month, day) = match parts[..] {
        [year, month, day] if year > 31 => (year, month, day),
        [day, month, year] => (if year < 100 { year + 2000 } else { year }, month, day),
        [day, month] => (today.year(), month, day),
        _ => return None,
    };
    Date::new(year, month.try_into().ok()?, day.try_into().ok()?).ok()
}

/// The number of a month that is written out or shortened.
pub(crate) fn month_number(word: &str) -> Option<i8> {
    let index = MONTHS
        .iter()
        .position(|name| word.len() >= SHORTEST && name.starts_with(word))?;
    i8::try_from(index + 1).ok()
}

/// "27 December", "Dec 27" and the same with a year.
fn day_and_month(first: &str, second: &str, year: Option<&str>, today: Date) -> Option<Date> {
    let day = |word: &str| -> Option<i8> {
        word.trim_end_matches(|char: char| char.is_ascii_alphabetic())
            .parse()
            .ok()
    };
    let (month, day) = match (month_number(first), month_number(second)) {
        (Some(month), _) => (month, day(second)?),
        (None, Some(month)) => (month, day(first)?),
        (None, None) => return None,
    };
    let year = match year {
        Some(year) => year.parse().ok().filter(|year| *year > 999)?,
        None => today.year(),
    };
    Date::new(year, month, day).ok()
}

/// Dates to offer while `typed` is not finished, with what to call each.
pub fn suggest_dates(typed: &str, today: Date) -> Vec<(String, Date)> {
    let typed = typed.trim().to_lowercase();
    if let Some(date) = parse_date(&typed, today) {
        let label = match date_label(date, today).as_str() {
            word @ ("Today" | "Tomorrow" | "Yesterday") => word.to_owned(),
            _ => date.strftime("%A, %-d %B %Y").to_string(),
        };
        return vec![(label, date)];
    }
    let near = ["Today", "Tomorrow", "Yesterday"].map(str::to_owned);
    let next = WEEKDAYS
        .iter()
        // Only once "next" is being typed, or there would be too many.
        .filter(|_| typed.starts_with("nex"))
        .map(|(name, _)| format!("Next {}{}", name[..1].to_uppercase(), &name[1..]));
    near.into_iter()
        .chain(next)
        .filter(|name| name.to_lowercase().starts_with(&typed))
        .filter_map(|name| {
            let date = parse_date(&name, today)?;
            Some((name, date))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    /// A Saturday.
    const TODAY: Date = date(2026, 12, 26);

    #[test]
    fn dates_are_read_as_people_type_them() {
        for (text, expected) in [
            ("today", TODAY),
            ("Tomorrow", date(2026, 12, 27)),
            ("yesterday", date(2026, 12, 25)),
            ("wednesday", date(2026, 12, 30)),
            ("wed", date(2026, 12, 30)),
            ("Next Wednesday", date(2026, 12, 30)),
            ("next saturday", date(2027, 1, 2)),
            ("last friday", date(2026, 12, 25)),
            ("next week", date(2027, 1, 2)),
            ("next month", date(2027, 1, 26)),
            ("in 3 days", date(2026, 12, 29)),
            ("in a week", date(2027, 1, 2)),
            ("27 dec", date(2026, 12, 27)),
            ("Dec 27th, 2027", date(2027, 12, 27)),
            ("2027-01-31", date(2027, 1, 31)),
            ("5/1", date(2026, 1, 5)),
            ("5.1.27", date(2027, 1, 5)),
        ] {
            assert_eq!(parse_date(text, TODAY), Some(expected), "{text}");
        }
        for text in ["", "next", "in x days", "31 feb", "we", "99/99", "buy milk"] {
            assert_eq!(parse_date(text, TODAY), None, "{text}");
        }
    }

    #[test]
    fn next_weekday_is_in_the_following_week() {
        let monday = date(2026, 12, 21);
        assert_eq!(parse_date("wednesday", monday), Some(date(2026, 12, 23)));
        assert_eq!(
            parse_date("next wednesday", monday),
            Some(date(2026, 12, 30))
        );
    }

    #[test]
    fn suggestions_start_with_what_was_typed() {
        let names = |typed| -> Vec<String> {
            suggest_dates(typed, TODAY)
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        };
        assert_eq!(names(""), ["Today", "Tomorrow", "Yesterday"]);
        assert_eq!(names("to"), ["Today", "Tomorrow"]);
        assert_eq!(names("next w"), ["Next Wednesday"]);
        assert_eq!(names("dec 31"), ["Thursday, 31 December 2026"]);
        assert!(names("plan").is_empty());
    }

    #[test]
    fn near_days_have_names() {
        assert_eq!(date_label(TODAY, TODAY), "Today");
        assert_eq!(date_label(date(2027, 1, 1), TODAY), "1 January 2027");
    }
}
