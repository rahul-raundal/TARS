//! Reads searches in everyday words, such as "notes created last week".

use jiff::{ToSpan, civil::Date};

use crate::date_words::{month_number, parse_date};

/// The first and the last day of some time. Either can be open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Days {
    pub first: Option<Date>,
    pub last: Option<Date>,
}

impl Days {
    fn between(first: Date, last: Date) -> Self {
        Self {
            first: Some(first),
            last: Some(last),
        }
    }

    pub fn contains(self, date: Date) -> bool {
        self.first.is_none_or(|first| first <= date) && self.last.is_none_or(|last| date <= last)
    }
}

/// What notes can have, as people ask for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Having {
    Checklists,
    UntickedToDos,
    Links,
    Tags,
    Attachments,
    Lock,
}

/// A search in everyday words, taken apart.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchWords {
    pub created: Option<Days>,
    pub edited: Option<Days>,
    pub having: Option<Having>,
    /// The words that are left to look for.
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verb {
    Created,
    Edited,
}

/// Words that only introduce the rest of a search.
const FILLERS: [&str; 22] = [
    "a", "all", "any", "about", "find", "for", "i", "me", "my", "note", "notes", "page", "pages",
    "search", "show", "that", "the", "was", "were", "which", "with", "have",
];
const LONGEST_DATE: usize = 5;

/// Takes a search apart. `None` if it only holds words to look for.
pub fn read_search(typed: &str, today: Date) -> Option<SearchWords> {
    let lower = typed.to_lowercase();
    let mut words: Vec<&str> = lower
        .split_whitespace()
        .map(|word| word.trim_matches([',', '?', '.', '!']))
        .filter(|word| !word.is_empty())
        .collect();
    let mut found = SearchWords::default();
    while let Some(at) = words.iter().position(|word| verb(word).is_some()) {
        let days = days_after(&words[at + 1..], today);
        let (Some(verb), Some((days, used))) = (verb(words[at]), days) else {
            break;
        };
        match verb {
            Verb::Created => found.created = Some(days),
            Verb::Edited => found.edited = Some(days),
        }
        words.drain(at..=at + used);
    }
    if let Some((having, place)) = having(&words) {
        found.having = Some(having);
        words.drain(place);
    }
    if found == SearchWords::default() {
        return None;
    }
    words.retain(|word| !FILLERS.contains(word));
    found.text = words.join(" ");
    Some(found)
}

fn verb(word: &str) -> Option<Verb> {
    match word {
        "created" | "made" | "written" | "added" | "wrote" => Some(Verb::Created),
        "edited" | "modified" | "changed" | "updated" => Some(Verb::Edited),
        _ => None,
    }
}

/// Reads the time at the start of some words, and says how many it took.
fn days_after(words: &[&str], today: Date) -> Option<(Days, usize)> {
    let longest = words.len().min(LONGEST_DATE);
    (1..=longest)
        .rev()
        .find_map(|count| Some((days(&words[..count], today)?, count)))
}

fn days(words: &[&str], today: Date) -> Option<Days> {
    match *words {
        ["before", ref rest @ ..] => Some(Days {
            first: None,
            last: period(rest, today)?.first?.yesterday().ok(),
        }),
        ["after", ref rest @ ..] => Some(Days {
            first: period(rest, today)?.last?.tomorrow().ok(),
            last: None,
        }),
        ["since", ref rest @ ..] => Some(Days {
            first: period(rest, today)?.first,
            last: None,
        }),
        ["in" | "on" | "from" | "during", ref rest @ ..] => period(rest, today),
        _ => period(words, today),
    }
}

/// "last week", "this month", "june", "june 2025", "june from last year",
/// "last 10 days", "2025" or a day.
fn period(words: &[&str], today: Date) -> Option<Days> {
    let words = match *words {
        ["the", ref rest @ ..] => rest,
        _ => words,
    };
    match *words {
        ["this", unit] => unit_around(unit, 0, today),
        ["last" | "previous", unit] => {
            unit_around(unit, -1, today).or_else(|| one_day(words, today))
        }
        ["last" | "past" | "previous", count, unit] => {
            let count = number(count)?;
            let back = match unit.trim_end_matches('s') {
                "day" => count.days(),
                "week" => count.weeks(),
                "month" => count.months(),
                "year" => count.years(),
                _ => return None,
            };
            // Today is one of the days.
            let first = today.checked_sub(back).ok()?.tomorrow().ok()?;
            Some(Days::between(first, today))
        }
        [month, "last", "year"] | [month, "from" | "of" | "in", "last", "year"] => {
            whole_month(today.year().checked_sub(1)?, month_number(month)?)
        }
        [month, "this", "year"] | [month, "from" | "of" | "in", "this", "year"] => {
            whole_month(today.year(), month_number(month)?)
        }
        [month, year] if month_number(month).is_some() && year.len() == 4 => {
            whole_month(year.parse().ok()?, month_number(month)?)
        }
        [year] if year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit()) => {
            whole_year(year.parse().ok()?)
        }
        [month] if month_number(month).is_some() => {
            // The last one that has begun.
            let month = month_number(month)?;
            let back = i16::from(month > today.month());
            whole_month(today.year().checked_sub(back)?, month)
        }
        _ => one_day(words, today),
    }
}

fn one_day(words: &[&str], today: Date) -> Option<Days> {
    let day = parse_date(&words.join(" "), today)?;
    Some(Days::between(day, day))
}

fn number(word: &str) -> Option<i64> {
    const NAMES: [&str; 12] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve",
    ];
    let named = NAMES.iter().position(|name| *name == word);
    let number = match named {
        Some(index) => i64::try_from(index).ok()? + 1,
        None => word.parse().ok()?,
    };
    (1..10_000).contains(&number).then_some(number)
}

