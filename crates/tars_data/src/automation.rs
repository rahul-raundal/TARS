//! What a database does on its own: steps after a page is added or edited, or
//! at set times, and templates that make a page again and again.

use std::{collections::HashSet, sync::Arc};

use jiff::civil::{Date, DateTime, Time};
use serde::{Deserialize, Serialize};
use tars_core::{AutomationId, PageId, PropertyId};

use crate::{FilterGroup, Step, StepType, days_between};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub id: AutomationId,
    pub name: Arc<str>,
    pub is_on: bool,
    pub when: When,
    /// Only pages that fit count. It says nothing at set times.
    #[serde(default)]
    pub filter: FilterGroup,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Something happened to a page.
    Page {
        triggers: Vec<Trigger>,
        /// Whether all of them have to happen at about the same time.
        all: bool,
    },
    Every(Repeat),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Added,
    /// This property was edited, or any if there is none.
    Edited(Option<PropertyId>),
}

/// What happened to one page in a few seconds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Happened {
    pub added: bool,
    pub edited: HashSet<PropertyId>,
}

impl Trigger {
    fn fits(self, happened: &Happened) -> bool {
        match self {
            Self::Added => happened.added,
            Self::Edited(None) => !happened.edited.is_empty(),
            Self::Edited(Some(property)) => happened.edited.contains(&property),
        }
    }
}

impl Automation {
    /// The steps that make sense without a window.
    pub const STEPS: [StepType; 5] = [
        StepType::Edit,
        StepType::Add,
        StepType::Archive,
        StepType::Notify,
        StepType::Define,
    ];

    pub fn new() -> Self {
        Self {
            id: AutomationId::new(),
            name: "".into(),
            is_on: true,
            when: When::Page {
                triggers: vec![Trigger::Added],
                all: false,
            },
            filter: FilterGroup::default(),
            steps: Vec::new(),
        }
    }

    /// Whether it runs after this. Its filter is not looked at.
    pub fn follows(&self, happened: &Happened) -> bool {
        match &self.when {
            When::Page { triggers, all } if self.is_on => {
                let mut fits = triggers.iter().map(|trigger| trigger.fits(happened));
                if *all {
                    !triggers.is_empty() && fits.all(|fits| fits)
                } else {
                    fits.any(|fits| fits)
                }
            }
            When::Page { .. } | When::Every(_) => false,
        }
    }
}

impl Default for Automation {
    fn default() -> Self {
        Self::new()
    }
}

/// A template that makes a page at set times.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepeatingTemplate {
    pub template: PageId,
    pub repeat: Repeat,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatUnit {
    #[default]
    Day,
    Week,
    Month,
    Year,
}

impl RepeatUnit {
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Year];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Year => "Year",
        }
    }

    /// More days than there can be between two times.
    const fn most_days(self) -> u32 {
        match self {
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 31,
            Self::Year => 366,
        }
    }
}

/// Times that come again and again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repeat {
    pub unit: RepeatUnit,
    /// Every second day, every third week and so on.
    pub every: u32,
    /// Days of the week, where 1 is Monday. Only for weeks. Without any, it is
    /// the day of the first time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<i8>,
    pub start: Date,
    pub time: Time,
}

impl Repeat {
    pub const MOST: u32 = 99;

    pub fn new(start: Date) -> Self {
        Self {
            unit: RepeatUnit::Day,
            every: 1,
            days: Vec::new(),
            start,
            time: Time::constant(9, 0, 0, 0),
        }
    }

    fn step(&self) -> u32 {
        self.every.clamp(1, Self::MOST)
    }

    fn is_on(&self, date: Date) -> bool {
        if date < self.start {
            return false;
        }
        let step = i64::from(self.step());
        let every = |count: i64| count.rem_euclid(step) == 0;
        // Shorter months have it on their last day.
        let is_day = date.day() == self.start.day().min(date.days_in_month());
        let years = i64::from(date.year()) - i64::from(self.start.year());
        match self.unit {
            RepeatUnit::Day => every(days_between(self.start, date).into()),
            RepeatUnit::Week => {
                let weekday = date.weekday().to_monday_one_offset();
                let first = self.start.weekday().to_monday_one_offset();
                let is_chosen = if self.days.is_empty() {
                    weekday == first
                } else {
                    self.days.contains(&weekday)
                };
                // Counted from Monday to Monday.
                let days = i64::from(days_between(self.start, date));
                let days = days + i64::from(first) - i64::from(weekday);
                is_chosen && every(days / 7)
            }
            RepeatUnit::Month => {
                let months = years * 12 + i64::from(date.month()) - i64::from(self.start.month());
                is_day && every(months)
            }
            RepeatUnit::Year => is_day && date.month() == self.start.month() && every(years),
        }
    }

