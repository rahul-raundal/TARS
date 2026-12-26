use std::{collections::HashSet, fs, path::Path, str::FromStr, time::Duration};

use jiff::Timestamp;
use rusqlite::{
    Connection, OptionalExtension as _, Row, named_params, params, types::Type as SqlType,
};
use serde::{Serialize, de::DeserializeOwned};
use tars_core::{
    Block, BlockId, Checklist, Folder, FolderId, LinkKind, NoteSort, NoteSummary, OutgoingLink,
    PageFacts, PageFont, PageId, PageLink, PageLook, StoredBlock, Tag, find_missing_page,
    is_same_title, plain_text, replace_tag,
};

use crate::{
    Result, StoreError, migrations,
    search::{self, SearchHit, SearchQuery},
};

/// Everything the window needs before any note is opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryData {
    pub folders: Vec<Folder>,
    pub notes: Vec<NoteSummary>,
    /// Every link, with the page that it is on.
    pub links: Vec<(PageId, OutgoingLink)>,
}

/// The open database. [`crate::Store`] keeps it on its own thread.
pub struct Database {
    connection: Connection,
}

impl Database {
    /// Opens `tars.db` in `folder`, creating or updating it as needed.
    pub fn open(folder: &Path) -> Result<Self> {
        fs::create_dir_all(folder).map_err(|source| StoreError::CreateFolder {
            path: folder.to_owned(),
            source,
        })?;
        let connection = Connection::open(folder.join("tars.db"))?;
        Self::prepare(connection, &folder.join("backups"))
    }

    fn prepare(mut connection: Connection, backups: &Path) -> Result<Self> {
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        migrations::run(&mut connection, backups)?;
        Ok(Self { connection })
    }

