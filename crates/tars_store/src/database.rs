use std::{collections::HashSet, fs, path::Path, str::FromStr, time::Duration};

use jiff::Timestamp;
use rusqlite::{
    Connection, OptionalExtension as _, Row, named_params, params, types::Type as SqlType,
};
use serde::{Serialize, de::DeserializeOwned};
use tars_core::{
    Block, BlockId, Checklist, Cover, FileHash, Folder, FolderId, LinkKind, MediaKind, NoteSort,
    NoteSummary, OutgoingLink, PageFacts, PageFile, PageFileKind, PageFont, PageIcon, PageId,
    PageLink, PageLook, StoredBlock, StoredFile, SyncId, SyncRole, Tag, find_missing_page,
    is_same_title, plain_text, replace_tag,
};

use crate::{
    Files, Result, StoreError,
    data::{self, StoredDatabase},
    history, migrations,
    relocate::{BACKUPS, DATABASE},
    search::{self, SearchHit, SearchQuery},
    synced::{self, Saved},
    times::add_reminder,
    vault::{Keys, read_sealed, vault_of, write_sealed},
};

/// How long a file is kept after the last note that used it let go of it.
const DAYS_TO_KEEP_FILES: i64 = 30;
const DAY: i64 = 24 * 60 * 60 * 1000;

/// Everything the window needs before any note is opened.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LibraryData {
    pub folders: Vec<Folder>,
    pub notes: Vec<NoteSummary>,
    /// Every link, with the page that it is on.
    pub links: Vec<(PageId, OutgoingLink)>,
    /// Every file and website, with the page that it is on.
    pub files: Vec<(PageId, PageFile)>,
    /// Every place that shows synced blocks.
    pub synced: Vec<(PageId, SyncId, SyncRole)>,
    /// Every database without its rows.
    pub databases: Vec<StoredDatabase>,
    pub emoji: Vec<CustomEmoji>,
}

/// A picture that the user made into an emoji.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomEmoji {
    pub name: String,
    pub hash: FileHash,
}

/// The open database. [`crate::Store`] keeps it on its own thread.
pub struct Database {
    pub(crate) connection: Connection,
    pub(crate) keys: Keys,
}

impl Database {
    /// Opens `tars.db` in `folder`, creating or updating it as needed.
    pub fn open(folder: &Path) -> Result<Self> {
        fs::create_dir_all(folder).map_err(|source| StoreError::CreateFolder {
            path: folder.to_owned(),
            source,
        })?;
        let connection = Connection::open(folder.join(DATABASE))?;
        Self::prepare(connection, &folder.join(BACKUPS))
    }

