//! Content that is shown on more than one page and stored once.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, params};
use tars_core::{
    Block, BlockId, BlockKind, PageFacts, PageId, PageRole, StoredBlock, SyncId, SyncRole, preview,
};

use crate::{
    Database, Result,
    database::{read_block, read_id, title_of, write_content},
    vault::Keys,
};

/// What a page contains now that synced content on it has changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedPage {
    pub page: PageId,
    pub facts: PageFacts,
    pub preview: String,
}

/// What else changed when a page was saved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saved {
    /// Synced content that is different now.
    pub synced: Vec<(SyncId, Vec<Block>)>,
    /// The other pages that show it.
    pub pages: Vec<ChangedPage>,
}

/// What to do with the copies when the original goes away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copies {
    /// They become ordinary blocks.
    Keep,
    Delete,
}

/// The blocks inside a synced one, as if they were at the top of a page.
fn content(blocks: &[Block], at: usize) -> Vec<Block> {
    let depth = blocks[at].depth;
    blocks[at + 1..]
        .iter()
        .take_while(|block| block.depth > depth)
        .map(|block| block.clone().at_depth(block.depth - depth - 1))
        .collect()
}

fn read(connection: &Connection, sync: SyncId) -> Result<Vec<Block>> {
    Ok(connection
        .prepare_cached(
            "SELECT id, kind, depth, body FROM synced_blocks
             WHERE synced_id = ?1 ORDER BY position",
        )?
        .query_map([sync.to_string()], read_block)?
        .collect::<rusqlite::Result<_>>()?)
}

/// Fills in the content of the synced blocks on a page.
pub(crate) fn fill(
    connection: &Connection,
    page: PageId,
    blocks: Vec<Block>,
) -> Result<Vec<Block>> {
    if blocks.iter().all(|block| block.synced().is_none()) {
        return Ok(blocks);
    }
    let mut filled = Vec::with_capacity(blocks.len());
    let mut living = BTreeSet::new();
    let mut shown = BTreeSet::new();
    for block in blocks {
        let (depth, place) = (block.depth, block.synced());
        filled.push(block);
        let Some((sync, _)) = place else { continue };
        let is_first = shown.insert(sync);
        for mut block in read(connection, sync)? {
            // Every block in a page needs its own ID.
            if !is_first {
                block.id = BlockId::new();
            }
            block.depth += depth + 1;
            if let BlockKind::Page {
                page: inner, role, ..
            } = &mut block.kind
            {
                let lives_here = is_inside(connection, *inner, page)? && living.insert(*inner);
                *role = if lives_here && *role == PageRole::Inline {
                    PageRole::Inline
                } else if lives_here {
                    PageRole::SubPage
                } else {
                    PageRole::Link
                };
            }
            filled.push(block);
        }
    }
    Ok(filled)
}

fn is_inside(connection: &Connection, page: PageId, parent: PageId) -> Result<bool> {
    Ok(connection
        .prepare_cached("SELECT 1 FROM pages WHERE id = ?1 AND parent_id = ?2")?
        .exists([page.to_string(), parent.to_string()])?)
}

/// The blocks of a page itself, without the content of synced ones.
pub(crate) fn own_blocks(blocks: &[Block]) -> impl Iterator<Item = &Block> {
    let mut around: Option<usize> = None;
    blocks.iter().filter(move |block| {
        if around.is_some_and(|depth| block.depth > depth) {
            return false;
        }
        around = block.synced().map(|_| block.depth);
        true
    })
}

/// Saves the synced content on a page. Returns what is different now. Call it
/// before the page's own blocks are saved, as they refer to it.
pub(crate) fn write(
    connection: &Connection,
    blocks: &[Block],
) -> Result<Vec<(SyncId, Vec<Block>)>> {
    let mut on_page: BTreeMap<SyncId, Vec<Block>> = BTreeMap::new();
    for (at, block) in blocks.iter().enumerate() {
        if let Some((sync, _)) = block.synced() {
            on_page.entry(sync).or_insert_with(|| content(blocks, at));
        }
    }
    let mut changed = Vec::new();
    for (sync, blocks) in on_page {
        let id = sync.to_string();
        connection
            .prepare_cached("INSERT INTO synced (id) VALUES (?1) ON CONFLICT DO NOTHING")?
            .execute([&id])?;
        let old = read(connection, sync)?;
        let is_same = old.len() == blocks.len()
            && old.iter().zip(&blocks).all(|(old, new)| {
                old.depth == new.depth && old.tint == new.tint && {
                    let mut old = old.clone();
                    let mut new = new.clone();
                    // Which page it lives on is not a part of the content.
                    old.link_sub_page();
                    new.link_sub_page();
                    old.kind == new.kind
                }
            });
        if is_same {
            continue;
        }
        connection
            .prepare_cached("DELETE FROM synced_blocks WHERE synced_id = ?1")?
            .execute([&id])?;
        let mut insert = connection.prepare_cached(
            "INSERT INTO synced_blocks (synced_id, position, id, kind, depth, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for (position, block) in (0_i64..).zip(&blocks) {
            let stored = StoredBlock::new(block)?;
            let depth = i64::try_from(stored.depth).unwrap_or(i64::MAX);
            insert.execute(params![
                id,
                position,
                block.id.to_string(),
                stored.kind,
                depth,
                stored.body
            ])?;
        }
        changed.push((sync, blocks));
    }
    Ok(changed)
}

