use std::{
    fs,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, TransactionBehavior};

use crate::{Result, StoreError};

/// Every schema change, in order. Never edit, reorder or remove a released one.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_notes.sql"),
    include_str!("../migrations/0002_blocks_and_page_look.sql"),
    include_str!("../migrations/0003_links_tags_and_search.sql"),
    include_str!("../migrations/0004_files_and_synced_blocks.sql"),
    include_str!("../migrations/0005_databases.sql"),
    include_str!("../migrations/0006_templates_and_linked_databases.sql"),
    include_str!("../migrations/0007_history_locks_and_comments.sql"),
    include_str!("../migrations/0008_calendars.sql"),
];

const BACKUPS_TO_KEEP: usize = 3;

/// Brings the database up to date. `backups` is where a copy goes first.
pub(crate) fn run(connection: &mut Connection, backups: &Path) -> Result<()> {
    run_list(connection, backups, MIGRATIONS)
}

fn run_list(connection: &mut Connection, backups: &Path, migrations: &[&str]) -> Result<()> {
    let version = current_version(connection)?;
    if version > migrations.len() {
        return Err(StoreError::NewerDatabase {
            found: version,
            supported: migrations.len(),
        });
    }
    if version == migrations.len() {
        return Ok(());
    }
    if version > 0 {
        back_up(connection, backups, version)?;
    }

    for (number, sql) in (1_u32..).zip(migrations).skip(version) {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another process may have migrated while this one waited for the lock.
        if current_version(&transaction)? >= number as usize {
            continue;
        }
        transaction.execute_batch(sql)?;
        if transaction
            .prepare("PRAGMA foreign_key_check")?
            .exists([])?
        {
            return Err(StoreError::BrokenReferences);
        }
        transaction.pragma_update(None, "user_version", number)?;
        transaction.commit()?;
        tracing::info!(version = number, "database updated");
    }
    connection.execute_batch("PRAGMA optimize")?;
    Ok(())
}

fn current_version(connection: &Connection) -> Result<usize> {
    let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok(version as usize)
}

fn back_up(connection: &Connection, folder: &Path, version: usize) -> Result<()> {
    fs::create_dir_all(folder).map_err(|source| StoreError::CreateFolder {
        path: folder.to_owned(),
        source,
    })?;
    let millis = jiff::Timestamp::now().as_millisecond();
    let path = folder.join(format!("tars-{millis}-v{version}.db"));
    // Includes changes still in the write-ahead log, which copying the file would miss.
    connection.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;

    let check: String =
        Connection::open(&path)?.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if check != "ok" {
        return Err(StoreError::BackupDamaged);
    }
    remove_old_backups(folder);
    Ok(())
}