    fn prepare(mut connection: Connection, backups: &Path) -> Result<Self> {
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        // Overwrites deleted text, which may be of a note that is locked now.
        connection.pragma_update(None, "secure_delete", true)?;
        migrations::run(&mut connection, backups)?;
        Ok(Self {
            connection,
            keys: Keys::default(),
        })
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
                     checklist, icon, cover, is_template, archived_at,
                     EXISTS (SELECT 1 FROM sealed_pages WHERE page_id = pages.id)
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
        let files: Vec<(PageId, PageFile)> = self
            .connection
            .prepare(
                "SELECT page_id, block_id, kind, title, hash, size, url
                 FROM page_files ORDER BY id",
            )?
            .query_map([], read_file)?
            .collect::<rusqlite::Result<_>>()?;
        for (page, file) in &files {
            if file.kind == PageFileKind::Media(MediaKind::Image)
                && let Ok(note) = notes.binary_search_by_key(page, |note| note.id)
                && notes[note].thumbnail.is_none()
            {
                notes[note].thumbnail.clone_from(&file.hash);
            }
        }
        let synced = self
            .connection
            .prepare(
                "SELECT synced_places.page_id, synced_id, original
                 FROM synced_places JOIN blocks ON blocks.id = block_id
                 ORDER BY synced_places.page_id, position",
            )?
            .query_map([], |row| {
                let role = if row.get(2)? {
                    SyncRole::Original
                } else {
                    SyncRole::Copy
                };
                Ok((read_id(row, 0)?, read_id(row, 1)?, role))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(LibraryData {
            folders,
            notes,
            links,
            files,
            synced,
            databases: data::read_all(&self.connection)?,
            emoji: self.custom_emoji()?,
        })
    }

    pub fn blocks(&self, page: PageId) -> Result<Vec<Block>> {
        match vault_of(&self.connection, page)? {
            Some(vault) => read_sealed(&self.connection, &self.keys, page, vault),
            None => synced::read_page(&self.connection, page),
        }
    }

    /// Saves a note's details and replaces its content, links, tags and the text
    /// that search uses. Other pages with the same synced blocks change too.
    pub fn save_note(&mut self, note: &NoteSummary, blocks: &[Block]) -> Result<Saved> {
        let transaction = self.connection.transaction()?;
        history::keep(&transaction, &self.keys, note.id, &note.title, blocks)?;
        write_note(&transaction, note)?;
        let synced = match vault_of(&transaction, note.id)? {
            Some(_) => Vec::new(),
            None => synced::write(&transaction, blocks)?,
        };
        write_content(&transaction, &self.keys, note.id, &note.title, blocks)?;
        let pages = synced::update_pages(&transaction, &self.keys, note.id, &synced)?;
        synced::remove_unused(&transaction)?;
        transaction.commit()?;
        Ok(Saved { synced, pages })
    }

    /// Adds blocks to the end of a page and returns what it now contains.
    pub fn append_blocks(&mut self, page: PageId, blocks: Vec<Block>) -> Result<PageFacts> {
        let mut all = self.blocks(page)?;
        all.extend(blocks);
        let transaction = self.connection.transaction()?;
        let title = title_of(&transaction, page)?;
        synced::write(&transaction, &all)?;
        let facts = write_content(&transaction, &self.keys, page, &title, &all)?;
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
            synced::write(&transaction, &blocks)?;
            write_content(&transaction, &self.keys, page, &title, &blocks)?;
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
            synced::write(&transaction, &blocks)?;
            write_content(&transaction, &self.keys, from, &title, &blocks)?;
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
        synced::remove_unused(&self.connection)
    }

    // Files

    /// Remembers a file that was added to the attachments folder.
    pub fn add_attachment(&mut self, file: &StoredFile) -> Result<()> {
        write_attachment(&self.connection, file)
    }

    /// Removes files that no note has used for 30 days. Returns how many. Undo
    /// can bring a file back, so call it before any note is opened.
    pub fn remove_unused_files(&mut self, files: &Files, now: Timestamp) -> Result<usize> {
        let now = now.as_millisecond();
        self.connection.execute(
            "WITH used (hash) AS (
                 SELECT hash FROM page_files WHERE hash IS NOT NULL
                 UNION SELECT hash FROM sealed_files
                 UNION SELECT hash FROM version_files
                 UNION SELECT hash FROM custom_emoji
                 UNION SELECT json_extract(icon, '$.image') FROM pages
                     WHERE json_extract(icon, '$.image') IS NOT NULL
                 UNION SELECT json_extract(cover, '$.picture.image') FROM pages
                     WHERE json_extract(cover, '$.picture.image') IS NOT NULL
                 UNION SELECT json_extract(file.value, '$.stored.hash')
                     FROM properties JOIN property_values ON property_id = properties.id,
                         json_each(property_values.value, '$.files') AS file
                     WHERE kind = 'files'
             )
             UPDATE attachments SET unused_since =
                 CASE WHEN hash IN (SELECT hash FROM used) THEN NULL
                      ELSE coalesce(unused_since, ?1) END",
            [now],
        )?;
        let old: Vec<FileHash> = self
            .connection
            .prepare("SELECT hash FROM attachments WHERE unused_since < ?1")?
            .query_map([now - DAYS_TO_KEEP_FILES * DAY], |row| read_id(row, 0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut removed = 0;
        for hash in &old {
            // The row stays if the file does, so it is tried again next time.
            match files.remove(hash) {
                Ok(()) => {
                    self.connection
                        .execute("DELETE FROM attachments WHERE hash = ?1", [hash.as_str()])?;
                    removed += 1;
                }
                Err(error) => tracing::warn!("could not remove an unused file: {error}"),
            }
        }
        Ok(removed)
    }

    // Custom emoji

    pub fn custom_emoji(&self) -> Result<Vec<CustomEmoji>> {
        Ok(self
            .connection
            .prepare("SELECT name, hash FROM custom_emoji ORDER BY name")?
            .query_map([], |row| {
                Ok(CustomEmoji {
                    name: row.get(0)?,
                    hash: read_id(row, 1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Adds an emoji, or gives one with the same name a new picture. Its file
    /// must be added first.
    pub fn save_custom_emoji(&mut self, emoji: &CustomEmoji) -> Result<()> {
        self.connection.execute(
            "INSERT INTO custom_emoji (name, hash, added_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (name) DO UPDATE SET hash = excluded.hash",
            params![
                emoji.name,
                emoji.hash.as_str(),
                Timestamp::now().as_millisecond()
            ],
        )?;
        Ok(())
    }

    /// Text that has the emoji keeps it.
    pub fn delete_custom_emoji(&mut self, name: &str) -> Result<()> {
        self.connection
            .execute("DELETE FROM custom_emoji WHERE name = ?1", [name])?;
        Ok(())
    }

    // Text inside files

    /// PDF files whose text was not read yet.
    pub fn files_without_text(&self) -> Result<Vec<FileHash>> {
        Ok(self
            .connection
            .prepare(
                "SELECT DISTINCT hash FROM page_files JOIN attachments USING (hash)
                 WHERE page_files.kind = 'pdf' AND hash NOT IN (SELECT hash FROM file_text)",
            )?
            .query_map([], |row| read_id(row, 0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_file_text(&mut self, hash: &FileHash, text: &str) -> Result<()> {
        // The file may have been removed meanwhile.
        self.connection.execute(
            "INSERT INTO file_text (hash, body)
             SELECT hash, ?2 FROM attachments WHERE hash = ?1
             ON CONFLICT DO NOTHING",
            [hash.as_str(), text],
        )?;
        Ok(())
    }

    /// Removes notes for good if they were deleted before `time`.
    pub fn purge_deleted_before(&mut self, time: Timestamp) -> Result<usize> {
        let count = self.connection.execute(
            "DELETE FROM pages WHERE deleted_at < ?1",
            [time.as_millisecond()],
        )?;
        synced::remove_unused(&self.connection)?;
        Ok(count)
    }

    pub fn save_folder(&mut self, folder: &Folder) -> Result<()> {
        write_folder(&self.connection, folder)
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

pub(crate) fn write_attachment(connection: &Connection, file: &StoredFile) -> Result<()> {
    connection
        .prepare_cached(
            "INSERT INTO attachments (hash, size, added_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (hash) DO UPDATE SET unused_since = NULL",
        )?
        .execute(params![
            file.hash.as_str(),
            i64::try_from(file.size).unwrap_or(i64::MAX),
            Timestamp::now().as_millisecond()
        ])?;
    Ok(())
}

pub(crate) fn write_folder(connection: &Connection, folder: &Folder) -> Result<()> {
    // Not INSERT OR REPLACE: that deletes the old row first, and the cascade
    // would remove every folder inside it.
    connection.execute(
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

pub(crate) fn write_note(connection: &Connection, note: &NoteSummary) -> Result<()> {
    // Not INSERT OR REPLACE: that would cascade and delete the note's blocks.
    connection
        .prepare_cached(
            "INSERT INTO pages
                 (id, folder_id, title, preview, created_at, edited_at, deleted_at, pinned,
                  font, small_text, full_width, parent_id, locked, favorite, opened_at,
                  checklist, icon, cover, is_template, archived_at)
             VALUES
                 (:id, :folder, :title,
                  -- What a locked note is about must not show anywhere.
                  iif(EXISTS (SELECT 1 FROM sealed_pages WHERE page_id = :id), '', :preview),
                  :created, :edited, :deleted, :pinned,
                  :font, :small_text, :full_width,
                  (SELECT id FROM pages WHERE id = :parent), :locked, :favorite, :opened,
                  :checklist, :icon, :cover, :is_template, :archived)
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
                 checklist = excluded.checklist,
                 icon = excluded.icon,
                 cover = excluded.cover,
                 is_template = excluded.is_template,
                 archived_at = excluded.archived_at",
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
            ":icon": note.icon.as_ref().map(serde_json::to_string).transpose()?,
            ":cover": note.cover.as_ref().map(serde_json::to_string).transpose()?,
            ":is_template": note.is_template,
            ":archived": note.archived_at.map(Timestamp::as_millisecond),
        })?;
    Ok(())
}

pub(crate) fn title_of(connection: &Connection, page: PageId) -> Result<String> {
    Ok(connection
        .prepare_cached("SELECT title FROM pages WHERE id = ?1")?
        .query_row([page.to_string()], |row| row.get(0))?)
}

/// Replaces a page's blocks and everything that is worked out from them. The
/// content of synced blocks must be saved first, with [`synced::write`].
pub(crate) fn write_content(
    connection: &Connection,
    keys: &Keys,
    page: PageId,
    title: &str,
    blocks: &[Block],
) -> Result<PageFacts> {
    if let Some(vault) = vault_of(connection, page)? {
        connection
            .prepare_cached("UPDATE page_text SET title = ?2 WHERE page_id = ?1")?
            .execute([&page.to_string(), title])?;
        return write_sealed(connection, keys, page, vault, blocks.to_vec());
    }
    let facts = PageFacts::new(blocks);
    write_reminders(connection, page, &facts)?;
    let page_id = page;
    let page = page.to_string();
    connection
        .prepare_cached("UPDATE pages SET checklist = ?2 WHERE id = ?1")?
        .execute(params![page, checklist_name(facts.checklist)])?;
    for table in ["links", "page_tags", "page_files", "blocks"] {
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
    for (position, block) in (0_i64..).zip(synced::own_blocks(blocks)) {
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
    let mut insert = connection.prepare_cached(
        "INSERT INTO page_files (page_id, block_id, kind, title, hash, size, url)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for file in &facts.files {
        insert.execute(params![
            page,
            file.block.to_string(),
            file_kind_name(file.kind),
            file.title,
            file.hash.as_ref().map(FileHash::as_str),
            i64::try_from(file.size).unwrap_or(i64::MAX),
            file.url,
        ])?;
    }
    synced::write_places(connection, page_id, blocks)?;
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

/// Replaces the reminders in the text of a page. Those of its properties are
/// saved with the cells.
pub(crate) fn write_reminders(
    connection: &Connection,
    page: PageId,
    facts: &PageFacts,
) -> Result<()> {
    let page = page.to_string();
    connection
        .prepare_cached(
            "DELETE FROM reminders WHERE page_id = ?1
                 AND source_id NOT IN (SELECT id FROM properties)",
        )?
        .execute([&page])?;
    for reminder in &facts.reminders {
        add_reminder(connection, &page, &reminder.block.to_string(), reminder.at)?;
    }
    Ok(())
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
        icon: read_picture::<PageIcon>(row, 16),
        cover: read_picture::<Cover>(row, 17),
        is_template: row.get(18)?,
        archived_at: match row.get::<_, Option<i64>>(19)? {
            Some(_) => Some(read_time(row, 19)?),
            None => None,
        },
        sealed: row.get(20)?,
        thumbnail: None,
    })
}

/// An icon or cover. One that can't be read is only decoration, so the page
/// still opens without it.
fn read_picture<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> Option<T> {
    let text: Option<String> = row.get(column).ok()?;
    serde_json::from_str(&text?)
        .inspect_err(|error| tracing::warn!("a page's icon or cover is damaged: {error}"))
        .ok()
}

fn read_file(row: &Row<'_>) -> rusqlite::Result<(PageId, PageFile)> {
    let kind: String = row.get(2)?;
    let file = PageFile {
        block: read_id(row, 1)?,
        kind: FILE_KINDS
            .into_iter()
            .find(|other| file_kind_name(*other) == kind)
            .unwrap_or(PageFileKind::Preview),
        title: row.get::<_, String>(3)?.into(),
        hash: read_optional_id(row, 4)?,
        size: u64::try_from(row.get::<_, i64>(5)?).unwrap_or_default(),
        url: row.get::<_, Option<String>>(6)?.map(Into::into),
    };
    Ok((read_id(row, 0)?, file))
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

pub(crate) fn read_block(row: &Row<'_>) -> rusqlite::Result<Block> {
    let depth: i64 = row.get(2)?;
    let stored = StoredBlock {
        kind: row.get(1)?,
        depth: usize::try_from(depth).unwrap_or_default(),
        body: row.get(3)?,
    };
    Ok(stored.into_block(read_id(row, 0)?))
}

pub(crate) fn read_id<T>(row: &Row<'_>, column: usize) -> rusqlite::Result<T>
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

pub(crate) fn read_time(row: &Row<'_>, column: usize) -> rusqlite::Result<Timestamp> {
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

pub(crate) fn checklist_name(checklist: Checklist) -> &'static str {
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

const FILE_KINDS: [PageFileKind; 7] = [
    PageFileKind::Media(MediaKind::Image),
    PageFileKind::Media(MediaKind::Video),
    PageFileKind::Media(MediaKind::Audio),
    PageFileKind::Media(MediaKind::Pdf),
    PageFileKind::Media(MediaKind::File),
    PageFileKind::Website,
    PageFileKind::Preview,
];

fn file_kind_name(kind: PageFileKind) -> &'static str {
    match kind {
        PageFileKind::Media(MediaKind::Image) => "image",
        PageFileKind::Media(MediaKind::Video) => "video",
        PageFileKind::Media(MediaKind::Audio) => "audio",
        PageFileKind::Media(MediaKind::Pdf) => "pdf",
        PageFileKind::Media(MediaKind::File) => "file",
        PageFileKind::Website => "website",
        PageFileKind::Preview => "preview",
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

    fn stored(letter: &str, name: &str) -> StoredFile {
        StoredFile {
            hash: letter.repeat(64).parse().unwrap(),
            name: name.into(),
            size: 5,
        }
    }

    #[test]
    fn files_icons_and_covers_are_kept() {
        let mut database = Database::in_memory();
        let mut note = NoteSummary::new(None);
        note.icon = Some(PageIcon::Emoji("🌱".into()));
        note.cover = Some(Cover {
            picture: tars_core::CoverPicture::Image("c".repeat(64).parse().unwrap()),
            position: 300,
        });
        let media = tars_core::Media::of(stored("a", "फोटो.png"));
        let hash = media.file.clone().unwrap().hash;
        let blocks = [
            Block::new(BlockKind::Media(Box::new(media))),
            Block::text_block(tars_core::TextKind::Caption, "A tree").at_depth(1),
        ];
        database.save_note(&note, &blocks).unwrap();
        assert_eq!(database.blocks(note.id).unwrap(), blocks);
        let library = database.library().unwrap();
        assert_eq!(library.notes[0].icon, note.icon);
        assert_eq!(library.notes[0].cover, note.cover);
        assert_eq!(library.notes[0].thumbnail, Some(hash));
        assert_eq!(library.files[0].1.title.as_ref(), "फोटो.png");
        // Names of files can be searched.
        assert_eq!(database.pages_with("फोटो").unwrap(), [note.id]);
    }

    #[test]
    fn a_file_is_removed_only_after_30_days_without_use() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::new(folder.path());
        let mut database = Database::in_memory();
        let used = files.add_bytes("a.png", b"used").unwrap();
        let icon = files.add_bytes("b.png", b"icon").unwrap();
        let cover = files.add_bytes("c.png", b"cover").unwrap();
        let unused = files.add_bytes("d.png", b"unused").unwrap();
        let emoji = files.add_bytes("e.png", b"emoji").unwrap();
        let old = files.add_bytes("f.png", b"in an old version").unwrap();
        for file in [&used, &icon, &cover, &unused, &emoji, &old] {
            database.add_attachment(file).unwrap();
        }
        let note = NoteSummary {
            icon: Some(PageIcon::Image(icon.hash.clone())),
            cover: Some(Cover {
                picture: tars_core::CoverPicture::Image(cover.hash.clone()),
                position: 0,
            }),
            ..NoteSummary::new(None)
        };
        let media = tars_core::Media::of(used.clone());
        let blocks = [Block::new(BlockKind::Media(Box::new(media)))];
        let old_blocks = [Block::media(tars_core::Media::of(old.clone()))];
        database.save_note(&note, &old_blocks).unwrap();
        database.save_note(&note, &blocks).unwrap();
        let cat = CustomEmoji {
            name: "cat".into(),
            hash: emoji.hash.clone(),
        };
        database.save_custom_emoji(&cat).unwrap();
        assert_eq!(database.library().unwrap().emoji, [cat]);

        let start = Timestamp::now();
        let day = jiff::SignedDuration::from_hours(24);
        assert_eq!(database.remove_unused_files(&files, start).unwrap(), 0);
        assert_eq!(
            database
                .remove_unused_files(&files, start + day * 29)
                .unwrap(),
            0
        );
        assert_eq!(
            database
                .remove_unused_files(&files, start + day * 31)
                .unwrap(),
            1
        );
        for file in [&used, &icon, &cover, &emoji, &old] {
            assert!(files.path(&file.hash).exists());
        }
        assert!(!files.path(&unused.hash).exists());
    }
}
