ALTER TABLE downloads ADD COLUMN start_at INTEGER;
ALTER TABLE downloads ADD COLUMN options TEXT NOT NULL DEFAULT '{}';

CREATE TABLE logins (
    id INTEGER PRIMARY KEY,
    server TEXT NOT NULL,
    user TEXT NOT NULL,
    used_at INTEGER NOT NULL,
    UNIQUE (server, user)
) STRICT;

CREATE TABLE trusted_servers (
    server TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    PRIMARY KEY (server, fingerprint)
) STRICT, WITHOUT ROWID;
