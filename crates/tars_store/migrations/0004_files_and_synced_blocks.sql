-- Emoji, built-in icon or picture beside the title, and the picture above it.
ALTER TABLE pages ADD COLUMN icon TEXT CHECK (icon IS NULL OR json_valid(icon));
ALTER TABLE pages ADD COLUMN cover TEXT CHECK (cover IS NULL OR json_valid(cover));

-- One row for each file in the attachments folder, named by its content.
CREATE TABLE attachments (
    hash TEXT PRIMARY KEY NOT NULL CHECK (length(hash) = 64),
    size INTEGER NOT NULL CHECK (size >= 0),
    added_at INTEGER NOT NULL,
    -- When it was first found that nothing uses it.
    unused_since INTEGER
) STRICT, WITHOUT ROWID;

-- Files and websites on each page. A copy of what is in the blocks, rewritten
-- with them.
CREATE TABLE page_files (
    id INTEGER PRIMARY KEY,
    page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    block_id TEXT NOT NULL REFERENCES blocks (id) ON DELETE CASCADE,
    kind TEXT NOT NULL
        CHECK (kind IN ('image', 'video', 'audio', 'pdf', 'file', 'website', 'preview')),
    title TEXT NOT NULL,
    -- Not a reference: a note must be saved even if its file went missing.
    hash TEXT,
    size INTEGER NOT NULL,
    url TEXT
) STRICT;

CREATE INDEX page_files_page_id_index ON page_files (page_id);
CREATE INDEX page_files_block_id_index ON page_files (block_id);
CREATE INDEX page_files_hash_index ON page_files (hash) WHERE hash IS NOT NULL;

-- Content that is shown in more than one place. It is only stored here. A page
-- has one block that says which content it shows.
CREATE TABLE synced (
    id TEXT PRIMARY KEY NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE synced_blocks (
    synced_id TEXT NOT NULL REFERENCES synced (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    id TEXT NOT NULL,
    kind TEXT NOT NULL,
    depth INTEGER NOT NULL CHECK (depth >= 0),
    body TEXT NOT NULL CHECK (json_valid(body)),
    PRIMARY KEY (synced_id, position)
) STRICT, WITHOUT ROWID;

-- Where synced content is shown. A copy of what is in the blocks.
CREATE TABLE synced_places (
    block_id TEXT PRIMARY KEY NOT NULL REFERENCES blocks (id) ON DELETE CASCADE,
    page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    synced_id TEXT NOT NULL REFERENCES synced (id),
    original INTEGER NOT NULL CHECK (original IN (0, 1))
) STRICT, WITHOUT ROWID;

CREATE INDEX synced_places_page_id_index ON synced_places (page_id);
CREATE INDEX synced_places_synced_id_index ON synced_places (synced_id);
