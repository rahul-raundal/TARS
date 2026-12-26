-- A page that shows a table of other pages. Those pages, its rows, have it as
-- their parent.
CREATE TABLE databases (
    page_id TEXT PRIMARY KEY NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    -- The next unique ID. Numbers of deleted rows are not used again.
    next_number INTEGER NOT NULL CHECK (next_number >= 1),
    -- Protects properties and views, but not rows.
    locked INTEGER NOT NULL DEFAULT 0 CHECK (locked IN (0, 1)),
    views_locked INTEGER NOT NULL DEFAULT 0 CHECK (views_locked IN (0, 1))
) STRICT, WITHOUT ROWID;

CREATE TABLE properties (
    id TEXT PRIMARY KEY NOT NULL,
    database_id TEXT NOT NULL REFERENCES databases (page_id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    -- The settings of its kind, such as the options of a select.
    settings TEXT NOT NULL CHECK (json_valid(settings)),
    on_page TEXT NOT NULL CHECK (on_page IN ('always', 'hide_when_empty', 'never')),
    -- Its values stay, so that it can be restored.
    deleted_at INTEGER
) STRICT, WITHOUT ROWID;

CREATE INDEX properties_database_id_index ON properties (database_id);

CREATE TABLE views (
    id TEXT PRIMARY KEY NOT NULL,
    database_id TEXT NOT NULL REFERENCES databases (page_id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    layout TEXT NOT NULL,
    -- Its columns, filters, sorts, groups and totals.
    settings TEXT NOT NULL CHECK (json_valid(settings))
) STRICT, WITHOUT ROWID;

CREATE INDEX views_database_id_index ON views (database_id);

-- What a database knows about a row, beside its page. It outlives moving the
-- page somewhere else, so moving it back brings its values back.
CREATE TABLE database_rows (
    page_id TEXT PRIMARY KEY NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    database_id TEXT NOT NULL REFERENCES databases (page_id) ON DELETE CASCADE,
    -- Its unique ID in the database.
    number INTEGER NOT NULL CHECK (number >= 1),
    -- Rows are in this order unless a view sorts them.
    position REAL NOT NULL,
    UNIQUE (database_id, number)
) STRICT, WITHOUT ROWID;

-- One row for each cell that is not empty.
CREATE TABLE property_values (
    page_id TEXT NOT NULL REFERENCES database_rows (page_id) ON DELETE CASCADE,
    property_id TEXT NOT NULL REFERENCES properties (id) ON DELETE CASCADE,
    value TEXT NOT NULL CHECK (json_valid(value)),
    PRIMARY KEY (page_id, property_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX property_values_property_id_index ON property_values (property_id);
