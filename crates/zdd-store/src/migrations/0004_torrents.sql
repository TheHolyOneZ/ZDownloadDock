CREATE TABLE torrents (
    download_id INTEGER PRIMARY KEY REFERENCES downloads (id) ON DELETE CASCADE,
    hash TEXT NOT NULL UNIQUE,
    source BLOB,
    resume BLOB,
    files TEXT NOT NULL DEFAULT '[]',
    uploaded INTEGER NOT NULL DEFAULT 0 CHECK (uploaded >= 0),
    finished INTEGER NOT NULL DEFAULT 0 CHECK (finished IN (0, 1)),
    found_files INTEGER NOT NULL DEFAULT 0 CHECK (found_files IN (0, 1))
) STRICT;

CREATE TABLE torrent_session (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    state BLOB NOT NULL
) STRICT;
