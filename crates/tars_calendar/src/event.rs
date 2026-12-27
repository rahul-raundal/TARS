use std::sync::Arc;

use jiff::{
    ToSpan as _,
    civil::{Date, DateTime, Time},
};

use crate::Details;

/// Names one event. It stays the same when the event is moved or renamed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EventKey {
    pub uid: Arc<str>,
    /// Which one of a repeating event: the day it was first meant to be, or
    /// the moment if there are many on a day. Empty for
    /// an event that doesn't repeat.
    pub occurrence: Arc<str>,
}

/// When an event is, on the user's own clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// Whole days, with the last one.
    Days {
        first: Date,
        last: Date,
    },
    Times {
        start: DateTime,
        end: DateTime,
    },
}

impl Span {
    pub fn first_day(&self) -> Date {
        match self {
            Self::Days { first, .. } => *first,
            Self::Times { start, .. } => start.date(),
        }
    }

    /// An event until midnight doesn't reach the next day.
    pub fn last_day(&self) -> Date {
        match self {
            Self::Days { last, .. } => *last,
            Self::Times { start, end } => {
                let ends_at_midnight = end.time() == Time::midnight() && end > start;
                let day = end.date();
                if ends_at_midnight {
                    day.checked_sub(1.day()).unwrap_or(day)
                } else {
                    day
                }
            }
        }
    }

    /// Whether any part of it is on the days from `from` to `to`.
    pub fn is_within(&self, from: Date, to: Date) -> bool {
        self.first_day() <= to && self.last_day() >= from
    }

    /// Whole days first, then by time.
    fn order(&self) -> (Date, bool, DateTime) {
        match self {
            Self::Days { first, .. } => (*first, false, first.to_datetime(Time::midnight())),
            Self::Times { start, .. } => (start.date(), true, *start),
        }
    }
}

/// An event at one time. A repeating event gives one of these for every time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub key: EventKey,
    pub span: Span,
    pub details: Arc<Details>,
}

impl Event {
    pub(crate) fn sort(events: &mut [Self]) {
        events.sort_by(|a, b| {
            let title = |event: &Self| event.details.title.clone();
            (a.span.order().cmp(&b.span.order()))
                .then_with(|| title(a).cmp(&title(b)))
                .then_with(|| a.key.cmp(&b.key))
        });
    }
}
