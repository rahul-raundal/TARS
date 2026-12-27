//! Notes that are encrypted with the user's password.
//!
//! The password makes one key (Argon2id), which only encrypts a second, random
//! key. That one encrypts the notes (XChaCha20-Poly1305), so a new password
//! doesn't mean encrypting them all again. Neither the password nor an open key
//! is ever written to disk.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit as _, XChaCha20Poly1305, XNonce,
    aead::{Aead as _, Payload},
};
use rusqlite::{Connection, OptionalExtension as _, params};
use tars_core::{Block, Checklist, PageFacts, PageFileKind, PageId, now, without_sync};
use zeroize::Zeroizing;

use crate::{
    Database, Result, StoreError,
    comments::{read_comments, write_comments},
    database::{checklist_name, title_of, write_content, write_reminders},
    history::{self, Snapshot},
    synced,
};

const NONCE: usize = 24;
/// The work to try one password: 64 MiB, three times over. This is more than
/// the least that RFC 9106 advises for a computer with little memory.
const MEMORY: u32 = 64 * 1024;
const ROUNDS: u32 = 3;

/// A password that notes were locked with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vault {
    pub id: i64,
    pub hint: String,
    /// How many notes are locked with it.
    pub notes: usize,
    /// Whether its notes can be read now.
    pub is_open: bool,
}

/// Why a note can't be locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CannotLock {
    #[error("databases can't be locked")]
    Database,
    #[error("rows of a database can't be locked")]
    Row,
    #[error("notes with files can't be locked")]
    Files,
    #[error("notes with synced blocks can't be locked")]
    Synced,
    #[error("notes with pages inside can't be locked")]
    Pages,
}

pub(crate) struct Key(Zeroizing<[u8; 32]>);

impl Key {
    fn new() -> Result<Self> {
        let mut key = Zeroizing::new([0; 32]);
        random(&mut *key)?;
        Ok(Self(key))
    }

    fn of_password(password: &str, salt: &[u8], memory: u32, rounds: u32) -> Result<Self> {
        let mut key = Zeroizing::new([0; 32]);
        let params = Params::new(memory, rounds, 1, Some(32)).map_err(|_| StoreError::Damaged)?;
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(password.as_bytes(), salt, &mut *key)
            .map_err(|_| StoreError::Damaged)?;
        Ok(Self(key))
    }

    /// `about` is not secret, but must be the same to open it again. So the
    /// content of one note can't be passed off as another's.
    pub(crate) fn seal(&self, about: &str, text: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0; NONCE];
        random(&mut nonce)?;
        let payload = Payload {
            msg: text,
            aad: about.as_bytes(),
        };
        let sealed = XChaCha20Poly1305::new((&*self.0).into())
            .encrypt(&XNonce::from(nonce), payload)
            .map_err(|_| StoreError::Damaged)?;
        Ok([&nonce[..], &sealed].concat())
    }

    pub(crate) fn open(&self, about: &str, data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let (nonce, sealed) = data
            .split_first_chunk::<NONCE>()
            .ok_or(StoreError::Damaged)?;
        let payload = Payload {
            msg: sealed,
            aad: about.as_bytes(),
        };
        XChaCha20Poly1305::new((&*self.0).into())
            .decrypt(&XNonce::from(*nonce), payload)
            .map(Zeroizing::new)
            .map_err(|_| StoreError::Damaged)
    }
}

fn random(bytes: &mut [u8]) -> Result<()> {
    getrandom::fill(bytes).map_err(|_| StoreError::Random)
}

/// The keys that are open now.
#[derive(Default)]
pub(crate) struct Keys(Vec<(i64, Key)>);

impl Keys {
    pub(crate) fn get(&self, vault: i64) -> Result<&Key> {
        let found = self.0.iter().find(|(id, _)| *id == vault);
        found.map(|(_, key)| key).ok_or(StoreError::Locked)
    }
}

/// The vault of a locked note, or `None` if the note is not locked.
pub(crate) fn vault_of(connection: &Connection, page: PageId) -> Result<Option<i64>> {
    Ok(connection
        .prepare_cached("SELECT vault_id FROM sealed_pages WHERE page_id = ?1")?
        .query_row([page.to_string()], |row| row.get(0))
        .optional()?)
}

