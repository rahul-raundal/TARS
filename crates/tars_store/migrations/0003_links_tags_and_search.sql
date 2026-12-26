-- The page that a page is inside. Only then is `folder_id` NULL for another
-- reason than being in the Notes folder.
ALTER TABLE pages ADD COLUMN parent_id TEXT REFERENCES pages (id) ON DELETE SET NULL;
CREATE INDEX pages_parent_id_index ON pages (parent_id);

ALTER TABLE pages ADD COLUMN locked INTEGER NOT NULL DEFAULT 0 CHECK (locked IN (0, 1));
-- Order among the favourites. NULL if it is not one.
ALTER TABLE pages ADD COLUMN favorite INTEGER;
ALTER TABLE pages ADD COLUMN opened_at INTEGER;
-- Kept up to date with the page's blocks whenever they are saved.
ALTER TABLE pages ADD COLUMN checklist TEXT NOT NULL DEFAULT 'none'
    CHECK (checklist IN ('none', 'unfinished', 'finished'));

UPDATE pages SET checklist = to_dos.state
FROM (
    SELECT page_id,
        CASE WHEN min(json_extract(body, '$.checked')) = 1 THEN 'finished'
             ELSE 'unfinished' END AS state
    FROM blocks
    WHERE kind = 'to_do'
    GROUP BY page_id
) AS to_dos
WHERE to_dos.page_id = pages.id;

-- Set for a smart folder.
ALTER TABLE folders ADD COLUMN rules TEXT CHECK (rules IS NULL OR json_valid(rules));

-- Every link between pages. The blocks are the original. This is a copy that is
-- rewritten with them, for finding what links to a page.
CREATE TABLE links (
    id INTEGER PRIMARY KEY,
    from_page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    from_block_id TEXT NOT NULL REFERENCES blocks (id) ON DELETE CASCADE,
    -- NULL if the page doesn't exist.
    to_page_id TEXT REFERENCES pages (id) ON DELETE SET NULL,
    -- May name a block that is gone, so it is not a reference.
    to_block_id TEXT,
    title TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('mention', 'text', 'block', 'sub_page'))
) STRICT;

CREATE INDEX links_from_page_id_index ON links (from_page_id);
CREATE INDEX links_from_block_id_index ON links (from_block_id);
CREATE INDEX links_to_page_id_index ON links (to_page_id);

-- Also a copy of what is in the blocks. A tag exists while a page has it.
CREATE TABLE page_tags (
    page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    tag TEXT NOT NULL,
    PRIMARY KEY (page_id, tag)
) STRICT, WITHOUT ROWID;

CREATE INDEX page_tags_tag_index ON page_tags (tag);

-- The text of each page as people read it, for searching.
CREATE TABLE page_text (
    -- `search` finds rows by this number, so it must never change.
    id INTEGER PRIMARY KEY,
    page_id TEXT NOT NULL UNIQUE REFERENCES pages (id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    body TEXT NOT NULL
) STRICT;

-- Marks (M*) belong to words. Without them, Hindi words fall apart.
CREATE VIRTUAL TABLE search USING fts5 (
    title,
    body,
    content = 'page_text',
    content_rowid = 'id',
    prefix = '1 2 3',
    tokenize = "unicode61 remove_diacritics 2 categories 'L* N* M* Co'"
);

CREATE TRIGGER page_text_insert AFTER INSERT ON page_text BEGIN
    INSERT INTO search (rowid, title, body) VALUES (new.id, new.title, new.body);
END;

CREATE TRIGGER page_text_delete AFTER DELETE ON page_text BEGIN
    INSERT INTO search (search, rowid, title, body)
    VALUES ('delete', old.id, old.title, old.body);
END;

CREATE TRIGGER page_text_update AFTER UPDATE ON page_text BEGIN
    INSERT INTO search (search, rowid, title, body)
    VALUES ('delete', old.id, old.title, old.body);
    INSERT INTO search (rowid, title, body) VALUES (new.id, new.title, new.body);
END;

INSERT INTO page_text (page_id, title, body)
SELECT id, title, coalesce(
    (
        SELECT group_concat(json_extract(body, '$.text'), char(10) ORDER BY position)
        FROM blocks
        WHERE page_id = pages.id
    ),
    ''
)
FROM pages;
