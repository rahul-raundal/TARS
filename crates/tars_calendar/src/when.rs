//! Times in a calendar file, and their time zones.

use std::collections::HashMap;

use calcard::{
    common::{PartialDateTime, timezone::Tz},
    icalendar::{
        ICalendar, ICalendarComponentType, ICalendarEntry, ICalendarProperty, ICalendarValue,
        timezone::TzResolver,
    },
};
use jiff::{
    Timestamp,
    civil::{Date, DateTime},
    tz::{Offset, TimeZone},
};

/// A time as a calendar file has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum When {
    Day(Date),
    /// The same time on the clock wherever the user is.
    Floating(DateTime),
    Zoned(DateTime, TimeZone),
}

/// A time that can be compared with others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum At {
    Day(Date),
    Time(Timestamp),
}

impl When {
    /// The day and time that is written in the file. Midnight for a whole day.
    pub(crate) fn wall(&self) -> DateTime {
        match self {
            Self::Day(day) => day.at(0, 0, 0, 0),
            Self::Floating(time) | Self::Zoned(time, _) => *time,
        }
    }

    /// The same kind of time in the same zone, at another day and time.
    pub(crate) fn with_wall(&self, wall: DateTime) -> Self {
        match self {
            Self::Day(_) => Self::Day(wall.date()),
            Self::Floating(_) => Self::Floating(wall),
            Self::Zoned(_, zone) => Self::Zoned(wall, zone.clone()),
        }
    }

    /// `None` at the very ends of time.
    pub(crate) fn at(&self, here: &TimeZone) -> Option<At> {
        let (time, zone) = match self {
            Self::Day(day) => return Some(At::Day(*day)),
            Self::Floating(time) => (time, here),
            Self::Zoned(time, zone) => (time, zone),
        };
        // A time that the clocks skip counts as the one after it.
        let zoned = zone.to_ambiguous_zoned_datetime(*time).compatible().ok()?;
        Some(At::Time(zoned.timestamp()))
    }
}

/// The time zones that a file names.
pub(crate) struct Zones<'a> {
    known: TzResolver<&'a str>,
    /// Zones with a name of their own, by how far they are from UTC in winter.
    own: HashMap<&'a str, TimeZone>,
    /// For names that nobody knows.
    usual: Option<TimeZone>,
}

impl<'a> Zones<'a> {
    pub(crate) fn of(file: &'a ICalendar) -> Self {
        let known = file.build_tz_resolver();
        let own = file.timezones().filter_map(|zone| {
            let name = zone.property(&ICalendarProperty::Tzid)?;
            let name = name.values.first()?.as_text()?;
            let standard = zone
                .component_ids
                .iter()
                .filter_map(|id| file.component_by_id(*id))
                .find(|part| part.component_type == ICalendarComponentType::Standard)?;
            let offset = standard.property(&ICalendarProperty::Tzoffsetto)?;
            let ICalendarValue::PartialDateTime(offset) = offset.values.first()? else {
                return None;
            };
            Some((name, TimeZone::fixed(offset_of(offset)?)))
        });
        let usual = file.components.iter().find_map(|part| {
            let entry = part.entries.iter().find(|entry| {
                matches!(&entry.name, ICalendarProperty::Other(name)
                    if name.eq_ignore_ascii_case("X-WR-TIMEZONE"))
            })?;
            let name = entry.values.first()?.as_text()?;
            known.resolve(name).and_then(zone_of)
        });
        Self {
            own: own.collect(),
            usual,
            known,
        }
    }

    fn named(&self, name: &str) -> Option<TimeZone> {
        self.known
            .resolve(name)
            .and_then(zone_of)
            .or_else(|| self.own.get(name).cloned())
            .or_else(|| self.usual.clone())
    }

    /// Every time in a property. `EXDATE` can have many.
    pub(crate) fn all(&self, entry: &ICalendarEntry) -> Vec<When> {
        let zone = entry.tz_id().and_then(|name| self.named(name));
        let values = entry.values.iter();
        values
            .filter_map(|value| match value {
                ICalendarValue::PartialDateTime(time) => read(time, zone.as_ref()),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn first(&self, entry: &ICalendarEntry) -> Option<When> {
        self.all(entry).into_iter().next()
    }
}

/// `zone` is for times that don't have their own.
pub(crate) fn read(time: &PartialDateTime, zone: Option<&TimeZone>) -> Option<When> {
    let date = Date::new(
        i16::try_from(time.year?).ok()?,
        i8::try_from(time.month?).ok()?,
        i8::try_from(time.day?).ok()?,
    )
    .ok()?;
    let Some(hour) = time.hour else {
        return Some(When::Day(date));
    };
    let part = |value: Option<u8>| i8::try_from(value.unwrap_or(0)).ok();
    // Some files have a leap second, which clocks don't.
    let second = part(time.second)?.min(59);
    let clock = jiff::civil::Time::new(i8::try_from(hour).ok()?, part(time.minute)?, second, 0);
    let wall = date.to_datetime(clock.ok()?);
    let zone = match offset_of(time) {
        Some(offset) if offset == Offset::UTC => Some(TimeZone::UTC),
        Some(offset) => Some(TimeZone::fixed(offset)),
        None => zone.cloned(),
    };
    Some(match zone {
        Some(zone) => When::Zoned(wall, zone),
        None => When::Floating(wall),
    })
}

fn offset_of(time: &PartialDateTime) -> Option<Offset> {
    let hours = i32::from(time.tz_hour?);
    let minutes = i32::from(time.tz_minute.unwrap_or(0));
    let seconds = (hours * 60 + minutes) * 60;
    Offset::from_seconds(if time.tz_minus { -seconds } else { seconds }).ok()
}

fn zone_of(zone: Tz) -> Option<TimeZone> {
    match zone {
        Tz::Floating => None,
        Tz::Fixed(offset) => Offset::from_seconds(offset.local_minus_utc())
            .ok()
            .map(TimeZone::fixed),
        Tz::Tz(_) => TimeZone::get(&zone.name()?).ok(),
    }
}

/// The other way round, without a zone. For the end of a repeating event.
pub(crate) fn without_zone(wall: DateTime) -> PartialDateTime {
    let number = |value: i8| Some(value.unsigned_abs());
    PartialDateTime {
        year: Some(wall.year().unsigned_abs()),
        month: number(wall.month()),
        day: number(wall.day()),
        hour: number(wall.hour()),
        minute: number(wall.minute()),
        second: number(wall.second()),
        ..PartialDateTime::default()
    }
}