/// Failing to tidy up must not stop the update, so problems are only logged.
fn remove_old_backups(folder: &Path) {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!("could not list old backups: {error}");
            return;
        }
    };
    let mut backups: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("tars-") && name.ends_with(".db")
        })
        .collect();
    // The names start with the time, so this puts the oldest first.
    backups.sort();
    let excess = backups.len().saturating_sub(BACKUPS_TO_KEEP);
    for path in &backups[..excess] {
        if let Err(error) = fs::remove_file(path) {
            tracing::warn!("could not remove an old backup: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: &str = "ALTER TABLE pages ADD COLUMN test TEXT;";
    const BROKEN: &str = "ALTER TABLE pages ADD COLUMN test TEXT; SELECT * FROM missing;";

    fn count(folder: &Path) -> usize {
        fs::read_dir(folder).map_or(0, Iterator::count)
    }

    fn database_with_a_page() -> Connection {
        let mut connection = Connection::open_in_memory().unwrap();
        run_list(&mut connection, Path::new("unused"), &MIGRATIONS[..1]).unwrap();
        connection
            .execute(
                "INSERT INTO pages VALUES ('p', NULL, 'नोट 🙂', '', 1, 2, NULL, 0)",
                [],
            )
            .unwrap();
        connection
    }

    fn title(connection: &Connection) -> String {
        connection
            .query_row("SELECT title FROM pages", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn a_new_database_gets_every_migration_and_no_backup() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = Connection::open_in_memory().unwrap();
        run(&mut connection, folder.path()).unwrap();
        assert_eq!(current_version(&connection).unwrap(), MIGRATIONS.len());
        assert_eq!(count(folder.path()), 0);
    }

    #[test]
    fn running_twice_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = Connection::open_in_memory().unwrap();
        run(&mut connection, folder.path()).unwrap();
        run(&mut connection, folder.path()).unwrap();
        assert_eq!(count(folder.path()), 0);
    }

    #[test]
    fn updating_backs_up_first_and_keeps_the_notes() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = database_with_a_page();
        run_list(&mut connection, folder.path(), &[MIGRATIONS[0], SECOND]).unwrap();
        assert_eq!(title(&connection), "नोट 🙂");

        let backup = fs::read_dir(folder.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        let backup = Connection::open(backup.path()).unwrap();
        assert_eq!(title(&backup), "नोट 🙂");
        assert_eq!(current_version(&backup).unwrap(), 1);
    }

    /// Real rows from version 1, through every later migration.
    #[test]
    fn notes_from_the_first_version_are_all_kept() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = Connection::open_in_memory().unwrap();
        run_list(&mut connection, Path::new("unused"), &MIGRATIONS[..1]).unwrap();
        connection
            .execute_batch(
                r#"INSERT INTO folders VALUES ('f1', NULL, 'Work', 0, NULL);
                INSERT INTO folders VALUES ('f2', 'f1', '', 0, 'title');
                INSERT INTO pages VALUES ('p1', 'f2', 'नोट 🙂', 'a', 1, 2, NULL, 1);
                INSERT INTO pages VALUES ('p2', NULL, '', '', 3, 4, 5, 0);
                INSERT INTO blocks VALUES ('b1', 'p1', 0, 'paragraph', '{"v":1,"text":"a"}');
                INSERT INTO blocks VALUES ('b2', 'p1', 1, 'paragraph', '{"v":2,"text":""}');"#,
            )
            .unwrap();
        run(&mut connection, folder.path()).unwrap();

        let rows = |sql: &str| -> Vec<String> {
            let mut statement = connection.prepare(sql).unwrap();
            let rows = statement.query_map([], |row| row.get(0)).unwrap();
            rows.collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(
            rows(
                "SELECT concat_ws('|', id, ifnull(folder_id, '-'), title, preview, created_at,
                     edited_at, ifnull(deleted_at, '-'), pinned, font, small_text, full_width)
                 FROM pages ORDER BY id"
            ),
            [
                "p1|f2|नोट 🙂|a|1|2|-|1|default|0|0",
                "p2|-|||3|4|5|0|default|0|0"
            ]
        );
        assert_eq!(
            rows(
                "SELECT concat_ws('|', id, page_id, position, depth, body) FROM blocks ORDER BY id"
            ),
            [
                r#"b1|p1|0|0|{"v":1,"text":"a"}"#,
                r#"b2|p1|1|0|{"v":2,"text":""}"#
            ]
        );
        assert_eq!(rows("SELECT id FROM folders ORDER BY id"), ["f1", "f2"]);
        assert_eq!(
            rows(
                "SELECT concat_ws('|', id, ifnull(parent_id, '-'), locked, ifnull(favorite, '-'),
                     ifnull(opened_at, '-'), checklist)
                 FROM pages ORDER BY id"
            ),
            ["p1|-|0|-|-|none", "p2|-|0|-|-|none"]
        );
        assert_eq!(
            rows("SELECT page_id FROM page_text WHERE id IN (SELECT rowid FROM search('नोट'))"),
            ["p1"]
        );
    }

    /// Real rows from version 2, with every kind of value that version 3 reads.
    #[test]
    fn checklists_and_text_from_the_second_version_are_filled_in() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = Connection::open_in_memory().unwrap();
        run_list(&mut connection, Path::new("unused"), &MIGRATIONS[..2]).unwrap();
        connection
            .execute_batch(
                r#"INSERT INTO pages VALUES ('p1', NULL, 'One', '', 1, 2, NULL, 0, 'serif', 1, 0);
                INSERT INTO pages VALUES ('p2', NULL, '', '', 1, 2, 5, 0, 'default', 0, 1);
                INSERT INTO pages VALUES ('p3', NULL, 'Empty', '', 1, 2, NULL, 0, 'default', 0, 1);
                INSERT INTO blocks VALUES ('b1', 'p1', 1, 'to_do', '{"v":3,"text":"second","checked":true}', 0);
                INSERT INTO blocks VALUES ('b2', 'p1', 0, 'to_do', '{"v":3,"text":"first","checked":false}', 0);
                INSERT INTO blocks VALUES ('b3', 'p1', 2, 'divider', '{"v":3}', 0);
                INSERT INTO blocks VALUES ('b4', 'p2', 0, 'to_do', '{"v":3,"text":"done","checked":true}', 1);
                INSERT INTO blocks VALUES ('b5', 'p2', 1, 'hologram', '{"v":9}', 1);"#,
            )
            .unwrap();
        run(&mut connection, folder.path()).unwrap();
        let rows = |sql: &str| -> Vec<String> {
            let mut statement = connection.prepare(sql).unwrap();
            let rows = statement.query_map([], |row| row.get(0)).unwrap();
            rows.collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(
            rows("SELECT concat_ws('|', id, checklist, font) FROM pages ORDER BY id"),
            [
                "p1|unfinished|serif",
                "p2|finished|default",
                "p3|none|default"
            ]
        );
        assert_eq!(
            rows("SELECT concat_ws('|', title, body) FROM page_text ORDER BY page_id"),
            ["One|first\nsecond", "|done", "Empty|"]
        );
        assert_eq!(rows("SELECT id FROM blocks ORDER BY id").len(), 5);
    }

    /// Real rows from version 3 with every column filled in.
    #[test]
    fn pages_from_the_third_version_are_all_kept() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = Connection::open_in_memory().unwrap();
        run_list(&mut connection, Path::new("unused"), &MIGRATIONS[..3]).unwrap();
        connection
            .execute_batch(
                r#"INSERT INTO pages VALUES
                    ('p1', NULL, 'नोट', 'x', 1, 2, 3, 1, 'mono', 1, 1, NULL, 1, 4, 5, 'finished');
                INSERT INTO blocks VALUES ('b1', 'p1', 0, 'callout', '{"v":4,"text":"x"}', 2);
                INSERT INTO page_text VALUES (7, 'p1', 'नोट', 'x');"#,
            )
            .unwrap();
        run(&mut connection, folder.path()).unwrap();
        let row =
            |sql: &str| -> String { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(
            row(
                "SELECT concat_ws('|', id, title, preview, created_at, edited_at, deleted_at,
                     pinned, font, small_text, full_width, locked, favorite, opened_at, checklist,
                     ifnull(icon, '-'), ifnull(cover, '-'))
                 FROM pages"
            ),
            "p1|नोट|x|1|2|3|1|mono|1|1|1|4|5|finished|-|-"
        );
        assert_eq!(
            row("SELECT concat_ws('|', id, page_id, position, kind, body, depth) FROM blocks"),
            r#"b1|p1|0|callout|{"v":4,"text":"x"}|2"#
        );
        assert_eq!(row("SELECT concat_ws('|', id, body) FROM page_text"), "7|x");
    }

    /// Real rows from version 4 in the tables that databases build on.
    #[test]
    fn files_and_pages_from_the_fourth_version_are_all_kept() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = Connection::open_in_memory().unwrap();
        run_list(&mut connection, Path::new("unused"), &MIGRATIONS[..4]).unwrap();
        connection
            .execute_batch(
                r#"INSERT INTO pages VALUES
                    ('p1', NULL, 'नोट', '', 1, 2, NULL, 0, 'mono', 0, 0, NULL, 0, NULL, 5, 'none',
                     '{"emoji":"🙂"}', '{"picture":{"gradient":1}}');
                INSERT INTO pages VALUES
                    ('p2', NULL, '', '', 1, 2, 9, 0, 'default', 0, 0, 'p1', 1, 3, NULL, 'none',
                     NULL, NULL);
                INSERT INTO blocks VALUES ('b1', 'p1', 0, 'page', '{"v":5,"page":"p2"}', 0);
                INSERT INTO attachments VALUES (printf('%064d', 7), 10, 1, NULL);
                INSERT INTO page_files
                    VALUES (1, 'p1', 'b1', 'image', 'a.png', printf('%064d', 7), 10, NULL);"#,
            )
            .unwrap();
        run(&mut connection, folder.path()).unwrap();
        let row =
            |sql: &str| -> String { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(
            row(
                "SELECT group_concat(concat_ws('|', id, title, ifnull(parent_id, '-'),
                     ifnull(deleted_at, '-'), locked, ifnull(icon, '-'), ifnull(cover, '-')), ';')
                 FROM (SELECT * FROM pages ORDER BY id)"
            ),
            r#"p1|नोट|-|-|0|{"emoji":"🙂"}|{"picture":{"gradient":1}};p2||p1|9|1|-|-"#
        );
        assert_eq!(
            row(
                "SELECT concat_ws('|', title, attachments.size) FROM page_files
                 JOIN attachments USING (hash) JOIN blocks ON blocks.id = block_id"
            ),
            "a.png|10"
        );
        assert_eq!(row("SELECT CAST(count(*) AS TEXT) FROM databases"), "0");
    }

    /// Real rows from version 5: a database with a row, and a deleted property.
    #[test]
    fn databases_from_the_fifth_version_are_all_kept() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = Connection::open_in_memory().unwrap();
        run_list(&mut connection, Path::new("unused"), &MIGRATIONS[..5]).unwrap();
        connection
            .execute_batch(
                r#"INSERT INTO pages (id, title, preview, created_at, edited_at, pinned, parent_id)
                    VALUES ('d', 'नोट 🙂', '', 1, 2, 0, NULL), ('r', '', '', 3, 4, 0, 'd');
                INSERT INTO databases VALUES ('d', 7, 1, 0);
                INSERT INTO properties VALUES
                    ('a', 'd', 0, 'Name', 'title', '{"v":1,"title":null}', 'always', NULL),
                    ('b', 'd', 1, '', 'text', '{"v":1}', 'never', 9);
                INSERT INTO views VALUES ('v', 'd', 0, 'Table', 'table', '{"v":1}');
                INSERT INTO database_rows VALUES ('r', 'd', 6, 0.5);
                INSERT INTO property_values VALUES ('r', 'b', '{"v":1,"text":"नोट"}');"#,
            )
            .unwrap();
        run(&mut connection, folder.path()).unwrap();
        let row =
            |sql: &str| -> String { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(
            row(
                "SELECT concat_ws('|', page_id, next_number, locked, views_locked, settings,
                     ifnull(source_id, '-')) FROM databases"
            ),
            r#"d|7|1|0|{"v":1}|-"#
        );
        assert_eq!(
            row(
                "SELECT group_concat(concat_ws('|', id, title, ifnull(parent_id, '-'),
                     is_template), ';')
                 FROM (SELECT * FROM pages ORDER BY id)"
            ),
            "d|नोट 🙂|-|0;r||d|0"
        );
        assert_eq!(
            row(
                "SELECT concat_ws('|', properties.name, deleted_at, number, value)
                 FROM property_values JOIN database_rows USING (page_id)
                 JOIN properties ON properties.id = property_id"
            ),
            r#"|9|6|{"v":1,"text":"नोट"}"#
        );
        assert_eq!(count(folder.path()), 1);
    }

    /// Real rows from version 6: links, files, synced blocks and a template.
    #[test]
    fn everything_from_the_sixth_version_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = Connection::open_in_memory().unwrap();
        run_list(&mut connection, Path::new("unused"), &MIGRATIONS[..6]).unwrap();
        connection
            .execute_batch(
                r#"INSERT INTO folders (id, name, position) VALUES ('f', 'नोट', 0);
                INSERT INTO pages (id, folder_id, title, preview, created_at, edited_at, pinned,
                    locked, deleted_at, parent_id, is_template) VALUES
                    ('p', 'f', 'नोट 🙂', 'x', 1, 2, 1, 1, NULL, NULL, 0),
                    ('t', NULL, '', '', 1, 2, 0, 0, 9, 'p', 1);
                INSERT INTO blocks VALUES ('b', 'p', 0, 'paragraph', '{"v":7,"text":"x"}', 0);
                INSERT INTO page_text VALUES (7, 'p', 'नोट', 'x');
                INSERT INTO attachments VALUES (printf('%064d', 7), 10, 1, 5);
                INSERT INTO page_tags VALUES ('p', 'work');
                INSERT INTO databases (page_id, next_number) VALUES ('t', 3);
                INSERT INTO settings VALUES ('theme', '"dark"');"#,
            )
            .unwrap();
        run(&mut connection, folder.path()).unwrap();
        let row =
            |sql: &str| -> String { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(
            row(
                "SELECT group_concat(concat_ws('|', id, ifnull(folder_id, '-'), title, preview,
                     created_at, edited_at, pinned, locked, ifnull(deleted_at, '-'),
                     ifnull(parent_id, '-'), is_template, ifnull(archived_at, '-')), ';')
                 FROM (SELECT * FROM pages ORDER BY id)"
            ),
            "p|f|नोट 🙂|x|1|2|1|1|-|-|0|-;t|-|||1|2|0|0|9|p|1|-"
        );
        assert_eq!(
            row(
                "SELECT concat_ws('|', blocks.body, page_text.id, tag, next_number, value,
                     unused_since)
                 FROM blocks, page_text, page_tags, databases, settings, attachments"
            ),
            r#"{"v":7,"text":"x"}|7|work|3|"dark"|5"#
        );
        for table in [
            "vaults",
            "sealed_pages",
            "page_versions",
            "page_comments",
            "reminders",
        ] {
            assert_eq!(
                row(&format!("SELECT CAST(count(*) AS TEXT) FROM {table}")),
                "0"
            );
        }
        assert_eq!(count(folder.path()), 1);
        // A second start changes nothing and makes no other backup.
        run(&mut connection, folder.path()).unwrap();
        assert_eq!(count(folder.path()), 1);
    }

    /// Real rows from version 7: a locked note, an old version, a comment, a
    /// reminder and the text of a file.
    #[test]
    fn everything_from_the_seventh_version_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = Connection::open_in_memory().unwrap();
        run_list(&mut connection, Path::new("unused"), &MIGRATIONS[..7]).unwrap();
        connection
            .execute_batch(
                r#"INSERT INTO folders (id, name, position) VALUES ('f', 'नोट', 0);
                INSERT INTO folders (id, parent_id, name, position) VALUES ('g', 'f', '', 1);
                INSERT INTO pages (id, folder_id, title, preview, created_at, edited_at, pinned,
                    locked, deleted_at, archived_at) VALUES
                    ('p', 'g', 'नोट 🙂', 'x', 1, 2, 1, 1, NULL, 4),
                    ('t', NULL, '', '', 1, 2, 0, 0, 9, NULL);
                INSERT INTO vaults VALUES (3, 'hint', x'01', 8, 1, x'02', 5);
                INSERT INTO sealed_pages VALUES ('p', 3, x'0304');
                INSERT INTO page_versions VALUES (6, 't', 1, 2, 'old', NULL, x'05');
                INSERT INTO page_comments VALUES ('t', NULL, x'06');
                INSERT INTO reminders VALUES ('t', 'b', '2026-12-26T09:00:00');
                INSERT INTO attachments VALUES (printf('%064d', 7), 10, 1, 5);
                INSERT INTO file_text VALUES (9, printf('%064d', 7), 'नोट');
                INSERT INTO settings VALUES ('theme', '"dark"');"#,
            )
            .unwrap();
        run(&mut connection, folder.path()).unwrap();
        let row =
            |sql: &str| -> String { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(
            row(
                "SELECT group_concat(concat_ws('|', id, ifnull(folder_id, '-'), title, edited_at,
                     pinned, locked, ifnull(deleted_at, '-'), ifnull(archived_at, '-')), ';')
                 FROM (SELECT * FROM pages ORDER BY id)"
            ),
            "p|g|नोट 🙂|2|1|1|-|4;t|-||2|0|0|9|-"
        );
        assert_eq!(
            row(
                "SELECT concat_ws('|', folders.parent_id, hint, hex(sealed_pages.data),
                     page_versions.title, hex(page_comments.data), at, body, value)
                 FROM folders, vaults, sealed_pages, page_versions, page_comments, reminders,
                     file_text, settings
                 WHERE folders.id = 'g'"
            ),
            "f|hint|0304|old|06|2026-12-26T09:00:00|नोट|\"dark\""
        );
        for table in ["calendars", "event_notes"] {
            assert_eq!(
                row(&format!("SELECT CAST(count(*) AS TEXT) FROM {table}")),
                "0"
            );
        }
        assert_eq!(count(folder.path()), 1);
        // A second start changes nothing and makes no other backup.
        run(&mut connection, folder.path()).unwrap();
        assert_eq!(count(folder.path()), 1);
    }

    #[test]
    fn a_failed_update_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let mut connection = database_with_a_page();
        assert!(run_list(&mut connection, folder.path(), &[MIGRATIONS[0], BROKEN]).is_err());
        assert_eq!(current_version(&connection).unwrap(), 1);
        assert!(connection.prepare("SELECT test FROM pages").is_err());
        assert_eq!(title(&connection), "नोट 🙂");
    }

    #[test]
    fn a_newer_database_is_refused() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, "user_version", 999).unwrap();
        assert!(matches!(
            run(&mut connection, Path::new("unused")),
            Err(StoreError::NewerDatabase { found: 999, .. })
        ));
    }

    #[test]
    fn only_the_newest_backups_are_kept() {
        let folder = tempfile::tempdir().unwrap();
        for time in 1..=5 {
            fs::write(folder.path().join(format!("tars-{time}-v1.db")), "").unwrap();
        }
        fs::write(folder.path().join("mine.txt"), "").unwrap();
        remove_old_backups(folder.path());
        assert_eq!(count(folder.path()), BACKUPS_TO_KEEP + 1);
        assert!(folder.path().join("tars-5-v1.db").exists());
        assert!(!folder.path().join("tars-2-v1.db").exists());
    }
}
