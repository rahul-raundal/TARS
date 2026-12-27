//! What a cell holds.

use std::sync::Arc;

use jiff::{
    Timestamp,
    civil::{Date, DateTime, Time},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};
use tars_core::{OptionId, PageId, Remind, StoredFile, date_label, parse_date};

use crate::{
    DateFormat, NumberFormat, NumberStyle, Piece, Problem, Property, PropertyKind, rich::plain,
};

/// The time it is and where the user is.
#[derive(Debug, Clone)]
pub struct Clock {
    pub now: Timestamp,
    pub today: Date,
    pub zone: TimeZone,
}

/// The value of a property for one row. An empty cell has none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    /// Also an address or a phone number.
    Text(Arc<str>),
    Number(f64),
    /// The option of a select or a status.
    Choice(OptionId),
    Choices(Vec<OptionId>),
    Date(DateValue),
    /// A box that is not ticked has no value.
    Checked,
    Files(Vec<CellFile>),
    /// The rows that a relation leads to, as they are stored.
    Pages(Vec<PageId>),
    // The rest is worked out from other values and never stored.
    /// Rows that still exist, with their titles.
    #[serde(skip)]
    Links(Arc<[PageLink]>),
    /// Text that may have a look.
    #[serde(skip)]
    Rich(Arc<[Piece]>),
    #[serde(skip)]
    Problem(Problem),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLink {
    pub page: PageId,
    pub title: Arc<str>,
}

impl PageLink {
    pub fn label(&self) -> &str {
        let title = self.title.trim();
        if title.is_empty() { "Untitled" } else { title }
    }
}

/// A date, with an end if it is a range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateValue {
    pub start: Moment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Moment>,
    /// When to remind the user, counted from the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remind: Option<Remind>,
}

/// A day, with a time if it has one. It means the same day everywhere, so it
/// has no time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Moment {
    pub date: Date,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<Time>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellFile {
    Stored(StoredFile),
    Link(Arc<str>),
}

impl CellFile {
    pub const fn name(&self) -> &Arc<str> {
        match self {
            Self::Stored(file) => &file.name,
            Self::Link(url) => url,
        }
    }
}

impl From<Date> for Moment {
    fn from(date: Date) -> Self {
        Self { date, time: None }
    }
}

impl DateValue {
    pub const fn on(start: Moment) -> Self {
        Self {
            start,
            end: None,
            remind: None,
        }
    }

    /// When to remind the user, if they want it.
    pub fn reminder(&self) -> Option<DateTime> {
        self.remind?.at(self.start.date, self.start.time)
    }

    pub fn of_time(time: Timestamp, zone: &TimeZone) -> Self {
        let time = zone.to_datetime(time);
        Self::on(Moment {
            date: time.date(),
            time: Some(time.time()),
        })
    }

    /// The last moment, which is the start if there is no end.
    pub fn last(&self) -> Moment {
        self.end.unwrap_or(self.start)
    }

    /// Puts the start before the end.
    #[must_use]
    pub fn in_order(self) -> Self {
        match self.end {
            Some(end) if end < self.start => Self {
                start: end,
                end: Some(self.start),
                ..self
            },
            Some(_) | None => self,
        }
    }

    pub fn text(&self, format: DateFormat, today: Date) -> String {
        let start = self.start.text(format, today);
        match self.end {
            Some(end) => format!("{start} → {}", end.text(format, today)),
            None => start,
        }
    }
}

impl Moment {
    pub fn text(&self, format: DateFormat, today: Date) -> String {
        let pattern = match format {
            DateFormat::Full => "%-d %B %Y",
            DateFormat::Short => "%-d %b %Y",
            DateFormat::DayMonthYear => "%d/%m/%Y",
            DateFormat::MonthDayYear => "%m/%d/%Y",
            DateFormat::YearMonthDay => "%Y/%m/%d",
            DateFormat::Relative => "",
        };
        let date = if pattern.is_empty() {
            date_label(self.date, today)
        } else {
            self.date.strftime(pattern).to_string()
        };
        match self.time {
            Some(time) => format!("{date} {}", time.strftime("%H:%M")),
            None => date,
        }
    }

