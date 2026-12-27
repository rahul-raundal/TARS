-- Calendars of other apps that the user added by their address. Tars only reads
-- them.
CREATE TABLE calendars (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    color TEXT NOT NULL,
    -- Whoever has it can read the calendar, so it must never be logged.
    address TEXT NOT NULL UNIQUE,
    shown INTEGER NOT NULL DEFAULT 1 CHECK (shown IN (0, 1)),
    added_at INTEGER NOT NULL,
    -- When `content` was downloaded.
    fetched_at INTEGER,
    -- The calendar file itself, so that it can be read without the internet.
    -- Large, so it is the last column and only read by itself.
    content TEXT
) STRICT;

-- The note that the user made about an event. It names the event and not the
-- calendar, so it is still there after the calendar was removed and added again.
CREATE TABLE event_notes (
    event_uid TEXT NOT NULL,
    -- Which one of a repeating event. Empty if it doesn't repeat.
    occurrence TEXT NOT NULL,
    page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    PRIMARY KEY (event_uid, occurrence)
) STRICT, WITHOUT ROWID;

CREATE INDEX event_notes_page_id_index ON event_notes (page_id);
