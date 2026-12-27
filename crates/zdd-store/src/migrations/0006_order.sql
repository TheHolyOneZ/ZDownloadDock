CREATE TABLE categories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    position INTEGER NOT NULL,
    plan TEXT NOT NULL
) STRICT;

CREATE TABLE rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    position INTEGER NOT NULL,
    plan TEXT NOT NULL
) STRICT;

ALTER TABLE downloads ADD COLUMN category_id INTEGER REFERENCES categories (id) ON DELETE SET NULL;
ALTER TABLE downloads ADD COLUMN tags TEXT NOT NULL DEFAULT '[]';
ALTER TABLE downloads ADD COLUMN by_hand TEXT NOT NULL DEFAULT '[]';
ALTER TABLE downloads ADD COLUMN placed INTEGER NOT NULL DEFAULT 0 CHECK (placed IN (0, 1));
ALTER TABLE downloads ADD COLUMN removed_at INTEGER;
ALTER TABLE downloads ADD COLUMN remove_files INTEGER NOT NULL DEFAULT 0 CHECK (remove_files IN (0, 1));

UPDATE downloads SET placed = 1 WHERE accepts_ranges IS NOT NULL OR done_bytes > 0;
UPDATE downloads SET placed = 1 WHERE id IN (SELECT download_id FROM torrents WHERE resume IS NOT NULL);

CREATE INDEX downloads_by_category ON downloads (category_id);
CREATE INDEX downloads_by_size ON downloads (total_bytes);

CREATE TABLE activity (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    batch INTEGER NOT NULL,
    at INTEGER NOT NULL,
    download_id INTEGER REFERENCES downloads (id) ON DELETE SET NULL,
    name TEXT NOT NULL,
    because TEXT NOT NULL,
    changes TEXT NOT NULL,
    undone_at INTEGER
) STRICT;

CREATE INDEX activity_by_batch ON activity (batch);
CREATE INDEX activity_by_download ON activity (download_id);
