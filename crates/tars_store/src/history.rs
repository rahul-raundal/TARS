//! What pages said before.

use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use tars_core::{Block, BlockId, Document, PageFacts, PageId, StoredBlock, now};

use crate::{
    Database, Result, StoreError,
    database::{read_time, title_of},
    synced,
    vault::{Key, Keys, read_sealed, vault_of},
};

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// How often a version is kept while the user writes.
const BETWEEN: i64 = 10 * MINUTE;
/// How long the user must have stopped for one to be kept sooner.
const PAUSE: i64 = 2 * MINUTE;

/// A page as it was, without its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageVersion {
    pub id: i64,
    pub title: String,
    /// When the page got this content.
    pub edited_at: jiff::Timestamp,
}

/// The blocks of a page in one piece, as JSON.
#[derive(Serialize, Deserialize)]
pub(crate) struct Snapshot {
    v: u32,
    blocks: Vec<SnapshotBlock>,
}

#[derive(Serialize, Deserialize)]
struct SnapshotBlock {
    id: String,
    #[serde(flatten)]
    block: StoredBlock,
}

/// What encrypted content of a page is bound to.
pub(crate) fn about(page: PageId) -> String {
    format!("tars page 1 {page}")
}

impl Snapshot {
    pub(crate) fn new(blocks: &[Block]) -> Result<Self> {
        let blocks = blocks.iter().map(|block| {
            Ok(SnapshotBlock {
                id: block.id.to_string(),
                block: StoredBlock::new(block)?,
            })
        });
        Ok(Self {
            v: 1,
            blocks: blocks.collect::<Result<_>>()?,
        })
    }

    pub(crate) fn into_blocks(self) -> Vec<Block> {
        self.blocks
            .into_iter()
            .map(|block| {
                let id = block.id.parse().unwrap_or_else(|_| BlockId::new());
                block.block.into_block(id)
            })
            .collect()
    }

    pub(crate) fn seal(&self, key: &Key, page: PageId) -> Result<Vec<u8>> {
        key.seal(
            &about(page),
            &zeroize::Zeroizing::new(serde_json::to_vec(self)?),
        )
    }

    pub(crate) fn open(data: &[u8], key: &Key, page: PageId) -> Result<Self> {
        // The message of the error could have some of the note in it.
        serde_json::from_slice(&key.open(&about(page), data)?).map_err(|_| StoreError::Damaged)
    }
}

/// Keeps what a page says now, before `blocks` take its place. Not if a version
/// was kept a moment ago, or if nothing would change.
pub(crate) fn keep(
    connection: &Connection,
    keys: &Keys,
    page: PageId,
    title: &str,
    blocks: &[Block],
) -> Result<()> {
    let id = page.to_string();
    let now = now().as_millisecond();
    let Some((edited, taken)) = connection
        .prepare_cached(
            "SELECT edited_at,
                 (SELECT max(taken_at) FROM page_versions WHERE page_id = pages.id)
             FROM pages WHERE id = ?1",
        )?
        .query_row([&id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?))
        })
        .optional()?
    else {
        return Ok(());
    };
    if taken.is_some_and(|taken| now - taken < BETWEEN) && now - edited < PAUSE {
        return Ok(());
    }
    let vault = vault_of(connection, page)?;
    let old = match vault {
        Some(vault) => read_sealed(connection, keys, page, vault)?,
        None => synced::read_page(connection, page)?,
    };
    let old_title = title_of(connection, page)?;
    let is_blank = old_title.is_empty() && Document::new(old.clone()).is_blank();
    if is_blank || (old == blocks && old_title == title) {
        return Ok(());
    }
    insert(connection, keys, page, vault, edited, &old_title, &old)
}

