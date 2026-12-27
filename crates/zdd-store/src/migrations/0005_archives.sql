CREATE TABLE extractions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    download_id INTEGER REFERENCES downloads (id) ON DELETE SET NULL,
    name TEXT NOT NULL,
    path TEXT NOT NULL,
    folder TEXT NOT NULL,
    parts INTEGER NOT NULL CHECK (parts > 0),
    packed_bytes INTEGER NOT NULL CHECK (packed_bytes >= 0),
    keep_parts INTEGER NOT NULL DEFAULT 0 CHECK (keep_parts IN (0, 1)),
    bold INTEGER NOT NULL DEFAULT 0 CHECK (bold IN (0, 1)),
    state TEXT NOT NULL,
    trouble TEXT,
    detail TEXT,
    place TEXT,
    results TEXT NOT NULL DEFAULT '[]',
    files INTEGER NOT NULL DEFAULT 0,
    bytes INTEGER NOT NULL DEFAULT 0,
    skipped INTEGER NOT NULL DEFAULT 0,
    removed INTEGER NOT NULL DEFAULT 0 CHECK (removed IN (0, 1)),
    created_at INTEGER NOT NULL,
    finished_at INTEGER
) STRICT;

CREATE INDEX extractions_by_state ON extractions (state, id);
CREATE INDEX extractions_by_download ON extractions (download_id);
