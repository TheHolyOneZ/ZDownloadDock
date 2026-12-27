CREATE TABLE finished_files (
    id INTEGER PRIMARY KEY,
    finished_at INTEGER NOT NULL,
    bytes INTEGER NOT NULL CHECK (bytes >= 0),
    ending TEXT NOT NULL
) STRICT;

CREATE INDEX finished_files_by_time ON finished_files (finished_at);

INSERT INTO finished_files (finished_at, bytes, ending)
SELECT finished_at,
       COALESCE(total_bytes, done_bytes),
       CASE
           WHEN INSTR(name, '.') = 0 THEN ''
           ELSE SUBSTR(LOWER(REPLACE(name, RTRIM(name, REPLACE(name, '.', '')), '')), 1, 10)
       END
FROM downloads
WHERE status = 'completed' AND finished_at IS NOT NULL
ORDER BY finished_at;