fn insert(
    connection: &Connection,
    keys: &Keys,
    page: PageId,
    vault: Option<i64>,
    edited: i64,
    title: &str,
    blocks: &[Block],
) -> Result<()> {
    let snapshot = Snapshot::new(blocks)?;
    let data = match vault {
        Some(vault) => snapshot.seal(keys.get(vault)?, page)?,
        None => serde_json::to_vec(&snapshot)?,
    };
    connection
        .prepare_cached(
            "INSERT INTO page_versions (page_id, edited_at, taken_at, title, vault_id, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?
        .execute(params![
            page.to_string(),
            edited,
            now().as_millisecond(),
            title,
            vault,
            data
        ])?;
    let version = connection.last_insert_rowid();
    for hash in PageFacts::new(blocks)
        .files
        .iter()
        .filter_map(|file| file.hash.as_ref())
    {
        connection
            .prepare_cached(
                "INSERT INTO version_files (version_id, hash) VALUES (?1, ?2)
                 ON CONFLICT DO NOTHING",
            )?
            .execute(params![version, hash.as_str()])?;
    }
    Ok(())
}

/// Changes how the old versions of a page are stored when it is locked or
/// unlocked.
pub(crate) fn reseal(
    connection: &Connection,
    page: PageId,
    change: impl Fn(&[u8]) -> Result<Vec<u8>>,
    vault: Option<i64>,
) -> Result<()> {
    let versions: Vec<(i64, Vec<u8>)> = connection
        .prepare("SELECT id, data FROM page_versions WHERE page_id = ?1")?
        .query_map([page.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, data) in versions {
        connection.execute(
            "UPDATE page_versions SET data = ?2, vault_id = ?3 WHERE id = ?1",
            params![id, change(&data)?, vault],
        )?;
    }
    Ok(())
}

impl Database {
    /// The versions of a page, newest first.
    pub fn versions(&self, page: PageId) -> Result<Vec<PageVersion>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT id, title, edited_at FROM page_versions
                 WHERE page_id = ?1 ORDER BY edited_at DESC, id DESC",
            )?
            .query_map([page.to_string()], |row| {
                Ok(PageVersion {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    edited_at: read_time(row, 2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn version_blocks(&self, page: PageId, version: i64) -> Result<Vec<Block>> {
        let (data, vault): (Vec<u8>, Option<i64>) = self
            .connection
            .prepare_cached(
                "SELECT data, vault_id FROM page_versions WHERE id = ?1 AND page_id = ?2",
            )?
            .query_row(params![version, page.to_string()], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let snapshot = match vault {
            Some(vault) => Snapshot::open(&data, self.keys.get(vault)?, page)?,
            None => serde_json::from_slice(&data).map_err(|_| StoreError::Damaged)?,
        };
        Ok(snapshot.into_blocks())
    }

    /// Keeps the page as it is now, whatever was kept before. Call it before an
    /// old version takes its place.
    pub fn keep_version(&mut self, page: PageId) -> Result<()> {
        let transaction = self.connection.transaction()?;
        let id = page.to_string();
        let vault = vault_of(&transaction, page)?;
        let blocks = match vault {
            Some(vault) => read_sealed(&transaction, &self.keys, page, vault)?,
            None => synced::read_page(&transaction, page)?,
        };
        let (title, edited): (String, i64) = transaction.query_row(
            "SELECT title, edited_at FROM pages WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        insert(
            &transaction,
            &self.keys,
            page,
            vault,
            edited,
            &title,
            &blocks,
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Keeps every version of the last two days, then one an hour for a month,
    /// one a day for a year, and one a month after that.
    pub fn thin_out_versions(&mut self, now: jiff::Timestamp) -> Result<usize> {
        let now = now.as_millisecond();
        Ok(self.connection.execute(
            "DELETE FROM page_versions WHERE id IN (
                 SELECT id FROM (
                     SELECT id, row_number() OVER (
                         PARTITION BY page_id, step, taken_at / step
                         ORDER BY taken_at DESC, id DESC
                     ) AS place
                     FROM (
                         SELECT id, page_id, taken_at,
                             CASE WHEN taken_at > ?1 - 30 * ?2 THEN ?3
                                  WHEN taken_at > ?1 - 365 * ?2 THEN ?2
                                  ELSE 30 * ?2 END AS step
                         FROM page_versions WHERE taken_at < ?1 - 2 * ?2
                     )
                 ) WHERE place > 1
             )",
            [now, DAY, HOUR],
        )?)
    }
}

#[cfg(test)]
mod tests {
    use jiff::{Timestamp, ToSpan as _};
    use tars_core::{NoteSummary, plain_text};

    use super::*;

    fn text(blocks: &[Block]) -> String {
        plain_text(blocks)
    }

    /// Makes everything about the page's versions and its last edit older.
    fn wait(database: &Database, minutes: i64) {
        database
            .connection
            .execute_batch(&format!(
                "UPDATE pages SET edited_at = edited_at - {0};
                 UPDATE page_versions SET taken_at = taken_at - {0}, edited_at = edited_at - {0};",
                minutes * MINUTE
            ))
            .unwrap();
    }

    #[test]
    fn a_version_is_kept_every_ten_minutes_and_after_a_pause() {
        let mut database = Database::in_memory();
        let mut note = NoteSummary::new(None);
        let mut block = Block::paragraph("");
        let mut save = |database: &mut Database, content: &str| {
            note.edited_at = now();
            block.kind = Block::paragraph(content).kind;
            database
                .save_note(&note, std::slice::from_ref(&block))
                .unwrap();
        };
        save(&mut database, "");
        save(&mut database, "one");
        save(&mut database, "two");
        let page = note_id(&database);
        let count = |database: &Database| database.versions(page).unwrap().len();
        // The blank page at the start is not worth keeping.
        assert_eq!(count(&database), 1);
        save(&mut database, "three");
        assert_eq!(count(&database), 1, "a moment later");
        wait(&database, 3);
        save(&mut database, "four");
        assert_eq!(count(&database), 2, "after a pause");
        save(&mut database, "five");
        assert_eq!(count(&database), 2);
        wait(&database, 11);
        save(&mut database, "five");
        assert_eq!(count(&database), 2, "nothing changed");
        let versions = database.versions(page).unwrap();
        let newest = database.version_blocks(page, versions[0].id).unwrap();
        assert_eq!(text(&newest), "three");
    }

    fn note_id(database: &Database) -> PageId {
        database.library().unwrap().notes[0].id
    }

    #[test]
    fn old_versions_are_thinned_out() {
        let mut database = Database::in_memory();
        let note = NoteSummary::new(None);
        database.save_note(&note, &[Block::paragraph("a")]).unwrap();
        let now: Timestamp = "2026-12-26T12:00:00Z".parse().unwrap();
        // Every 20 minutes for three days, then once an hour for two more.
        let times = (0..216)
            .map(|step| now - (step * 20).minutes())
            .chain((72..120).map(|hours| now - hours.hours()));
        for time in times {
            database.keep_version(note.id).unwrap();
            database
                .connection
                .execute(
                    "UPDATE page_versions SET taken_at = ?1 WHERE id = last_insert_rowid()",
                    [time.as_millisecond()],
                )
                .unwrap();
        }
        database.thin_out_versions(now).unwrap();
        let count = |from: i64, to: i64| -> i64 {
            database
                .connection
                .query_row(
                    "SELECT count(*) FROM page_versions WHERE taken_at > ?1 AND taken_at <= ?2",
                    [
                        (now - from.hours()).as_millisecond(),
                        (now - to.hours()).as_millisecond(),
                    ],
                    |row| row.get(0),
                )
                .unwrap()
        };
        assert_eq!(count(48, 0), 144);
        assert_eq!(count(71, 49), 22);
        assert_eq!(count(119, 73), 46);
        assert_eq!(database.thin_out_versions(now).unwrap(), 0);
    }
}
