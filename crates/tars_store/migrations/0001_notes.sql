CREATE TABLE folders (
    id TEXT PRIMARY KEY NOT NULL,
    parent_id TEXT REFERENCES folders (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    position INTEGER NOT NULL,
    -- NULL uses the order chosen in settings.
    sort TEXT CHECK (sort IN ('edited', 'created', 'title'))
) STRICT;

CREATE INDEX folders_parent_id_index ON folders (parent_id);

CREATE TABLE pages (
    id TEXT PRIMARY KEY NOT NULL,
    -- NULL is the built-in Notes folder.
    folder_id TEXT REFERENCES folders (id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    preview TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    edited_at INTEGER NOT NULL,
    -- Set while the page is in Recently Deleted.
    deleted_at INTEGER,
    pinned INTEGER NOT NULL CHECK (pinned IN (0, 1))
) STRICT;

CREATE INDEX pages_folder_id_index ON pages (folder_id);
CREATE INDEX pages_deleted_at_index ON pages (deleted_at) WHERE deleted_at IS NOT NULL;

CREATE TABLE blocks (
    id TEXT PRIMARY KEY NOT NULL,
    page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    kind TEXT NOT NULL,
    body TEXT NOT NULL CHECK (json_valid(body))
) STRICT;

CREATE INDEX blocks_page_id_position_index ON blocks (page_id, position);

CREATE TABLE settings (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL CHECK (json_valid(value))
) STRICT;