pub(crate) fn read_sealed(
    connection: &Connection,
    keys: &Keys,
    page: PageId,
    vault: i64,
) -> Result<Vec<Block>> {
    let data: Vec<u8> = connection
        .prepare_cached("SELECT data FROM sealed_pages WHERE page_id = ?1")?
        .query_row([page.to_string()], |row| row.get(0))?;
    Ok(Snapshot::open(&data, keys.get(vault)?, page)?.into_blocks())
}

/// Saves the content of a locked note. Nothing else is worked out from it but
/// what the app needs while the note is locked.
pub(crate) fn write_sealed(
    connection: &Connection,
    keys: &Keys,
    page: PageId,
    vault: i64,
    blocks: Vec<Block>,
) -> Result<PageFacts> {
    let blocks = without_sync(blocks);
    let facts = PageFacts::new(&blocks);
    let data = Snapshot::new(&blocks)?.seal(keys.get(vault)?, page)?;
    let id = page.to_string();
    connection
        .prepare_cached(
            "INSERT INTO sealed_pages (page_id, vault_id, data) VALUES (?1, ?2, ?3)
             ON CONFLICT (page_id) DO UPDATE SET
                 vault_id = excluded.vault_id, data = excluded.data",
        )?
        .execute(params![id, vault, data])?;
    connection
        .prepare_cached("DELETE FROM sealed_files WHERE page_id = ?1")?
        .execute([&id])?;
    for hash in facts.files.iter().filter_map(|file| file.hash.as_ref()) {
        connection
            .prepare_cached(
                "INSERT INTO sealed_files (page_id, hash) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
            )?
            .execute([&id, hash.as_str()])?;
    }
    write_reminders(connection, page, &facts)?;
    // What a locked note is about must not show anywhere.
    Ok(PageFacts {
        reminders: facts.reminders,
        ..PageFacts::default()
    })
}

fn check_lockable(connection: &Connection, page: PageId, facts: &PageFacts) -> Result<()> {
    let id = page.to_string();
    let exists = |sql: &str| -> Result<bool> { Ok(connection.prepare_cached(sql)?.exists([&id])?) };
    let problem = if exists("SELECT 1 FROM databases WHERE page_id = ?1")? {
        CannotLock::Database
    } else if exists("SELECT 1 FROM database_rows WHERE page_id = ?1")? {
        CannotLock::Row
    } else if !facts.synced.is_empty() {
        CannotLock::Synced
    } else if exists("SELECT 1 FROM pages WHERE parent_id = ?1")? {
        CannotLock::Pages
    } else if facts
        .files
        .iter()
        .any(|file| file.hash.is_some() && matches!(file.kind, PageFileKind::Media(_)))
    {
        CannotLock::Files
    } else {
        return Ok(());
    };
    Err(problem.into())
}

