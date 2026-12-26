//! Folders that fill themselves with the notes that fit some rules.

use jiff::{ToSpan as _, civil::Date};
use serde::{Deserialize, Serialize};

use crate::{Checklist, NoteSummary, Tag};

/// The rules of a smart folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmartRules {
    pub matching: Matching,
    pub rules: Vec<SmartRule>,
}

/// How many of the rules or tags a note must fit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Matching {
    #[default]
    All,
    Any,
}

impl Matching {
    pub const ALL: [Self; 2] = [Self::All, Self::Any];

    fn test<T>(self, items: &[T], fits: impl FnMut(&T) -> bool) -> bool {
        match self {
            Self::All => items.iter().all(fits),
            Self::Any => items.iter().any(fits),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartRule {
    Tag(Tag),
    Untagged,
    Created(DateRange),
    Edited(DateRange),
    Checklist(ChecklistRule),
    Pinned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateRange {
    Today,
    Yesterday,
    Last7Days,
    Last30Days,
    Last3Months,
    LastYear,
}

impl DateRange {
    pub const ALL: [Self; 6] = [
        Self::Today,
        Self::Yesterday,
        Self::Last7Days,
        Self::Last30Days,
        Self::Last3Months,
        Self::LastYear,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Yesterday => "Yesterday",
            Self::Last7Days => "Last 7 days",
            Self::Last30Days => "Last 30 days",
            Self::Last3Months => "Last 3 months",
            Self::LastYear => "Last 12 months",
        }
    }

    /// The first and last day. `None` if the calendar doesn't go back that far.
    pub fn days(self, today: Date) -> Option<(Date, Date)> {
        let back = |span| today.checked_sub(span).ok();
        let first = match self {
            Self::Today => today,
            Self::Yesterday => return back(1.day()).map(|day| (day, day)),
            // Today is one of the days.
            Self::Last7Days => back(6.days())?,
            Self::Last30Days => back(29.days())?,
            Self::Last3Months => back(3.months())?,
            Self::LastYear => back(12.months())?,
        };
        Some((first, today))
    }

    pub fn contains(self, date: Date, today: Date) -> bool {
        self.days(today)
            .is_some_and(|(first, last)| (first..=last).contains(&date))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChecklistRule {
    HasAny,
    Unfinished,
    Finished,
}

impl ChecklistRule {
    pub const ALL: [Self; 3] = [Self::HasAny, Self::Unfinished, Self::Finished];

    pub const fn label(self) -> &'static str {
        match self {
            Self::HasAny => "Has a checklist",
            Self::Unfinished => "Has unticked items",
            Self::Finished => "All items ticked",
        }
    }

    pub const fn fits(self, checklist: Checklist) -> bool {
        match self {
            Self::HasAny => !matches!(checklist, Checklist::None),
            Self::Unfinished => matches!(checklist, Checklist::Unfinished),
            Self::Finished => matches!(checklist, Checklist::Finished),
        }
    }
}

/// The days that a note's times fall on where the user is.
#[derive(Debug, Clone, Copy)]
pub struct NoteDays {
    pub created: Date,
    pub edited: Date,
    pub today: Date,
}

impl SmartRules {
    pub fn fits(&self, note: &NoteSummary, days: NoteDays) -> bool {
        // No rules would mean every note, which is never what a rule list says.
        !self.rules.is_empty()
            && self.matching.test(&self.rules, |rule| match rule {
                SmartRule::Tag(tag) => note.tags.contains(tag),
                SmartRule::Untagged => note.tags.is_empty(),
                SmartRule::Created(range) => range.contains(days.created, days.today),
                SmartRule::Edited(range) => range.contains(days.edited, days.today),
                SmartRule::Checklist(rule) => rule.fits(note.checklist),
                SmartRule::Pinned => note.pinned,
            })
    }

    /// Renames a tag, or removes the rules about it. Returns whether anything
    /// changed.
    pub fn replace_tag(&mut self, from: &Tag, to: Option<&Tag>) -> bool {
        let before = self.rules.clone();
        self.rules.retain_mut(|rule| match (rule, to) {
            (SmartRule::Tag(tag), Some(to)) if tag == from => {
                *tag = to.clone();
                true
            }
            (SmartRule::Tag(tag), None) => tag != from,
            _ => true,
        });
        self.rules != before
    }
}

/// The tags picked in the sidebar.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct TagFilter {
    pub matching: Matching,
    pub with: Vec<Tag>,
    pub without: Vec<Tag>,
}

impl TagFilter {
    pub fn is_empty(&self) -> bool {
        self.with.is_empty() && self.without.is_empty()
    }

    /// Goes round: picked, left out, not picked.
    pub fn click(&mut self, tag: &Tag) {
        if let Some(index) = self.with.iter().position(|other| other == tag) {
            let tag = self.with.remove(index);
            self.without.push(tag);
        } else if let Some(index) = self.without.iter().position(|other| other == tag) {
            self.without.remove(index);
        } else {
            self.with.push(tag.clone());
        }
    }

    pub fn fits(&self, tags: &[Tag]) -> bool {
        !tags.is_empty()
            && !self.without.iter().any(|tag| tags.contains(tag))
            && (self.with.is_empty() || self.matching.test(&self.with, |tag| tags.contains(tag)))
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const TODAY: Date = date(2026, 12, 26);

    fn tag(name: &str) -> Tag {
        name.parse().unwrap()
    }

    fn note(tags: &[&str]) -> NoteSummary {
        NoteSummary {
            tags: tags.iter().map(|name| tag(name)).collect(),
            ..NoteSummary::new(None)
        }
    }

    fn days(edited: Date) -> NoteDays {
        NoteDays {
            created: date(2020, 1, 1),
            edited,
            today: TODAY,
        }
    }

    #[test]
    fn all_and_any_combine_rules() {
        let mut rules = SmartRules {
            matching: Matching::All,
            rules: vec![
                SmartRule::Tag(tag("work")),
                SmartRule::Edited(DateRange::Last7Days),
            ],
        };
        let note = note(&["work"]);
        let (recent, old) = (days(date(2026, 12, 20)), days(date(2026, 12, 19)));
        assert!(rules.fits(&note, recent));
        assert!(!rules.fits(&note, old));
        rules.matching = Matching::Any;
        assert!(rules.fits(&note, old));
        rules.rules.clear();
        rules.matching = Matching::All;
        assert!(!rules.fits(&note, recent));
    }

    #[test]
    fn rules_follow_a_renamed_tag_and_lose_a_deleted_one() {
        let mut rules = SmartRules {
            matching: Matching::Any,
            rules: vec![SmartRule::Tag(tag("a")), SmartRule::Untagged],
        };
        assert!(rules.replace_tag(&tag("a"), Some(&tag("b"))));
        assert_eq!(rules.rules[0], SmartRule::Tag(tag("b")));
        assert!(!rules.replace_tag(&tag("a"), None));
        assert!(rules.replace_tag(&tag("b"), None));
        assert_eq!(rules.rules, [SmartRule::Untagged]);
    }

    #[test]
    fn a_tag_goes_from_picked_to_left_out_to_not_picked() {
        let mut filter = TagFilter::default();
        filter.click(&tag("a"));
        filter.click(&tag("b"));
        assert!(filter.fits(&note(&["a", "b"]).tags));
        assert!(!filter.fits(&note(&["a"]).tags));
        filter.matching = Matching::Any;
        assert!(filter.fits(&note(&["a"]).tags));
        filter.click(&tag("b"));
        assert!(!filter.fits(&note(&["a", "b"]).tags));
        filter.click(&tag("b"));
        filter.click(&tag("a"));
        filter.click(&tag("a"));
        assert!(filter.is_empty());
        // With nothing picked, every tagged note is shown.
        assert!(filter.fits(&note(&["x"]).tags) && !filter.fits(&[]));
    }

    #[test]
    fn rules_are_kept_as_readable_json() {
        let rules = SmartRules {
            matching: Matching::All,
            rules: vec![
                SmartRule::Tag(tag("work")),
                SmartRule::Checklist(ChecklistRule::Unfinished),
                SmartRule::Untagged,
            ],
        };
        let json =
            r#"{"matching":"all","rules":[{"tag":"work"},{"checklist":"unfinished"},"untagged"]}"#;
        assert_eq!(serde_json::to_string(&rules).unwrap(), json);
        assert_eq!(serde_json::from_str::<SmartRules>(json).unwrap(), rules);
    }
}