/// Saves which synced content a page shows.
pub(crate) fn write_places(connection: &Connection, page: PageId, blocks: &[Block]) -> Result<()> {
    let mut insert = connection.prepare_cached(
        "INSERT INTO synced_places (block_id, page_id, synced_id, original)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for block in blocks {
        if let Some((sync, role)) = block.synced() {
            insert.execute(params![
                block.id.to_string(),
                page.to_string(),
                sync.to_string(),
                role == SyncRole::Original
            ])?;
        }
    }
    Ok(())
}

/// Removes content that no page shows any more.
pub(crate) fn remove_unused(connection: &Connection) -> Result<()> {
    connection
        .prepare_cached(
            "DELETE FROM synced
             WHERE id NOT IN (SELECT synced_id FROM synced_places)",
        )?
        .execute([])?;
    Ok(())
}

fn pages_with(connection: &Connection, sync: SyncId) -> Result<Vec<PageId>> {
    Ok(connection
        .prepare_cached("SELECT DISTINCT page_id FROM synced_places WHERE synced_id = ?1")?
        .query_map([sync.to_string()], |row| read_id(row, 0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Works out again what pages with changed content contain.
pub(crate) fn update_pages(
    connection: &Connection,
    keys: &Keys,
    saved: PageId,
    synced: &[(SyncId, Vec<Block>)],
) -> Result<Vec<ChangedPage>> {
    let mut pages = BTreeSet::new();
    for (sync, _) in synced {
        pages.extend(pages_with(connection, *sync)?);
    }
    pages.remove(&saved);
    pages
        .into_iter()
        .map(|page| {
            let blocks = read_page(connection, page)?;
            rewrite(connection, keys, page, &blocks)
        })
        .collect()
}

pub(crate) fn read_page(connection: &Connection, page: PageId) -> Result<Vec<Block>> {
    let blocks = connection
        .prepare_cached(
            "SELECT id, kind, depth, body FROM blocks WHERE page_id = ?1 ORDER BY position",
        )?
        .query_map([page.to_string()], read_block)?
        .collect::<rusqlite::Result<_>>()?;
    fill(connection, page, blocks)
}

fn rewrite(
    connection: &Connection,
    keys: &Keys,
    page: PageId,
    blocks: &[Block],
) -> Result<ChangedPage> {
    let title = title_of(connection, page)?;
    let facts = write_content(connection, keys, page, &title, blocks)?;
    let preview = preview(blocks);
    connection
        .prepare_cached("UPDATE pages SET preview = ?2 WHERE id = ?1")?
        .execute(params![page.to_string(), preview])?;
    Ok(ChangedPage {
        page,
        facts,
        preview,
    })
}

impl Database {
    /// Ends the syncing of some content on every page except `without`, which
    /// is open and changes by itself. Returns the pages that changed. Either
    /// all of them change or none does.
    pub fn end_sync(
        &mut self,
        sync: SyncId,
        copies: Copies,
        without: Option<PageId>,
    ) -> Result<Vec<ChangedPage>> {
        let transaction = self.connection.transaction()?;
        let mut changed = Vec::new();
        for page in pages_with(&transaction, sync)? {
            if Some(page) == without {
                continue;
            }
            let blocks = end_sync_in(read_page(&transaction, page)?, sync, copies);
            changed.push(rewrite(&transaction, &self.keys, page, &blocks)?);
        }
        remove_unused(&transaction)?;
        transaction.commit()?;
        Ok(changed)
    }
}

/// Removes the places of some content from a page, or makes them ordinary
/// blocks.
fn end_sync_in(blocks: Vec<Block>, sync: SyncId, copies: Copies) -> Vec<Block> {
    let mut out = Vec::with_capacity(blocks.len());
    let mut around: Option<usize> = None;
    for mut block in blocks {
        if around.is_some_and(|depth| block.depth > depth) {
            match copies {
                Copies::Keep => {
                    block.id = BlockId::new();
                    block.depth -= 1;
                    out.push(block);
                }
                Copies::Delete => {}
            }
            continue;
        }
        around = None;
        if block.synced().is_some_and(|(id, _)| id == sync) {
            around = Some(block.depth);
        } else {
            out.push(block);
        }
    }
    if out.is_empty() {
        out.push(Block::paragraph(""));
    }
    out
}

#[cfg(test)]
mod tests {
    use tars_core::{NoteSummary, Selection, plain_text};

    use super::*;

    fn place(sync: SyncId, role: SyncRole, lines: &[&str]) -> Vec<Block> {
        let mut blocks = vec![Block::new(BlockKind::Synced { sync, role })];
        blocks.extend(lines.iter().map(|line| Block::paragraph(*line).at_depth(1)));
        blocks
    }

    fn text(database: &Database, page: &NoteSummary) -> String {
        plain_text(&database.blocks(page.id).unwrap())
    }

    /// Two pages that show the same line.
    fn two_pages() -> (Database, SyncId, NoteSummary, NoteSummary) {
        let mut database = Database::in_memory();
        let sync = SyncId::new();
        let (first, second) = (NoteSummary::new(None), NoteSummary::new(None));
        let mut blocks = place(sync, SyncRole::Original, &["shared"]);
        blocks.push(Block::paragraph("first"));
        database.save_note(&first, &blocks).unwrap();
        let mut blocks = place(sync, SyncRole::Copy, &["shared"]);
        blocks.push(Block::paragraph("second"));
        database.save_note(&second, &blocks).unwrap();
        (database, sync, first, second)
    }

    #[test]
    fn content_is_stored_once_and_changes_everywhere() {
        let (mut database, sync, first, second) = two_pages();
        let count = |sql: &str| -> i64 {
            database
                .connection
                .query_row(sql, [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(count("SELECT count(*) FROM synced_blocks"), 1);
        assert_eq!(count("SELECT count(*) FROM blocks"), 4);
        assert_eq!(text(&database, &first), "shared\nfirst");

        let mut blocks = database.blocks(second.id).unwrap();
        blocks.splice(
            1..2,
            [
                Block::paragraph("new #a").at_depth(1),
                Block::text_block(tars_core::TextKind::ToDo { checked: false }, "do").at_depth(1),
            ],
        );
        let saved = database.save_note(&second, &blocks).unwrap();
        assert_eq!(saved.synced.len(), 1);
        assert_eq!(saved.synced[0].0, sync);
        assert_eq!(saved.pages.len(), 1);
        assert_eq!(saved.pages[0].page, first.id);
        assert_eq!(saved.pages[0].preview, "new #a");
        assert_eq!(
            saved.pages[0].facts.checklist,
            tars_core::Checklist::Unfinished
        );
        assert_eq!(text(&database, &first), "new #a\ndo\nfirst");
        assert_eq!(database.pages_with("new").unwrap().len(), 2);
        database.check_search().unwrap();

        // Saving the same again changes nothing.
        let saved = database.save_note(&second, &blocks).unwrap();
        assert_eq!(saved, Saved::default());
    }

    #[test]
    fn a_page_deleted_for_good_leaves_the_copies_alone() {
        let (mut database, _, first, second) = two_pages();
        database.delete_note(first.id).unwrap();
        assert_eq!(text(&database, &second), "shared\nsecond");
        database.delete_note(second.id).unwrap();
        let left: i64 = database
            .connection
            .query_row("SELECT count(*) FROM synced_blocks", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn copies_can_be_kept_or_deleted_with_the_original() {
        let (mut database, sync, first, second) = two_pages();
        let changed = database
            .end_sync(sync, Copies::Keep, Some(first.id))
            .unwrap();
        assert_eq!(changed.len(), 1);
        let blocks = database.blocks(second.id).unwrap();
        assert_eq!(plain_text(&blocks), "shared\nsecond");
        assert!(blocks.iter().all(|block| block.synced().is_none()));

        let (mut database, sync, _, second) = two_pages();
        database.end_sync(sync, Copies::Delete, None).unwrap();
        assert_eq!(text(&database, &second), "second");
    }

    #[test]
    fn each_place_on_a_page_has_its_own_ids() {
        let mut database = Database::in_memory();
        let page = NoteSummary::new(None);
        let mut document = tars_core::Document::new(vec![Block::paragraph("a")]);
        document
            .make_synced(&[0], SyncId::new(), Selection::default())
            .unwrap();
        document.duplicate(&[0], Selection::default()).unwrap();
        database.save_note(&page, document.blocks()).unwrap();
        let blocks = database.blocks(page.id).unwrap();
        assert_eq!(plain_text(&blocks), "a\na");
        let mut ids: Vec<_> = blocks.iter().map(|block| block.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), blocks.len());
        assert_eq!(blocks[1].id, document.blocks()[1].id);
    }
}
