//! Reminders and what runs by itself.

use jiff::civil::DateTime;
use rusqlite::{Connection, params};
use tars_core::PageId;

use crate::{Database, Result, database::read_id};

/// A reminder whose time has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Due {
    pub page: PageId,
    pub at: DateTime,
}

/// When a repeating template or an automation last ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRun {
    pub database: PageId,
    pub schedule: String,
    pub at: DateTime,
}

/// Sorts as text in the order of time.
fn as_text(time: DateTime) -> String {
    time.strftime("%Y-%m-%dT%H:%M:%S").to_string()
}

fn read_moment(text: &str, column: usize) -> rusqlite::Result<DateTime> {
    text.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::<jiff::Error>::new(error),
        )
    })
}

pub(crate) fn add_reminder(
    connection: &Connection,
    page: &str,
    source: &str,
    at: DateTime,
) -> Result<()> {
    connection
        .prepare_cached(
            "INSERT INTO reminders (page_id, source_id, at) VALUES (?1, ?2, ?3)
             ON CONFLICT DO NOTHING",
        )?
        .execute([page, source, &as_text(at)])?;
    Ok(())
}

impl Database {
    /// Reminders after `after` and up to `until`, oldest first. Those of pages
    /// that are gone, archived or only templates are left out.
    pub fn due_reminders(&self, after: DateTime, until: DateTime) -> Result<Vec<Due>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT DISTINCT page_id, at FROM reminders JOIN pages ON pages.id = page_id
                 WHERE at > ?1 AND at <= ?2
                     AND deleted_at IS NULL AND archived_at IS NULL AND NOT is_template
                 ORDER BY at, page_id",
            )?
            .query_map([as_text(after), as_text(until)], |row| {
                Ok(Due {
                    page: read_id(row, 0)?,
                    at: read_moment(row.get_ref(1)?.as_str()?, 1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn schedule_runs(&self) -> Result<Vec<ScheduleRun>> {
        Ok(self
            .connection
            .prepare("SELECT database_id, schedule_id, ran_at FROM schedule_runs")?
            .query_map([], |row| {
                Ok(ScheduleRun {
                    database: read_id(row, 0)?,
                    schedule: row.get(1)?,
                    at: read_moment(row.get_ref(2)?.as_str()?, 2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_schedule_run(&mut self, run: &ScheduleRun) -> Result<()> {
        // The database may have been deleted for good meanwhile.
        self.connection.execute(
            "INSERT INTO schedule_runs (database_id, schedule_id, ran_at)
             SELECT page_id, ?2, ?3 FROM databases WHERE page_id = ?1
             ON CONFLICT (database_id, schedule_id) DO UPDATE SET ran_at = excluded.ran_at",
            params![run.database.to_string(), run.schedule, as_text(run.at)],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};
    use tars_core::{Block, Mention, NoteSummary, Remind, RichText, Style, now};
    use tars_data::{
        CellChange, DateValue, Edit, Layout, Moment, PropertyType, RowValues, Schema, Value,
    };

    use super::*;

    fn reminder(hour: i8) -> Block {
        let mention = Mention::Date {
            date: date(2026, 12, 26),
            label: "Today".into(),
            time: Some(time(hour, 0, 0, 0)),
            remind: Some(Remind(60)),
        };
        Block::paragraph(RichText::mention(mention, &Style::default()))
    }

    #[test]
    fn reminders_follow_the_text_and_the_page() {
        let mut database = Database::in_memory();
        let mut note = NoteSummary::new(None);
        let today = date(2026, 12, 26);
        let at = |hour| today.at(hour, 0, 0, 0);
        let due = |database: &Database| -> Vec<_> {
            let due = database.due_reminders(at(0), at(23)).unwrap();
            due.iter().map(|due| due.at.hour()).collect()
        };
        database
            .save_note(&note, &[reminder(15), reminder(9)])
            .unwrap();
        assert_eq!(due(&database), [8, 14]);
        let between = database.due_reminders(at(8), at(14)).unwrap();
        assert_eq!(
            between.len(),
            1,
            "the first moment is over, the last counts"
        );
        database.save_note(&note, &[reminder(9)]).unwrap();
        assert_eq!(due(&database), [8]);
        note.archived_at = Some(now());
        database.save_note_details(&note).unwrap();
        assert!(due(&database).is_empty());
        note.archived_at = None;
        database.save_note_details(&note).unwrap();
        // A locked note still reminds, and only its title is known.
        database.add_password("a", "").unwrap();
        database.lock_note(note.id).unwrap();
        database.lock_all();
        assert_eq!(due(&database), [8]);
    }

    #[test]
    fn a_date_property_reminds_until_it_is_cleared() {
        let mut database = Database::in_memory();
        let page = NoteSummary::new(None);
        database.save_note(&page, &[]).unwrap();
        let mut schema = Schema::new(Layout::Table);
        let property = schema.add_property(PropertyType::Date);
        database.create_database(page.id, &schema).unwrap();
        let row = NoteSummary {
            parent: Some(page.id),
            ..NoteSummary::new(None)
        };
        let day = date(2026, 12, 26);
        let value = DateValue {
            remind: Some(Remind(0)),
            ..DateValue::on(Moment::from(day))
        };
        let values = RowValues {
            number: 1,
            position: 1.0,
            is_template: false,
            cells: [(property, Value::Date(value))].into(),
        };
        database
            .add_rows(page.id, &[(row.clone(), values)])
            .unwrap();
        let due = |database: &Database| {
            let start = day.at(0, 0, 0, 0);
            database.due_reminders(start, day.at(9, 0, 0, 0)).unwrap()
        };
        assert_eq!(due(&database).len(), 1);
        // Writing in the row's page leaves the property's reminder alone.
        database.save_note(&row, &[Block::paragraph("x")]).unwrap();
        assert_eq!(due(&database).len(), 1);
        let edit = Edit {
            cells: vec![CellChange {
                row: row.id,
                property,
                value: None,
            }],
            ..Edit::default()
        };
        database.save_edit(page.id, &schema, &edit, &[]).unwrap();
        assert!(due(&database).is_empty());
    }

    #[test]
    fn the_last_run_is_remembered() {
        let mut database = Database::in_memory();
        let page = NoteSummary::new(None);
        database.save_note(&page, &[]).unwrap();
        let mut run = ScheduleRun {
            database: page.id,
            schedule: "daily".into(),
            at: date(2026, 1, 2).at(3, 4, 5, 0),
        };
        database.save_schedule_run(&run).unwrap();
        assert!(database.schedule_runs().unwrap().is_empty(), "no database");
        let schema = Schema::new(Layout::Table);
        database.create_database(page.id, &schema).unwrap();
        database.save_schedule_run(&run).unwrap();
        run.at = date(2026, 1, 3).at(3, 4, 5, 0);
        database.save_schedule_run(&run).unwrap();
        assert_eq!(database.schedule_runs().unwrap(), [run]);
    }
}
