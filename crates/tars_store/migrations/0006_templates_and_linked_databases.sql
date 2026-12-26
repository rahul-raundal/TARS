-- Pages that new ones are copied from. They are in no list, search or graph.
ALTER TABLE pages ADD COLUMN is_template INTEGER NOT NULL DEFAULT 0
    CHECK (is_template IN (0, 1));

-- Sub-items, dependencies and the template of new rows.
ALTER TABLE databases ADD COLUMN settings TEXT NOT NULL DEFAULT '{"v":1}'
    CHECK (json_valid(settings));

-- Set for a database that shows the rows of another one with views of its own.
-- It has no properties or rows then, so nothing is lost with the other one.
ALTER TABLE databases ADD COLUMN source_id TEXT DEFAULT NULL
    REFERENCES databases (page_id) ON DELETE CASCADE;

CREATE INDEX databases_source_id_index ON databases (source_id) WHERE source_id IS NOT NULL;