    pub const fn at(self) -> DateTime {
        let time = match self.time {
            Some(time) => time,
            None => Time::midnight(),
        };
        DateTime::from_parts(self.date, time)
    }
}

/// Reads a date that may have a time after it, such as "tomorrow 14:30".
pub fn parse_moment(text: &str, today: Date) -> Option<Moment> {
    let text = text.trim();
    if let Some(date) = parse_date(text, today) {
        return Some(date.into());
    }
    let (date, time) = text.rsplit_once(char::is_whitespace)?;
    // "3:30 pm" has a space inside the time.
    let is_half = |word: &str| matches!(word.to_lowercase().as_str(), "am" | "pm");
    let (date, time) = if is_half(time) {
        let start = date.rfind(char::is_whitespace)?;
        (&text[..start], text[start..].to_owned())
    } else {
        (date, time.to_owned())
    };
    Some(Moment {
        date: parse_date(date.trim_end_matches(" at"), today)?,
        time: Some(parse_time(&time)?),
    })
}

fn parse_time(text: &str) -> Option<Time> {
    let text = text.to_lowercase().replace(char::is_whitespace, "");
    let (digits, half) = match text.strip_suffix("am") {
        Some(digits) => (digits, Some(0)),
        None => match text.strip_suffix("pm") {
            Some(digits) => (digits, Some(12)),
            None => (text.as_str(), None),
        },
    };
    let (hour, minute) = match digits.split_once(':') {
        Some((hour, minute)) => (hour.parse::<i8>().ok()?, minute.parse().ok()?),
        // A number alone could be anything.
        None => (digits.parse::<i8>().ok().filter(|_| half.is_some())?, 0),
    };
    let hour = match half {
        Some(half) if (1..=12).contains(&hour) => hour % 12 + half,
        Some(_) => return None,
        None => hour,
    };
    Time::new(hour, minute, 0, 0).ok()
}

impl Property {
    /// A value as people read it.
    pub fn text(&self, value: &Value, today: Date) -> String {
        let name = |id: &OptionId| {
            self.kind
                .choice(*id)
                .map_or_else(String::new, |choice| choice.name.to_string())
        };
        match value {
            Value::Text(text) => text.to_string(),
            Value::Number(number) => {
                if let PropertyKind::UniqueId { prefix } = &self.kind {
                    return unique_id(prefix, *number);
                }
                self.number_format().text(*number)
            }
            Value::Choice(id) => name(id),
            Value::Choices(ids) => {
                let names: Vec<_> = ids
                    .iter()
                    .map(name)
                    .filter(|name| !name.is_empty())
                    .collect();
                names.join(", ")
            }
            Value::Date(date) => {
                let format = self.kind.date_format().unwrap_or_default();
                date.text(format, today)
            }
            Value::Checked => "Yes".into(),
            Value::Files(files) => {
                let names: Vec<_> = files.iter().map(|file| &**file.name()).collect();
                names.join(", ")
            }
            // Their titles are not known here.
            Value::Pages(_) => String::new(),
            Value::Links(links) => {
                let titles: Vec<_> = links.iter().map(PageLink::label).collect();
                titles.join(", ")
            }
            Value::Rich(pieces) => plain(pieces),
            Value::Problem(problem) => problem.to_string(),
        }
    }

    /// How its numbers are shown. A rollup that gives a part of all rows is
    /// shown as a percent unless the user chose something else.
    pub fn number_format(&self) -> NumberFormat {
        let mut format = self.kind.number_format().copied().unwrap_or_default();
        if let PropertyKind::Rollup(rollup) = &self.kind
            && rollup.is_percent()
            && format.style == NumberStyle::Plain
        {
            format.style = NumberStyle::Percent;
            format.decimals.get_or_insert(0);
        }
        format
    }

