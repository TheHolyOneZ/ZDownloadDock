CREATE TABLE downloads (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    url TEXT NOT NULL,
    name TEXT NOT NULL,
    directory TEXT NOT NULL,
    status TEXT NOT NULL,
    priority TEXT NOT NULL DEFAULT 'normal',
    position INTEGER NOT NULL,
    total_bytes INTEGER CHECK (total_bytes IS NULL OR total_bytes >= 0),
    done_bytes INTEGER NOT NULL DEFAULT 0 CHECK (done_bytes >= 0),
    favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    failure_kind TEXT,
    failure_detail TEXT,
    etag TEXT,
    last_modified TEXT,
    accepts_ranges INTEGER CHECK (accepts_ranges IN (0, 1)),
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER
) STRICT;

CREATE INDEX downloads_by_status ON downloads (status, position);
CREATE INDEX downloads_by_position ON downloads (position);
CREATE INDEX downloads_by_url ON downloads (url);

CREATE TABLE finished_ranges (
    download_id INTEGER NOT NULL REFERENCES downloads (id) ON DELETE CASCADE,
    range_start INTEGER NOT NULL CHECK (range_start >= 0),
    range_end INTEGER NOT NULL CHECK (range_end > range_start),
    PRIMARY KEY (download_id, range_start)
) STRICT, WITHOUT ROWID;

CREATE TABLE settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    value TEXT NOT NULL
) STRICT;
