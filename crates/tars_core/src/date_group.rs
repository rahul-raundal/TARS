use std::fmt;

use jiff::{ToSpan as _, civil::Date};

/// A heading in the notes list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateGroup {
    Today,
    Yesterday,
    Previous7Days,
    Previous30Days,
    /// A month in the current year.
    Month(i8),
    Year(i16),
}

impl DateGroup {
    /// The group for `date`. Dates in the future count as today.
    pub fn new(date: Date, today: Date) -> Self {
        let days_ago = |days: i64| today.saturating_sub(days.days());
        if date >= today {
            Self::Today
        } else if date >= days_ago(1) {
            Self::Yesterday
        } else if date >= days_ago(7) {
            Self::Previous7Days
        } else if date >= days_ago(30) {
            Self::Previous30Days
        } else if date.year() == today.year() {
            Self::Month(date.month())
        } else {
            Self::Year(date.year())
        }
    }
}

impl fmt::Display for DateGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        match self {
            Self::Today => f.write_str("Today"),
            Self::Yesterday => f.write_str("Yesterday"),
            Self::Previous7Days => f.write_str("Previous 7 Days"),
            Self::Previous30Days => f.write_str("Previous 30 Days"),
            Self::Month(month) => {
                let index = usize::try_from(*month - 1).unwrap_or_default();
                f.write_str(MONTHS.get(index).copied().unwrap_or_default())
            }
            Self::Year(year) => write!(f, "{year}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn dates_fall_in_the_expected_group() {
        let today = date(2026, 12, 25);
        for (day, expected) in [
            (date(2026, 12, 26), "Today"),
            (date(2026, 12, 25), "Today"),
            (date(2026, 12, 24), "Yesterday"),
            (date(2026, 12, 23), "Previous 7 Days"),
            (date(2026, 12, 18), "Previous 7 Days"),
            (date(2026, 12, 17), "Previous 30 Days"),
            (date(2026, 11, 25), "Previous 30 Days"),
            (date(2026, 11, 24), "November"),
            (date(2026, 1, 1), "January"),
            (date(2025, 12, 31), "2025"),
        ] {
            assert_eq!(DateGroup::new(day, today).to_string(), expected, "{day}");
        }
    }
}