    /// Reads text that was typed or pasted into a cell of this property. `None`
    /// if it can't be one of its values. Options must exist already.
    pub fn parse(&self, text: &str, today: Date) -> Option<Value> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        match &self.kind {
            PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::Place => Some(Value::Text(text.into())),
            PropertyKind::Number(format) => format.parse(text).map(Value::Number),
            PropertyKind::Select(_) | PropertyKind::Status(_) => {
                Some(Value::Choice(self.kind.choice_named(text)?.id))
            }
            PropertyKind::MultiSelect(_) => {
                let ids: Vec<_> = text
                    .split(',')
                    .filter_map(|name| Some(self.kind.choice_named(name)?.id))
                    .collect();
                (!ids.is_empty()).then_some(Value::Choices(ids))
            }
            PropertyKind::Date(_) => {
                let (start, end) = match text.split_once('→') {
                    Some((start, end)) => (start, Some(parse_moment(end, today)?)),
                    None => (text, None),
                };
                let start = parse_moment(start, today)?;
                Some(Value::Date(
                    DateValue {
                        end,
                        ..DateValue::on(start)
                    }
                    .in_order(),
                ))
            }
            PropertyKind::Checkbox => is_yes(text)?.then_some(Value::Checked),
            PropertyKind::Files
            | PropertyKind::CreatedTime(_)
            | PropertyKind::EditedTime(_)
            | PropertyKind::UniqueId { .. }
            | PropertyKind::Relation(_)
            | PropertyKind::Rollup(_)
            | PropertyKind::Formula(_)
            | PropertyKind::Button(_) => None,
        }
    }
}

/// Whether text means that a box is ticked. `None` if it means neither.
pub(crate) fn is_yes(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "yes" | "true" | "checked" | "done" | "x" | "1" | "✓" | "✅" | "☑" => Some(true),
        "no" | "false" | "unchecked" | "0" | "☐" => Some(false),
        _ => None,
    }
}

pub(crate) fn unique_id(prefix: &str, number: f64) -> String {
    let number = NumberFormat::default().text(number);
    if prefix.is_empty() {
        number
    } else {
        format!("{prefix}-{number}")
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};

    use super::*;
    use crate::PropertyType;

    #[test]
    fn dates_with_times_are_read() {
        let today = date(2026, 12, 26);
        let at = |hour, minute| Some(time(hour, minute, 0, 0));
        for (text, date, time) in [
            ("tomorrow", date(2026, 12, 27), None),
            ("tomorrow 14:30", date(2026, 12, 27), at(14, 30)),
            ("27 December 2026 9am", date(2026, 12, 27), at(9, 0)),
            ("27/12/2026 at 3:05 pm", date(2026, 12, 27), at(15, 5)),
            ("today 12am", today, at(0, 0)),
            ("today 12pm", today, at(12, 0)),
        ] {
            assert_eq!(
                parse_moment(text, today),
                Some(Moment { date, time }),
                "{text}"
            );
        }
        for text in ["", "soon", "tomorrow 25:00", "tomorrow 13pm", "14:30"] {
            assert_eq!(parse_moment(text, today), None, "{text}");
        }
    }

    #[test]
    fn what_a_cell_shows_can_be_typed_again() {
        let today = date(2026, 12, 26);
        let range = Value::Date(DateValue {
            start: Moment {
                date: date(2026, 2, 3),
                time: Some(time(9, 30, 0, 0)),
            },
            end: Some(date(2027, 1, 1).into()),
            remind: None,
        });
        for format in DateFormat::ALL {
            // Day and month can't be told apart when the month comes first.
            if format == DateFormat::MonthDayYear {
                continue;
            }
            let mut property = Property::new("When", PropertyKind::new(PropertyType::Date));
            property.kind.set_date_format(format);
            let text = property.text(&range, today);
            assert_eq!(property.parse(&text, today), Some(range.clone()), "{text}");
        }
        let status = Property::new("Status", PropertyKind::new(PropertyType::Status));
        let done = status.parse("done", today).unwrap();
        assert_eq!(status.text(&done, today), "Done");
        assert_eq!(status.parse("later", today), None);
    }

    #[test]
    fn a_range_typed_backwards_is_turned_around() {
        let day = |day| Moment::from(date(2026, 1, day));
        let value = DateValue {
            start: day(9),
            end: Some(day(2)),
            remind: None,
        };
        let expected = DateValue {
            start: day(2),
            end: Some(day(9)),
            remind: None,
        };
        assert_eq!(value.in_order(), expected);
    }
}