    pub fn library(&self) -> Result<LibraryData> {
        let folders = self
            .connection
            .prepare(
                "SELECT id, parent_id, name, position, sort, rules FROM folders ORDER BY position",
            )?
            .query_map([], read_folder)?
            .collect::<rusqlite::Result<_>>()?;
        let mut notes: Vec<NoteSummary> = self
            .connection
            .prepare(
                "SELECT id, folder_id, title, preview, created_at, edited_at, deleted_at, pinned,
                     font, small_text, full_width, parent_id, locked, favorite, opened_at,
                     checklist
                 FROM pages ORDER BY id",
            )?
            .query_map([], read_note)?
            .collect::<rusqlite::Result<_>>()?;
        let tags: Vec<(PageId, String)> = self
            .connection
            .prepare("SELECT page_id, tag FROM page_tags ORDER BY page_id, tag")?
            .query_map([], |row| Ok((read_id(row, 0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (page, tag) in tags {
            let note = notes.binary_search_by_key(&page, |note| note.id);
            if let (Ok(note), Ok(tag)) = (note, tag.parse()) {
                notes[note].tags.push(tag);
            }
        }
        let links = self
            .connection
            .prepare(
                "SELECT from_page_id, from_block_id, to_page_id, to_block_id, title, kind
                 FROM links ORDER BY id",
            )?
            .query_map([], read_link)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(LibraryData {
            folders,
            notes,
            links,
        })
    }

    pub fn blocks(&self, page: PageId) -> Result<Vec<Block>> {
        let blocks = self
            .connection
            .prepare_cached(
                "SELECT id, kind, depth, body FROM blocks WHERE page_id = ?1 ORDER BY position",
            )?
            .query_map([page.to_string()], read_block)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(blocks)
    }

    /// Saves a note's details and replaces its content, links, tags and the text
    /// that search uses.
    pub fn save_note(&mut self, note: &NoteSummary, blocks: &[Block]) -> Result<()> {
        let transaction = self.connection.transaction()?;
        write_note(&transaction, note)?;
        write_content(&transaction, note.id, &note.title, blocks)?;
        transaction.commit()?;
        Ok(())
    }

    /// Adds blocks to the end of a page and returns what it now contains.
    pub fn append_blocks(&mut self, page: PageId, blocks: Vec<Block>) -> Result<PageFacts> {
        let mut all = self.blocks(page)?;
        all.extend(blocks);
        let transaction = self.connection.transaction()?;
        let title = title_of(&transaction, page)?;
        let facts = write_content(&transaction, page, &title, &all)?;
        transaction.commit()?;
        Ok(facts)
    }

    /// Renames a tag on every page, or turns it into plain text if `to` is
    /// `None`. Either every page changes or none does.
    pub fn replace_tag(&mut self, from: &Tag, to: Option<&Tag>) -> Result<()> {
        let pages: Vec<PageId> = self
            .connection
            .prepare("SELECT page_id FROM page_tags WHERE tag = ?1")?
            .query_map([from.as_str()], |row| read_id(row, 0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut changes = Vec::new();
        for page in pages {
            let mut blocks = self.blocks(page)?;
            if replace_tag(&mut blocks, from, to) {
                changes.push((page, blocks));
            }
        }
        let transaction = self.connection.transaction()?;
        for (page, blocks) in changes {
            let title = title_of(&transaction, page)?;
            write_content(&transaction, page, &title, &blocks)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Finds pages by their text. Pages that don't pass `fits` are left out.
    pub fn search(
        &self,
        query: &SearchQuery,
        fits: impl Fn(PageId) -> bool,
    ) -> Result<Vec<SearchHit>> {
        search::search(&self.connection, query, fits)
    }

    /// Every page with some words, in no order.
    pub fn pages_with(&self, text: &str) -> Result<Vec<PageId>> {
        search::matching_pages(&self.connection, text)
    }

    /// Points every link that names a page which didn't exist at that page.
    /// Either every link changes or none does.
    pub fn find_missing_page(&mut self, title: &str, page: PageId) -> Result<()> {
        let links: Vec<(PageId, String)> = self
            .connection
            .prepare(
                "SELECT DISTINCT from_page_id, title FROM links
                 WHERE to_page_id IS NULL AND kind = 'mention'",
            )?
            .query_map([], |row| Ok((read_id(row, 0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut pages: Vec<_> = links
            .into_iter()
            .filter(|(_, typed)| is_same_title(typed, title))
            .map(|(from, _)| from)
            .collect();
        pages.sort_unstable();
        pages.dedup();
        let existing: HashSet<PageId> = self
            .connection
            .prepare("SELECT id FROM pages")?
            .query_map([], |row| read_id(row, 0))?
            .collect::<rusqlite::Result<_>>()?;
        let is_gone = |page| !existing.contains(&page);
        let mut changes = Vec::new();
        for from in pages {
            let mut blocks = self.blocks(from)?;
            if find_missing_page(&mut blocks, title, page, is_gone) {
                changes.push((from, blocks));
            }
        }
        let transaction = self.connection.transaction()?;
        for (from, blocks) in changes {
            let title = title_of(&transaction, from)?;
            write_content(&transaction, from, &title, &blocks)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// The start of a page's text, as people read it.
    pub fn excerpt(&self, page: PageId, characters: usize) -> Result<String> {
        let characters = i64::try_from(characters).unwrap_or(i64::MAX);
        let text = self
            .connection
            .prepare_cached("SELECT substr(body, 1, ?2) FROM page_text WHERE page_id = ?1")?
            .query_row(params![page.to_string(), characters], |row| row.get(0))
            .optional()?;
        Ok(text.unwrap_or_default())
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        let connection = Connection::open_in_memory().unwrap();
        Self::prepare(connection, Path::new("unused")).unwrap()
    }

    /// Compares the search index with the text it was made from.
    #[cfg(test)]
    pub(crate) fn check_search(&self) -> Result<()> {
        self.connection.execute(
            "INSERT INTO search (search, rank) VALUES ('integrity-check', 1)",
            [],
        )?;
        Ok(())
    }

    /// Saves a note's details and leaves its content alone.
    pub fn save_note_details(&mut self, note: &NoteSummary) -> Result<()> {
        write_note(&self.connection, note)
    }

    /// Saves the details of several notes. Either all are saved or none.
    pub fn save_details_of(&mut self, notes: &[NoteSummary]) -> Result<()> {
        let transaction = self.connection.transaction()?;
        for note in notes {
            write_note(&transaction, note)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Removes a note for good.
    pub fn delete_note(&mut self, page: PageId) -> Result<()> {
        self.connection
            .execute("DELETE FROM pages WHERE id = ?1", [page.to_string()])?;
        Ok(())
    }

    /// Removes notes for good if they were deleted before `time`.
    pub fn purge_deleted_before(&mut self, time: Timestamp) -> Result<usize> {
        Ok(self.connection.execute(
            "DELETE FROM pages WHERE deleted_at < ?1",
            [time.as_millisecond()],
        )?)
    }

    pub fn save_folder(&mut self, folder: &Folder) -> Result<()> {
        // Not INSERT OR REPLACE: that deletes the old row first, and the cascade
        // would remove every folder inside it.
        self.connection.execute(
            "INSERT INTO folders (id, parent_id, name, position, sort, rules)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET
                 parent_id = excluded.parent_id,
                 name = excluded.name,
                 position = excluded.position,
                 sort = excluded.sort,
                 rules = excluded.rules",
            params![
                folder.id.to_string(),
                folder.parent.map(|id| id.to_string()),
                folder.name,
                folder.position,
                folder.sort.map(sort_name),
                folder
                    .rules
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?,
            ],
        )?;
        Ok(())
    }

    /// Removes a folder and the folders inside it. Their notes, and the pages in
    /// those, go to Recently Deleted.
    pub fn delete_folder(&mut self, folder: FolderId, deleted_at: Timestamp) -> Result<()> {
        let folder = folder.to_string();
        let transaction = self.connection.transaction()?;
        transaction.execute(
            "WITH RECURSIVE inside (id) AS (
                 SELECT ?1
                 UNION
                 SELECT folders.id FROM folders JOIN inside ON folders.parent_id = inside.id
             ),
             gone (id) AS (
                 SELECT id FROM pages WHERE folder_id IN (SELECT id FROM inside)
                 UNION
                 SELECT pages.id FROM pages JOIN gone ON pages.parent_id = gone.id
             )
             UPDATE pages SET deleted_at = coalesce(deleted_at, ?2), folder_id = NULL
             WHERE id IN (SELECT id FROM gone)",
            params![folder, deleted_at.as_millisecond()],
        )?;
        transaction.execute("DELETE FROM folders WHERE id = ?1", [&folder])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let value: Option<String> = self
            .connection
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(value
            .map(|value| serde_json::from_str(&value))
            .transpose()?)
    }

    pub fn save_setting<T: Serialize>(&mut self, key: &str, value: &T) -> Result<()> {
        self.connection.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }
}

fn write_note(connection: &Connection, note: &NoteSummary) -> Result<()> {
    // Not INSERT OR REPLACE: that would cascade and delete the note's blocks.
    connection
        .prepare_cached(
            "INSERT INTO pages
                 (id, folder_id, title, preview, created_at, edited_at, deleted_at, pinned,
                  font, small_text, full_width, parent_id, locked, favorite, opened_at,
                  checklist)
             VALUES
                 (:id, :folder, :title, :preview, :created, :edited, :deleted, :pinned,
                  :font, :small_text, :full_width,
                  (SELECT id FROM pages WHERE id = :parent), :locked, :favorite, :opened,
                  :checklist)
             ON CONFLICT (id) DO UPDATE SET
                 folder_id = excluded.folder_id,
                 title = excluded.title,
                 preview = excluded.preview,
                 created_at = excluded.created_at,
                 edited_at = excluded.edited_at,
                 deleted_at = excluded.deleted_at,
                 pinned = excluded.pinned,
                 font = excluded.font,
                 small_text = excluded.small_text,
                 full_width = excluded.full_width,
                 parent_id = excluded.parent_id,
                 locked = excluded.locked,
                 favorite = excluded.favorite,
                 opened_at = excluded.opened_at,
                 checklist = excluded.checklist",
        )?
        .execute(named_params! {
            ":id": note.id.to_string(),
            ":folder": note.folder.map(|id| id.to_string()),
            ":title": note.title,
            ":preview": note.preview,
            ":created": note.created_at.as_millisecond(),
            ":edited": note.edited_at.as_millisecond(),
            ":deleted": note.deleted_at.map(Timestamp::as_millisecond),
            ":pinned": note.pinned,
            ":font": font_name(note.look.font),
            ":small_text": note.look.small_text,
            ":full_width": note.look.full_width,
            ":parent": note.parent.map(|id| id.to_string()),
            ":locked": note.locked,
            ":favorite": note.favorite,
            ":opened": note.opened_at.map(Timestamp::as_millisecond),
            ":checklist": checklist_name(note.checklist),
        })?;
    Ok(())
}

fn title_of(connection: &Connection, page: PageId) -> Result<String> {
    Ok(connection
        .prepare_cached("SELECT title FROM pages WHERE id = ?1")?
        .query_row([page.to_string()], |row| row.get(0))?)
}

/// Replaces a page's blocks and everything that is worked out from them.
fn write_content(
    connection: &Connection,
    page: PageId,
    title: &str,
    blocks: &[Block],
) -> Result<PageFacts> {
    let facts = PageFacts::new(blocks);
    let page = page.to_string();
    connection
        .prepare_cached("UPDATE pages SET checklist = ?2 WHERE id = ?1")?
        .execute(params![page, checklist_name(facts.checklist)])?;
    for table in ["links", "page_tags", "blocks"] {
        let column = if table == "links" {
            "from_page_id"
        } else {
            "page_id"
        };
        connection
            .prepare_cached(&format!("DELETE FROM {table} WHERE {column} = ?1"))?
            .execute([&page])?;
    }
    let mut insert = connection.prepare_cached(
        "INSERT INTO blocks (id, page_id, position, kind, depth, body)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (position, block) in (0_i64..).zip(blocks) {
        let id = block.id.to_string();
        let StoredBlock { kind, depth, body } = StoredBlock::new(block)?;
        // Pages are never nested deeply enough for this to matter.
        let depth = i64::try_from(depth).unwrap_or(i64::MAX);
        insert.execute(params![id, page, position, kind, depth, body])?;
    }
    let mut insert = connection.prepare_cached(
        // The page may have been deleted for good since the link was made.
        "INSERT INTO links (from_page_id, from_block_id, to_page_id, to_block_id, title, kind)
         VALUES (?1, ?2, (SELECT id FROM pages WHERE id = ?3), ?4, ?5, ?6)",
    )?;
    for link in &facts.links {
        insert.execute(params![
            page,
            link.block.to_string(),
            link.to.map(|to| to.page.to_string()),
            link.to
                .and_then(|to| to.block)
                .map(|block| block.to_string()),
            link.title,
            link_kind_name(link.kind),
        ])?;
    }
    let mut insert =
        connection.prepare_cached("INSERT INTO page_tags (page_id, tag) VALUES (?1, ?2)")?;
    for tag in &facts.tags {
        insert.execute([&page, tag.as_str()])?;
    }
    // Not changed if the text is the same, which saves updating the index.
    connection
        .prepare_cached(
            "INSERT INTO page_text (page_id, title, body) VALUES (?1, ?2, ?3)
             ON CONFLICT (page_id) DO UPDATE SET title = excluded.title, body = excluded.body
             WHERE title <> excluded.title OR body <> excluded.body",
        )?
        .execute(params![page, title, plain_text(blocks)])?;
    Ok(facts)
}

fn read_note(row: &Row<'_>) -> rusqlite::Result<NoteSummary> {
    Ok(NoteSummary {
        id: read_id(row, 0)?,
        folder: read_optional_id(row, 1)?,
        title: row.get(2)?,
        preview: row.get(3)?,
        created_at: read_time(row, 4)?,
        edited_at: read_time(row, 5)?,
        deleted_at: match row.get::<_, Option<i64>>(6)? {
            Some(_) => Some(read_time(row, 6)?),
            None => None,
        },
        pinned: row.get(7)?,
        look: PageLook {
            font: {
                let name: String = row.get(8)?;
                PageFont::ALL
                    .into_iter()
                    .find(|font| font_name(*font) == name)
                    .unwrap_or_default()
            },
            small_text: row.get(9)?,
            full_width: row.get(10)?,
        },
        parent: read_optional_id(row, 11)?,
        locked: row.get(12)?,
        favorite: row.get(13)?,
        opened_at: match row.get::<_, Option<i64>>(14)? {
            Some(_) => Some(read_time(row, 14)?),
            None => None,
        },
        checklist: {
            let name: String = row.get(15)?;
            Checklist::ALL
                .into_iter()
                .find(|checklist| checklist_name(*checklist) == name)
                .unwrap_or_default()
        },
        tags: Vec::new(),
    })
}

fn read_link(row: &Row<'_>) -> rusqlite::Result<(PageId, OutgoingLink)> {
    let page: Option<PageId> = read_optional_id(row, 2)?;
    let block: Option<BlockId> = read_optional_id(row, 3)?;
    let kind: String = row.get(5)?;
    let link = OutgoingLink {
        block: read_id(row, 1)?,
        to: page.map(|page| PageLink { page, block }),
        title: row.get::<_, String>(4)?.into(),
        kind: LinkKind::ALL
            .into_iter()
            .find(|other| link_kind_name(*other) == kind)
            .unwrap_or(LinkKind::Mention),
    };
    Ok((read_id(row, 0)?, link))
}

fn read_folder(row: &Row<'_>) -> rusqlite::Result<Folder> {
    let sort: Option<String> = row.get(4)?;
    Ok(Folder {
        id: read_id(row, 0)?,
        parent: read_optional_id(row, 1)?,
        name: row.get(2)?,
        position: row.get(3)?,
        sort: sort.and_then(|name| {
            NoteSort::ALL
                .into_iter()
                .find(|sort| sort_name(*sort) == name)
        }),
        rules: row
            .get::<_, Option<String>>(5)?
            .map(|rules| {
                serde_json::from_str(&rules).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(5, SqlType::Text, Box::new(error))
                })
            })
            .transpose()?,
    })
}

fn read_block(row: &Row<'_>) -> rusqlite::Result<Block> {
    let depth: i64 = row.get(2)?;
    let stored = StoredBlock {
        kind: row.get(1)?,
        depth: usize::try_from(depth).unwrap_or_default(),
        body: row.get(3)?,
    };
    Ok(stored.into_block(read_id(row, 0)?))
}

fn read_id<T>(row: &Row<'_>, column: usize) -> rusqlite::Result<T>
where
    T: FromStr<Err: std::error::Error + Send + Sync + 'static>,
{
    parse_id(&row.get::<_, String>(column)?, column)
}

fn read_optional_id<T>(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<T>>
where
    T: FromStr<Err: std::error::Error + Send + Sync + 'static>,
{
    row.get::<_, Option<String>>(column)?
        .map(|text| parse_id(&text, column))
        .transpose()
}

fn parse_id<T>(text: &str, column: usize) -> rusqlite::Result<T>
where
    T: FromStr<Err: std::error::Error + Send + Sync + 'static>,
{
    text.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, SqlType::Text, Box::new(error))
    })
}

fn read_time(row: &Row<'_>, column: usize) -> rusqlite::Result<Timestamp> {
    Timestamp::from_millisecond(row.get(column)?).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, SqlType::Integer, Box::new(error))
    })
}

fn sort_name(sort: NoteSort) -> &'static str {
    match sort {
        NoteSort::Edited => "edited",
        NoteSort::Created => "created",
        NoteSort::Title => "title",
    }
}

fn checklist_name(checklist: Checklist) -> &'static str {
    match checklist {
        Checklist::None => "none",
        Checklist::Unfinished => "unfinished",
        Checklist::Finished => "finished",
    }
}

fn link_kind_name(kind: LinkKind) -> &'static str {
    match kind {
        LinkKind::Mention => "mention",
        LinkKind::Text => "text",
        LinkKind::Block => "block",
        LinkKind::SubPage => "sub_page",
    }
}

fn font_name(font: PageFont) -> &'static str {
    match font {
        PageFont::Default => "default",
        PageFont::Serif => "serif",
        PageFont::Mono => "mono",
    }
}

#[cfg(test)]
mod tests {
    use tars_core::{
        BlockKind, Color, Mark, Matching, Mention, PageRole, RichText, SmartRule, SmartRules,
        Style, TextKind, Tint, now,
    };

    use super::*;

    fn database() -> Database {
        Database::in_memory()
    }

    fn page_mention(note: &NoteSummary) -> Block {
        let mention = Mention::Page {
            link: PageLink::page(note.id),
            title: note.title.as_str().into(),
        };
        Block::paragraph(RichText::mention(mention, &Style::default()))
    }

    fn tagged(name: &str) -> Block {
        let mention = Mention::Tag(name.parse().unwrap());
        Block::paragraph(RichText::mention(mention, &Style::default()))
    }

    #[test]
    fn links_survive_deleting_and_restoring_a_page() {
        let mut database = database();
        let mut target = NoteSummary::new(None);
        target.title = "Target".into();
        let from = NoteSummary::new(None);
        database.save_note(&target, &[]).unwrap();
        database.save_note(&from, &[page_mention(&target)]).unwrap();
        let to = |database: &Database| database.library().unwrap().links[0].1.to;

        target.deleted_at = Some(now());
        target.title = "Renamed".into();
        database.save_note_details(&target).unwrap();
        target.deleted_at = None;
        database.save_note_details(&target).unwrap();
        assert_eq!(to(&database), Some(PageLink::page(target.id)));

        // Gone for good: the link keeps its title and has no target.
        database.delete_note(target.id).unwrap();
        assert_eq!(to(&database), None);
        database.save_note(&from, &[page_mention(&target)]).unwrap();
        let links = database.library().unwrap().links;
        assert_eq!((links.len(), &*links[0].1.title), (1, "Renamed"));
    }

    #[test]
    fn page_details_survive_closing_the_database() {
        let mut database = database();
        let parent = NoteSummary::new(None);
        let mut note = NoteSummary::new(None);
        note.parent = Some(parent.id);
        note.locked = true;
        note.favorite = Some(3);
        note.opened_at = Some(now());
        note.tags = vec!["a".parse().unwrap()];
        note.checklist = Checklist::Unfinished;
        let to_do = Block::text_block(TextKind::ToDo { checked: false }, "x");
        let inside = Block::page(note.id, "", PageRole::SubPage);
        database.save_note(&parent, &[inside]).unwrap();
        database.save_note(&note, &[tagged("a"), to_do]).unwrap();
        let mut smart = folder("smart", None);
        smart.rules = Some(SmartRules {
            matching: Matching::Any,
            rules: vec![SmartRule::Untagged],
        });
        database.save_folder(&smart).unwrap();
        let library = database.library().unwrap();
        assert_eq!(library.notes, [parent, note]);
        assert_eq!(library.folders, [smart]);
    }

    #[test]
    fn a_tag_is_renamed_and_removed_on_every_page() {
        let mut database = database();
        let notes = [NoteSummary::new(None), NoteSummary::new(None)];
        for note in &notes {
            database.save_note(note, &[tagged("old")]).unwrap();
        }
        let tag = |name: &str| name.parse::<Tag>().unwrap();
        let tags = |database: &Database| -> Vec<Vec<Tag>> {
            let notes = database.library().unwrap().notes;
            notes.into_iter().map(|note| note.tags).collect()
        };
        database
            .replace_tag(&tag("old"), Some(&tag("new")))
            .unwrap();
        assert_eq!(tags(&database), [[tag("new")], [tag("new")]]);
        database.replace_tag(&tag("new"), None).unwrap();
        assert_eq!(tags(&database), [[], []] as [[Tag; 0]; 2]);
        let text = database.blocks(notes[0].id).unwrap();
        assert_eq!(text[0].text().unwrap().as_str(), "new");
        database.check_search().unwrap();
    }

    #[test]
    fn links_find_a_page_that_was_made_after_them() {
        let mut database = database();
        let no_page = |title: &str| {
            let mention = Mention::NoPage {
                title: title.into(),
            };
            Block::paragraph(RichText::mention(mention, &Style::default()))
        };
        let from = NoteSummary::new(None);
        database
            .save_note(&from, &[no_page("later"), no_page("Other")])
            .unwrap();
        let mut later = NoteSummary::new(None);
        later.title = "Later".into();
        database.save_note(&later, &[]).unwrap();
        database.find_missing_page("Later", later.id).unwrap();
        let links = database.library().unwrap().links;
        let to: Vec<_> = links.iter().map(|(_, link)| link.to).collect();
        assert_eq!(to, [Some(PageLink::page(later.id)), None]);
        assert_eq!(database.pages_with("later").unwrap().len(), 2);

        // The same goes for links to a page that was deleted for good.
        database.delete_note(later.id).unwrap();
        let again = NoteSummary {
            title: "later".into(),
            ..NoteSummary::new(None)
        };
        database.save_note(&again, &[]).unwrap();
        database.find_missing_page("later", again.id).unwrap();
        let links = database.library().unwrap().links;
        assert_eq!(links[0].1.to, Some(PageLink::page(again.id)));
    }

    #[test]
    fn blocks_moved_to_a_page_go_to_its_end() {
        let mut database = database();
        let note = NoteSummary::new(None);
        database
            .save_note(&note, &[Block::paragraph("one")])
            .unwrap();
        let facts = database.append_blocks(note.id, vec![tagged("x")]).unwrap();
        assert_eq!(facts.tags.len(), 1);
        assert_eq!(database.blocks(note.id).unwrap().len(), 2);
        assert_eq!(database.excerpt(note.id, 5).unwrap(), "one\n#");
    }

    fn folder(name: &str, parent: Option<FolderId>) -> Folder {
        Folder {
            id: FolderId::new(),
            parent,
            name: name.into(),
            position: 0,
            sort: Some(NoteSort::Title),
            rules: None,
        }
    }

    #[test]
    fn notes_survive_closing_the_database() {
        let directory = tempfile::tempdir().unwrap();
        let mut note = NoteSummary::new(None);
        note.title = "नमस्ते 🙂".into();
        note.pinned = true;
        note.checklist = Checklist::Finished;
        note.look = PageLook {
            font: PageFont::Serif,
            small_text: true,
            full_width: true,
        };
        let mut item = Block::text_block(TextKind::ToDo { checked: true }, "two").at_depth(1);
        item.tint = Some(Tint::Background(Color::Green));
        let blocks = vec![Block::paragraph("one"), item, Block::divider()];

        let mut database = Database::open(directory.path()).unwrap();
        database.save_note(&note, &blocks).unwrap();
        drop(database);

        let database = Database::open(directory.path()).unwrap();
        assert_eq!(database.library().unwrap().notes, [note.clone()]);
        assert_eq!(database.blocks(note.id).unwrap(), blocks);
    }

    #[test]
    fn saving_details_keeps_the_content() {
        let mut database = database();
        let mut note = NoteSummary::new(None);
        let blocks = vec![Block::paragraph("keep me")];
        database.save_note(&note, &blocks).unwrap();
        note.pinned = true;
        database.save_note_details(&note).unwrap();
        assert_eq!(database.blocks(note.id).unwrap(), blocks);
    }

    #[test]
    fn formatting_survives_saving() {
        let mut database = database();
        let note = NoteSummary::new(None);
        let mut style = Style::default();
        style.marks.set(Mark::Bold, true);
        style.marks.set(Mark::Code, true);
        let mut text = RichText::from("see ");
        text.push("नमस्ते", &style);
        style.link = Some("https://example.com".into());
        text.push("🙂", &style);
        let blocks = vec![Block::paragraph(text)];
        database.save_note(&note, &blocks).unwrap();
        assert_eq!(database.blocks(note.id).unwrap(), blocks);
    }

    #[test]
    fn unknown_blocks_are_kept_unchanged() {
        let mut database = database();
        let note = NoteSummary::new(None);
        let blocks = vec![Block {
            kind: BlockKind::Unknown {
                kind: "hologram".into(),
                body: r#"{"v":9,"x":[1,2]}"#.into(),
            },
            ..Block::divider().at_depth(2)
        }];
        database.save_note(&note, &blocks).unwrap();
        assert_eq!(database.blocks(note.id).unwrap(), blocks);
    }

    #[test]
    fn deleting_a_folder_moves_nested_notes_to_recently_deleted() {
        let mut database = database();
        let outer = folder("outer", None);
        let inner = folder("inner", Some(outer.id));
        let note = NoteSummary::new(Some(inner.id));
        let other = NoteSummary::new(None);
        let mut sub_page = NoteSummary::new(None);
        sub_page.parent = Some(note.id);
        database.save_folder(&outer).unwrap();
        database.save_folder(&inner).unwrap();
        database
            .save_note(&note, &[Block::paragraph("text")])
            .unwrap();
        database.save_note(&other, &[]).unwrap();
        database.save_note(&sub_page, &[]).unwrap();

        let time = now();
        database.delete_folder(outer.id, time).unwrap();

        let library = database.library().unwrap();
        assert!(library.folders.is_empty());
        let find = |id| library.notes.iter().find(|note| note.id == id).unwrap();
        assert_eq!(find(note.id).deleted_at, Some(time));
        assert_eq!(find(sub_page.id).deleted_at, Some(time));
        assert_eq!(find(other.id).deleted_at, None);
        assert_eq!(database.blocks(note.id).unwrap().len(), 1);
    }

    #[test]
    fn renaming_a_folder_keeps_the_folders_inside_it() {
        let mut database = database();
        let mut outer = folder("outer", None);
        let inner = folder("inner", Some(outer.id));
        database.save_folder(&outer).unwrap();
        database.save_folder(&inner).unwrap();
        outer.name = "renamed".into();
        database.save_folder(&outer).unwrap();
        assert_eq!(database.library().unwrap().folders.len(), 2);
    }

    #[test]
    fn purging_removes_only_old_deleted_notes() {
        let mut database = database();
        let mut old = NoteSummary::new(None);
        old.deleted_at = Some(Timestamp::from_second(1_000).unwrap());
        let mut recent = NoteSummary::new(None);
        recent.deleted_at = Some(Timestamp::from_second(3_000).unwrap());
        let kept = NoteSummary::new(None);
        for note in [&old, &recent, &kept] {
            database.save_note(note, &[]).unwrap();
        }
        let limit = Timestamp::from_second(2_000).unwrap();
        assert_eq!(database.purge_deleted_before(limit).unwrap(), 1);
        assert_eq!(database.library().unwrap().notes.len(), 2);
    }

    #[test]
    fn settings_are_replaced() {
        let mut database = database();
        assert_eq!(database.setting::<u32>("size").unwrap(), None);
        database.save_setting("size", &14).unwrap();
        database.save_setting("size", &16).unwrap();
        assert_eq!(database.setting::<u32>("size").unwrap(), Some(16));
    }
}
