-- How many blocks a block is inside. The order and depths together give each
-- block's parent.
ALTER TABLE blocks ADD COLUMN depth INTEGER NOT NULL DEFAULT 0 CHECK (depth >= 0);

ALTER TABLE pages ADD COLUMN font TEXT NOT NULL DEFAULT 'default'
    CHECK (font IN ('default', 'serif', 'mono'));
ALTER TABLE pages ADD COLUMN small_text INTEGER NOT NULL DEFAULT 0
    CHECK (small_text IN (0, 1));
ALTER TABLE pages ADD COLUMN full_width INTEGER NOT NULL DEFAULT 0
    CHECK (full_width IN (0, 1));
