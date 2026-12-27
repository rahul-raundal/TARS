-- Set while the page is archived. It is then in no list or search, but links
-- to it still work.
ALTER TABLE pages ADD COLUMN archived_at INTEGER;

-- One row for each password that notes were locked with. The key that reads the
-- notes is random, and is itself encrypted with the password. The password is
-- stored nowhere, so a forgotten one can't be recovered.
CREATE TABLE vaults (
    id INTEGER PRIMARY KEY,
    hint TEXT NOT NULL,
    salt BLOB NOT NULL,
    -- How much work it is to try a password, in KiB and rounds.
    memory INTEGER NOT NULL CHECK (memory > 0),
    rounds INTEGER NOT NULL CHECK (rounds > 0),
    key BLOB NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

-- The content of locked notes. A page with a row here has none in `blocks`, or
-- in anything that is worked out from them.
CREATE TABLE sealed_pages (
    page_id TEXT PRIMARY KEY NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    vault_id INTEGER NOT NULL REFERENCES vaults (id) ON DELETE RESTRICT,
    data BLOB NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX sealed_pages_vault_id_index ON sealed_pages (vault_id);

-- Files of locked notes and of old versions, so that they are not cleaned up.
CREATE TABLE sealed_files (
    page_id TEXT NOT NULL REFERENCES sealed_pages (page_id) ON DELETE CASCADE,
    hash TEXT NOT NULL,
    PRIMARY KEY (page_id, hash)
) STRICT, WITHOUT ROWID;

-- What pages said before they were changed.
CREATE TABLE page_versions (
    id INTEGER PRIMARY KEY,
    page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    -- When the page got this content, and when it was put here.
    edited_at INTEGER NOT NULL,
    taken_at INTEGER NOT NULL,
    title TEXT NOT NULL,
    -- Set if `data` is encrypted. Otherwise it is JSON.
    vault_id INTEGER REFERENCES vaults (id) ON DELETE RESTRICT,
    data BLOB NOT NULL
) STRICT;

CREATE INDEX page_versions_page_id_taken_at_index ON page_versions (page_id, taken_at);
CREATE INDEX page_versions_vault_id_index ON page_versions (vault_id) WHERE vault_id IS NOT NULL;

CREATE TABLE version_files (
    version_id INTEGER NOT NULL REFERENCES page_versions (id) ON DELETE CASCADE,
    hash TEXT NOT NULL,
    PRIMARY KEY (version_id, hash)
) STRICT, WITHOUT ROWID;

-- All comments of a page, which are always read together.
CREATE TABLE page_comments (
    page_id TEXT PRIMARY KEY NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    vault_id INTEGER REFERENCES vaults (id) ON DELETE RESTRICT,
    data BLOB NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX page_comments_vault_id_index ON page_comments (vault_id) WHERE vault_id IS NOT NULL;

-- When to remind the user of something. A copy of what is in the blocks and
-- cells, rewritten with them. The time is as clocks show it, without a time
-- zone: 9 in the morning stays that after a journey.
CREATE TABLE reminders (
    page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    -- The block or the property.
    source_id TEXT NOT NULL,
    at TEXT NOT NULL,
    PRIMARY KEY (page_id, source_id, at)
) STRICT, WITHOUT ROWID;

-- When repeating templates and scheduled automations last ran.
CREATE TABLE schedule_runs (
    database_id TEXT NOT NULL REFERENCES databases (page_id) ON DELETE CASCADE,
    schedule_id TEXT NOT NULL,
    ran_at TEXT NOT NULL,
    PRIMARY KEY (database_id, schedule_id)
) STRICT, WITHOUT ROWID;

-- Pictures that the user made into emoji.
CREATE TABLE custom_emoji (
    name TEXT PRIMARY KEY NOT NULL,
    hash TEXT NOT NULL,
    added_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- The text inside PDF files, for searching. Empty if there is none.
CREATE TABLE file_text (
    -- `file_search` finds rows by this number, so it must never change.
    id INTEGER PRIMARY KEY,
    hash TEXT NOT NULL UNIQUE REFERENCES attachments (hash) ON DELETE CASCADE,
    body TEXT NOT NULL
) STRICT;

CREATE VIRTUAL TABLE file_search USING fts5 (
    body,
    content = 'file_text',
    content_rowid = 'id',
    prefix = '1 2 3',
    tokenize = "unicode61 remove_diacritics 2 categories 'L* N* M* Co'"
);

CREATE TRIGGER file_text_insert AFTER INSERT ON file_text BEGIN
    INSERT INTO file_search (rowid, body) VALUES (new.id, new.body);
END;

CREATE TRIGGER file_text_delete AFTER DELETE ON file_text BEGIN
    INSERT INTO file_search (file_search, rowid, body) VALUES ('delete', old.id, old.body);
END;
