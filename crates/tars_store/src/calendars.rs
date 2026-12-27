//! Calendars of other apps, and the notes about their events.

use std::fmt;

use jiff::Timestamp;
use rusqlite::{OptionalExtension as _, params};
use tars_core::{CalendarId, Color, PageId};

use crate::{
    Database, Result,
    database::{read_id, read_time},
};

/// A calendar without its events.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredCalendar {
    pub id: CalendarId,
    pub name: String,
    pub color: Color,
    /// A secret: whoever has it can read the calendar.
    pub address: String,
    pub is_shown: bool,
    /// When its events were downloaded.
    pub fetched_at: Option<Timestamp>,
}

impl fmt::Debug for StoredCalendar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredCalendar")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Which note is about which event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventNote {
    pub uid: String,
    pub occurrence: String,
    pub page: PageId,
}

impl Database {
    /// In the order they were added.
    pub fn calendars(&self) -> Result<Vec<StoredCalendar>> {
        Ok(self
            .connection
            .prepare(
                "SELECT id, name, color, address, shown, fetched_at FROM calendars
                 ORDER BY added_at, id",
            )?
            .query_map([], |row| {
                let fetched: Option<i64> = row.get(5)?;
                Ok(StoredCalendar {
                    id: read_id(row, 0)?,
                    name: row.get(1)?,
                    // A newer version may have more colours.
                    color: Color::named(row.get_ref(2)?.as_str()?).unwrap_or(Color::Blue),
                    address: row.get(3)?,
                    is_shown: row.get(4)?,
                    fetched_at: fetched.map(|_| read_time(row, 5)).transpose()?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a calendar, or changes one. Its events stay.
    pub fn save_calendar(&mut self, calendar: &StoredCalendar) -> Result<()> {
        self.connection.execute(
            "INSERT INTO calendars (id, name, color, address, shown, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, color = excluded.color,
                 address = excluded.address, shown = excluded.shown",
            params![
                calendar.id.to_string(),
                calendar.name,
                calendar.color.name(),
                calendar.address,
                calendar.is_shown,
                Timestamp::now().as_millisecond(),
            ],
        )?;
        Ok(())
    }

    /// Keeps the file that was downloaded. Does nothing if the calendar was
    /// removed meanwhile.
    pub fn save_calendar_file(
        &mut self,
        id: CalendarId,
        content: &str,
        fetched_at: Timestamp,
    ) -> Result<()> {
        self.connection.execute(
            "UPDATE calendars SET content = ?2, fetched_at = ?3 WHERE id = ?1",
            params![id.to_string(), content, fetched_at.as_millisecond()],
        )?;
        Ok(())
    }

    pub fn calendar_file(&self, id: CalendarId) -> Result<Option<String>> {
        let content = self
            .connection
            .query_row(
                "SELECT content FROM calendars WHERE id = ?1",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(content.flatten())
    }

    /// The notes about its events stay.
    pub fn delete_calendar(&mut self, id: CalendarId) -> Result<()> {
        self.connection
            .execute("DELETE FROM calendars WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }

    pub fn event_notes(&self) -> Result<Vec<EventNote>> {
        Ok(self
            .connection
            .prepare("SELECT event_uid, occurrence, page_id FROM event_notes")?
            .query_map([], |row| {
                Ok(EventNote {
                    uid: row.get(0)?,
                    occurrence: row.get(1)?,
                    page: read_id(row, 2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// An event has one note, so this takes the place of an earlier one. Save
    /// the page first.
    pub fn save_event_note(&mut self, note: &EventNote) -> Result<()> {
        self.connection.execute(
            "INSERT INTO event_notes (event_uid, occurrence, page_id)
             SELECT ?1, ?2, id FROM pages WHERE id = ?3
             ON CONFLICT (event_uid, occurrence) DO UPDATE SET page_id = excluded.page_id",
            params![note.uid, note.occurrence, note.page.to_string()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tars_core::{Block, NoteSummary};

    use super::*;

    fn calendar(address: &str) -> StoredCalendar {
        StoredCalendar {
            id: CalendarId::new(),
            name: "Work नोट".into(),
            color: Color::Purple,
            address: address.into(),
            is_shown: true,
            fetched_at: None,
        }
    }

    #[test]
    fn calendars_are_kept_with_their_files() {
        let mut database = Database::in_memory();
        let mut work = calendar("https://a.b/secret");
        database.save_calendar(&work).unwrap();
        assert_eq!(database.calendars().unwrap(), [work.clone()]);
        assert_eq!(database.calendar_file(work.id).unwrap(), None);

        let time = Timestamp::from_millisecond(5000).unwrap();
        database
            .save_calendar_file(work.id, "BEGIN:VCALENDAR", time)
            .unwrap();
        work.name = "Job".into();
        work.is_shown = false;
        // The time belongs to the file, not to the name.
        database.save_calendar(&work).unwrap();
        work.fetched_at = Some(time);
        assert_eq!(database.calendars().unwrap(), [work.clone()]);
        assert_eq!(
            database.calendar_file(work.id).unwrap().as_deref(),
            Some("BEGIN:VCALENDAR")
        );
        // The same address twice would show every event twice.
        assert!(database.save_calendar(&calendar(&work.address)).is_err());

        database.delete_calendar(work.id).unwrap();
        database.save_calendar_file(work.id, "x", time).unwrap();
        assert!(database.calendars().unwrap().is_empty());
        assert_eq!(database.calendar_file(work.id).unwrap(), None);
        assert!(!format!("{work:?}").contains("secret"));
    }

    #[test]
    fn notes_about_events_go_with_their_page() {
        let mut database = Database::in_memory();
        let page = NoteSummary::new(None);
        let other = NoteSummary::new(None);
        for page in [&page, &other] {
            database.save_note(page, &[Block::paragraph("x")]).unwrap();
        }
        let about = |page| EventNote {
            uid: "a@google.com".into(),
            occurrence: "2026-01-05".into(),
            page,
        };
        database.save_event_note(&about(page.id)).unwrap();
        database.save_event_note(&about(other.id)).unwrap();
        assert_eq!(database.event_notes().unwrap(), [about(other.id)]);
        // A page that is gone can't be linked.
        database.save_event_note(&about(PageId::new())).unwrap();
        assert_eq!(database.event_notes().unwrap(), [about(other.id)]);
        database.delete_note(other.id).unwrap();
        assert!(database.event_notes().unwrap().is_empty());
    }
}