/// The week, month or year that is `step` away from the one with `today`.
fn unit_around(unit: &str, step: i64, today: Date) -> Option<Days> {
    match unit {
        "week" => {
            let since = i64::from(today.weekday().to_monday_zero_offset());
            let first = today.checked_add((step * 7 - since).days()).ok()?;
            Some(Days::between(first, first.checked_add(6.days()).ok()?))
        }
        "month" => {
            let first = today.first_of_month().checked_add(step.months()).ok()?;
            Some(Days::between(first, first.last_of_month()))
        }
        "year" => {
            let first = today.first_of_year().checked_add(step.years()).ok()?;
            Some(Days::between(first, first.last_of_year()))
        }
        _ => None,
    }
}

fn whole_month(year: i16, month: i8) -> Option<Days> {
    let first = Date::new(year, month, 1).ok()?;
    Some(Days::between(first, first.last_of_month()))
}

fn whole_year(year: i16) -> Option<Days> {
    let first = Date::new(year, 1, 1).ok()?;
    Some(Days::between(first, first.last_of_year()))
}

/// Finds "with attachments" and the like, and the words that say it.
fn having(words: &[&str]) -> Option<(Having, std::ops::Range<usize>)> {
    if let Some(at) = words.iter().position(|word| *word == "locked") {
        let is_about_notes = words
            .get(at + 1)
            .is_some_and(|next| matches!(*next, "note" | "notes" | "page" | "pages"));
        if is_about_notes {
            return Some((Having::Lock, at..at + 2));
        }
    }
    let at = words
        .iter()
        .position(|word| matches!(*word, "with" | "have" | "having"))?;
    let (thing, count) = match words[at + 1..] {
        ["unticked" | "unfinished" | "open", thing, ..] if is_to_do(thing) => {
            (Having::UntickedToDos, 2)
        }
        [thing, ..] if is_to_do(thing) => (Having::Checklists, 1),
        ["link" | "links", ..] => (Having::Links, 1),
        ["tag" | "tags", ..] => (Having::Tags, 1),
        [
            "attachment" | "attachments" | "file" | "files" | "document" | "documents" | "pdf"
            | "pdfs" | "picture" | "pictures" | "photo" | "photos" | "image" | "images",
            ..,
        ] => (Having::Attachments, 1),
        _ => return None,
    };
    Some((thing, at..at + 1 + count))
}

fn is_to_do(word: &str) -> bool {
    matches!(
        word,
        "checklist" | "checklists" | "to-do" | "to-dos" | "todo" | "todos" | "tasks" | "items"
    )
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    /// A Sunday.
    const TODAY: Date = date(2026, 12, 27);

    fn read(typed: &str) -> SearchWords {
        read_search(typed, TODAY).unwrap_or_else(|| panic!("not understood: {typed}"))
    }

    fn created(first: Date, last: Date) -> SearchWords {
        SearchWords {
            created: Some(Days::between(first, last)),
            ..SearchWords::default()
        }
    }

    #[test]
    fn everyday_times_are_understood() {
        let week = created(date(2026, 12, 14), date(2026, 12, 20));
        assert_eq!(read("notes created last week"), week);
        assert_eq!(read("Show me the notes I created last week?"), week);
        for (typed, first, last) in [
            ("created today", TODAY, TODAY),
            ("made yesterday", date(2026, 12, 26), date(2026, 12, 26)),
            ("created this week", date(2026, 12, 21), TODAY),
            ("created last month", date(2026, 11, 1), date(2026, 11, 30)),
            ("written in June", date(2026, 6, 1), date(2026, 6, 30)),
            (
                "created June from last year",
                date(2025, 6, 1),
                date(2025, 6, 30),
            ),
            ("created in feb 2024", date(2024, 2, 1), date(2024, 2, 29)),
            ("created in 2025", date(2025, 1, 1), date(2025, 12, 31)),
            ("created last 3 days", date(2026, 12, 25), TODAY),
            ("created in the past two weeks", date(2026, 12, 14), TODAY),
            ("created on 5 march", date(2026, 3, 5), date(2026, 3, 5)),
            (
                "created last monday",
                date(2026, 12, 21),
                date(2026, 12, 21),
            ),
        ] {
            assert_eq!(read(typed), created(first, last), "{typed}");
        }
    }

    #[test]
    fn times_can_be_open() {
        let before = read("edited before June 2025").edited.unwrap();
        assert!(before.contains(date(1999, 1, 1)) && before.contains(date(2025, 5, 31)));
        assert!(!before.contains(date(2025, 6, 1)));
        let after = read("edited after yesterday").edited.unwrap();
        assert!(after.contains(TODAY) && !after.contains(date(2026, 12, 26)));
        let since = read("edited since november").edited.unwrap();
        assert_eq!((since.first, since.last), (Some(date(2026, 11, 1)), None));
    }

    #[test]
    fn the_other_words_are_looked_for() {
        let found = read("garden notes modified today created in 2025");
        assert_eq!(found.text, "garden");
        assert!(found.edited.is_some() && found.created.is_some());

        let found = read("notes with documents about roof repair");
        assert_eq!(found.having, Some(Having::Attachments));
        assert_eq!(found.text, "roof repair");
        assert_eq!(
            read("with unticked to-dos").having,
            Some(Having::UntickedToDos)
        );
        assert_eq!(read("locked notes").having, Some(Having::Lock));
    }

    #[test]
    fn plain_words_stay_a_plain_search() {
        for typed in [
            "",
            "garden",
            "created",
            "all notes about paint",
            "who created the world",
            "changed my mind",
            "coffee with milk",
            "locked door",
        ] {
            assert_eq!(read_search(typed, TODAY), None, "{typed}");
        }
    }
}