    /// How many days to look at before giving up.
    fn reach(&self) -> u32 {
        (self.step() + 1) * self.unit.most_days()
    }

    /// The last time after one moment and up to another.
    pub fn last_between(&self, after: DateTime, until: DateTime) -> Option<DateTime> {
        let mut date = until.date();
        for _ in 0..=self.reach() {
            if date < after.date() {
                return None;
            }
            let moment = date.to_datetime(self.time);
            if moment <= after {
                return None;
            }
            if moment <= until && self.is_on(date) {
                return Some(moment);
            }
            date = date.yesterday().ok()?;
        }
        None
    }

    pub fn next_after(&self, after: DateTime) -> Option<DateTime> {
        let mut date = after.date().max(self.start);
        for _ in 0..=self.reach() {
            let moment = date.to_datetime(self.time);
            if moment > after && self.is_on(date) {
                return Some(moment);
            }
            date = date.tomorrow().ok()?;
        }
        None
    }

    /// Such as "Every 2 weeks at 09:00".
    pub fn label(&self) -> String {
        let unit = self.unit.label().to_lowercase();
        let time = self.time.strftime("%H:%M");
        match self.step() {
            1 => format!("Every {unit} at {time}"),
            step => format!("Every {step} {unit}s at {time}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::{ToSpan as _, civil::date};

    use super::*;

    fn later(date: Date, days: i64) -> Date {
        date.saturating_add(days.days())
    }

    fn times(repeat: &Repeat, from: Date, count: usize) -> Vec<Date> {
        let mut found = Vec::new();
        let mut after = from.at(0, 0, 0, 0);
        while found.len() < count {
            after = repeat.next_after(after).unwrap();
            found.push(after.date());
        }
        found
    }

    #[test]
    fn days_and_weeks_come_again() {
        let start = date(2026, 12, 30);
        let mut repeat = Repeat {
            every: 3,
            ..Repeat::new(start)
        };
        let expected = [start, date(2027, 1, 2), date(2027, 1, 5)];
        assert_eq!(times(&repeat, start, 3), expected);
        // The 30th is a Wednesday. Monday is of the same week, so already past.
        repeat.unit = RepeatUnit::Week;
        repeat.every = 2;
        repeat.days = vec![1, 3];
        let expected = [start, date(2027, 1, 11), date(2027, 1, 13)];
        assert_eq!(times(&repeat, start, 3), expected);
        repeat.days.clear();
        assert_eq!(times(&repeat, start, 2), [start, date(2027, 1, 13)]);
    }

    #[test]
    fn short_months_use_their_last_day() {
        let start = date(2027, 1, 31);
        let mut repeat = Repeat {
            unit: RepeatUnit::Month,
            ..Repeat::new(start)
        };
        let expected = [start, date(2027, 2, 28), date(2027, 3, 31)];
        assert_eq!(times(&repeat, start, 3), expected);
        repeat.start = date(2028, 2, 29);
        repeat.unit = RepeatUnit::Year;
        let expected = [repeat.start, date(2029, 2, 28)];
        assert_eq!(times(&repeat, repeat.start, 2), expected);
    }

    #[test]
    fn only_the_last_missed_time_is_found() {
        let start = date(2026, 1, 1);
        let repeat = Repeat::new(start);
        let after = start.at(9, 0, 0, 0);
        let until = later(start, 400).at(8, 0, 0, 0);
        let last = later(start, 399).at(9, 0, 0, 0);
        assert_eq!(repeat.last_between(after, until), Some(last));
        assert_eq!(repeat.last_between(last, until), None);
        // It has not begun yet.
        let before = later(start, -9).at(0, 0, 0, 0);
        assert_eq!(repeat.last_between(before, start.at(8, 0, 0, 0)), None);
    }

    #[test]
    fn triggers_fit_any_or_all() {
        let (one, two) = (PropertyId::new(), PropertyId::new());
        let mut automation = Automation {
            when: When::Page {
                triggers: vec![Trigger::Added, Trigger::Edited(Some(one))],
                all: false,
            },
            ..Automation::new()
        };
        let edited = |added, property| Happened {
            added,
            edited: HashSet::from([property]),
        };
        assert!(automation.follows(&edited(false, one)));
        assert!(!automation.follows(&edited(false, two)));
        if let When::Page { all, .. } = &mut automation.when {
            *all = true;
        }
        assert!(!automation.follows(&edited(false, one)));
        assert!(automation.follows(&edited(true, one)));
        automation.is_on = false;
        assert!(!automation.follows(&edited(true, one)));
    }
}