impl Database {
    /// Every password that notes are locked with, the one for new notes first.
    pub fn vaults(&self) -> Result<Vec<Vault>> {
        Ok(self
            .connection
            .prepare(
                "SELECT id, hint,
                     (SELECT count(*) FROM sealed_pages WHERE vault_id = vaults.id)
                 FROM vaults ORDER BY id DESC",
            )?
            .query_map([], |row| {
                let id = row.get(0)?;
                Ok(Vault {
                    id,
                    hint: row.get(1)?,
                    notes: usize::try_from(row.get::<_, i64>(2)?).unwrap_or_default(),
                    is_open: self.keys.get(id).is_ok(),
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Sets the password for notes that are locked from now on. Notes that are
    /// locked already keep theirs.
    pub fn add_password(&mut self, password: &str, hint: &str) -> Result<()> {
        let key = Key::new()?;
        let (salt, wrapped) = wrap(&key, password, MEMORY, ROUNDS)?;
        self.connection.execute(
            "INSERT INTO vaults (hint, salt, memory, rounds, key, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![hint, salt, MEMORY, ROUNDS, wrapped, now().as_millisecond()],
        )?;
        let id = self.connection.last_insert_rowid();
        self.keys.0.push((id, key));
        // Text that was deleted by a version without `secure_delete`.
        self.connection.execute_batch("VACUUM")?;
        Ok(())
    }

    /// Opens every locked note that has this password. `false` if none has.
    pub fn unlock(&mut self, password: &str) -> Result<bool> {
        /// Its ID, then the salt, memory and rounds of the password, then its
        /// key as the password locked it.
        type StoredVault = (i64, Vec<u8>, u32, u32, Vec<u8>);
        let vaults: Vec<StoredVault> = self
            .connection
            .prepare("SELECT id, salt, memory, rounds, key FROM vaults ORDER BY id DESC")?
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut is_right = false;
        for (id, salt, memory, rounds, wrapped) in vaults {
            let with_password = Key::of_password(password, &salt, memory, rounds)?;
            let Ok(key) = with_password.open(VAULT, &wrapped) else {
                continue;
            };
            let key = <[u8; 32]>::try_from(key.as_slice()).map_err(|_| StoreError::Damaged)?;
            is_right = true;
            if self.keys.get(id).is_err() {
                self.keys.0.push((id, Key(Zeroizing::new(key))));
            }
        }
        Ok(is_right)
    }

    /// Forgets the keys, so that locked notes need the password again.
    pub fn lock_all(&mut self) {
        self.keys.0.clear();
    }

    /// Changes the password of the notes that have `old`. `false` if none has.
    pub fn change_password(&mut self, old: &str, new: &str, hint: &str) -> Result<bool> {
        let open = std::mem::take(&mut self.keys);
        let is_right = self.unlock(old);
        let result = is_right.and_then(|is_right| {
            let transaction = self.connection.transaction()?;
            for (id, key) in &self.keys.0 {
                let (salt, wrapped) = wrap(key, new, MEMORY, ROUNDS)?;
                transaction.execute(
                    "UPDATE vaults SET hint = ?2, salt = ?3, memory = ?4, rounds = ?5, key = ?6
                     WHERE id = ?1",
                    params![id, hint, salt, MEMORY, ROUNDS, wrapped],
                )?;
            }
            transaction.commit()?;
            Ok(is_right)
        });
        for (id, key) in open.0 {
            if self.keys.get(id).is_err() {
                self.keys.0.push((id, key));
            }
        }
        result
    }

    /// Encrypts a note with the newest password, which must be open.
    pub fn lock_note(&mut self, page: PageId) -> Result<()> {
        if vault_of(&self.connection, page)?.is_some() {
            return Ok(());
        }
        let blocks = self.blocks(page)?;
        check_lockable(&self.connection, page, &PageFacts::new(&blocks))?;
        let vault: i64 = self
            .connection
            .query_row(
                "SELECT id FROM vaults ORDER BY id DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(StoreError::Locked)?;
        let key = self.keys.get(vault)?;
        let transaction = self.connection.transaction()?;
        let title = title_of(&transaction, page)?;
        write_content(&transaction, &self.keys, page, &title, &[])?;
        write_sealed(&transaction, &self.keys, page, vault, blocks)?;
        transaction.execute(
            "UPDATE pages SET preview = '', checklist = ?2 WHERE id = ?1",
            [&page.to_string(), checklist_name(Checklist::None)],
        )?;
        history::reseal(
            &transaction,
            page,
            |data| key.seal(&history::about(page), data),
            Some(vault),
        )?;
        let comments = read_comments(&transaction, &self.keys, page)?;
        write_comments(&transaction, &self.keys, page, &comments)?;
        transaction.commit()?;
        self.erase_deleted()
    }

    /// Makes a locked note an ordinary one again. Its password must be open.
    pub fn unlock_note_for_good(&mut self, page: PageId) -> Result<PageFacts> {
        let Some(vault) = vault_of(&self.connection, page)? else {
            return Err(StoreError::Locked);
        };
        let blocks = self.blocks(page)?;
        let key = self.keys.get(vault)?;
        let transaction = self.connection.transaction()?;
        let comments = read_comments(&transaction, &self.keys, page)?;
        history::reseal(
            &transaction,
            page,
            |data| Ok(key.open(&history::about(page), data)?.to_vec()),
            None,
        )?;
        transaction.execute(
            "DELETE FROM sealed_pages WHERE page_id = ?1",
            [page.to_string()],
        )?;
        let title = title_of(&transaction, page)?;
        synced::write(&transaction, &blocks)?;
        let facts = write_content(&transaction, &self.keys, page, &title, &blocks)?;
        transaction.execute(
            "UPDATE pages SET preview = ?2 WHERE id = ?1",
            [page.to_string(), tars_core::preview(&blocks)],
        )?;
        write_comments(&transaction, &self.keys, page, &comments)?;
        transaction.commit()?;
        Ok(facts)
    }

    /// Rewrites what may still hold deleted text: the search index keeps it
    /// until its parts are merged, and the log until it is emptied.
    fn erase_deleted(&self) -> Result<()> {
        self.connection
            .execute("INSERT INTO search (search) VALUES ('optimize')", [])?;
        let mut statement = self.connection.prepare("PRAGMA wal_checkpoint(TRUNCATE)")?;
        statement.query_row([], |_| Ok(()))?;
        Ok(())
    }
}

const VAULT: &str = "tars vault 1";

/// Encrypts a key with a password. Returns the salt too.
fn wrap(key: &Key, password: &str, memory: u32, rounds: u32) -> Result<([u8; 16], Vec<u8>)> {
    let mut salt = [0; 16];
    random(&mut salt)?;
    let with_password = Key::of_password(password, &salt, memory, rounds)?;
    Ok((salt, with_password.seal(VAULT, &*key.0)?))
}

#[cfg(test)]
mod tests {
    use tars_core::{
        About, BlockKind, Comment, Comments, Mention, NoteSummary, RichText, Style, SyncId,
        SyncRole, Thread, plain_text,
    };

    use super::*;

    const SECRET: &str = "xylophone";

    fn comments() -> Comments {
        let mut thread = Thread::new(About::Page);
        thread.comments.push(Comment::new(SECRET));
        Comments {
            threads: vec![thread],
        }
    }

    /// A note with the secret in its text, an old version and a comment.
    fn secret_note(database: &mut Database) -> NoteSummary {
        let note = NoteSummary {
            title: "Diary".into(),
            preview: SECRET.into(),
            ..NoteSummary::new(None)
        };
        let mut line = RichText::from(SECRET);
        let tag = Mention::Tag(SECRET.parse().unwrap());
        line.append(&RichText::mention(tag, &Style::default()));
        let blocks = [Block::paragraph(line)];
        database.save_note(&note, &blocks).unwrap();
        database.keep_version(note.id).unwrap();
        database.save_comments(note.id, &comments()).unwrap();
        note
    }

    #[test]
    fn nothing_of_a_locked_note_is_left_in_the_files() {
        let folder = tempfile::tempdir().unwrap();
        let mut database = Database::open(folder.path()).unwrap();
        let note = secret_note(&mut database);
        database.add_password("open sesame", "the cave").unwrap();
        database.lock_note(note.id).unwrap();
        drop(database);
        for name in ["tars.db", "tars.db-wal"] {
            let Ok(bytes) = std::fs::read(folder.path().join(name)) else {
                continue;
            };
            for word in [SECRET, "open sesame"] {
                let mut parts = bytes.windows(word.len());
                assert!(
                    !parts.any(|part| part == word.as_bytes()),
                    "{word} in {name}"
                );
            }
        }
        let mut database = Database::open(folder.path()).unwrap();
        assert!(matches!(database.blocks(note.id), Err(StoreError::Locked)));
        assert!(!database.unlock("open").unwrap());
        assert_eq!(database.vaults().unwrap()[0].hint, "the cave");
        assert!(database.unlock("open sesame").unwrap());
        assert!(plain_text(&database.blocks(note.id).unwrap()).contains(SECRET));
    }

    #[test]
    fn a_locked_note_only_shows_its_title() {
        let mut database = Database::in_memory();
        let note = secret_note(&mut database);
        assert!(matches!(
            database.lock_note(note.id),
            Err(StoreError::Locked)
        ));
        database.add_password("a", "").unwrap();
        database.lock_note(note.id).unwrap();
        // Saving keeps it locked, even with an old preview.
        let blocks = database.blocks(note.id).unwrap();
        database.save_note(&note, &blocks).unwrap();
        assert!(database.pages_with(SECRET).unwrap().is_empty());
        assert_eq!(database.pages_with("diary").unwrap(), [note.id]);
        assert_eq!(database.excerpt(note.id, 100).unwrap(), "");
        let data = database.library().unwrap();
        assert!(data.notes[0].sealed);
        assert_eq!((&*data.notes[0].preview, data.notes[0].tags.len()), ("", 0));
        database.check_search().unwrap();
        database.lock_all();
        assert!(matches!(
            database.comments(note.id),
            Err(StoreError::Locked)
        ));
        assert!(matches!(
            database.save_note(&note, &blocks),
            Err(StoreError::Locked)
        ));
        let version = database.versions(note.id).unwrap()[0].id;
        assert!(database.version_blocks(note.id, version).is_err());
        // And everything is back afterwards.
        assert!(database.unlock("a").unwrap());
        let facts = database.unlock_note_for_good(note.id).unwrap();
        assert_eq!(facts.tags.len(), 1);
        database.lock_all();
        assert_eq!(database.blocks(note.id).unwrap(), blocks);
        assert_eq!(database.comments(note.id).unwrap().threads.len(), 1);
        let old = database.version_blocks(note.id, version).unwrap();
        assert!(plain_text(&old).contains(SECRET));
        assert_eq!(database.pages_with(SECRET).unwrap(), [note.id]);
    }

    #[test]
    fn a_new_password_opens_what_the_old_one_did() {
        let mut database = Database::in_memory();
        let note = secret_note(&mut database);
        database.add_password("old", "").unwrap();
        database.lock_note(note.id).unwrap();
        database.lock_all();
        assert!(!database.change_password("wrong", "new", "").unwrap());
        assert!(database.change_password("old", "new", "hint").unwrap());
        database.lock_all();
        assert!(!database.unlock("old").unwrap());
        assert!(database.unlock("new").unwrap());
        assert!(database.blocks(note.id).is_ok());
    }

    #[test]
    fn a_forgotten_password_does_not_stop_new_notes() {
        let mut database = Database::in_memory();
        let old = secret_note(&mut database);
        database.add_password("forgotten", "").unwrap();
        database.lock_note(old.id).unwrap();
        database.lock_all();
        database.add_password("new", "").unwrap();
        let new = secret_note(&mut database);
        database.lock_note(new.id).unwrap();
        database.lock_all();
        assert!(database.unlock("new").unwrap());
        assert!(database.blocks(new.id).is_ok());
        assert!(database.blocks(old.id).is_err());
        assert!(database.unlock("forgotten").unwrap());
        assert!(database.blocks(old.id).is_ok());
    }

    #[test]
    fn notes_that_would_leak_are_not_locked() {
        let mut database = Database::in_memory();
        database.add_password("a", "").unwrap();
        let parent = NoteSummary::new(None);
        let child = NoteSummary {
            parent: Some(parent.id),
            ..NoteSummary::new(None)
        };
        database.save_note(&parent, &[]).unwrap();
        database.save_note(&child, &[]).unwrap();
        let synced = NoteSummary::new(None);
        let mut blocks = vec![Block::paragraph("x")];
        blocks.insert(
            0,
            Block::new(BlockKind::Synced {
                sync: SyncId::new(),
                role: SyncRole::Original,
            }),
        );
        blocks[1].depth = 1;
        database.save_note(&synced, &blocks).unwrap();
        for (page, problem) in [
            (parent.id, CannotLock::Pages),
            (synced.id, CannotLock::Synced),
        ] {
            assert!(matches!(
                database.lock_note(page),
                Err(StoreError::CannotLock(found)) if found == problem
            ));
        }
        assert!(database.blocks(synced.id).is_ok());
    }

    #[test]
    fn content_cannot_be_moved_to_another_note() {
        let key = Key::new().unwrap();
        let sealed = key.seal("a", b"text").unwrap();
        assert_eq!(&**key.open("a", &sealed).unwrap(), b"text");
        assert!(key.open("b", &sealed).is_err());
        assert!(Key::new().unwrap().open("a", &sealed).is_err());
        assert!(key.open("a", &sealed[..10]).is_err());
    }
}
