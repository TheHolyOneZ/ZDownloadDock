use rusqlite::{OptionalExtension, params};
use zdd_core::{DownloadId, TorrentFile};

use crate::store::Store;
use crate::{StoreError, StoreResult};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TorrentRecord {
    pub hash: String,
    pub source: Vec<u8>,
    pub resume: Vec<u8>,
    pub files: Vec<TorrentFile>,
    pub uploaded: i64,
    pub finished: bool,
    pub found_files: bool,
}

impl Store {
    pub fn add_torrent(&mut self, id: DownloadId, record: &TorrentRecord) -> StoreResult<()> {
        self.connection.execute(
            "INSERT INTO torrents (download_id, hash, source, files) VALUES (?1, ?2, ?3, ?4)",
            params![id.0, record.hash, record.source, serde_json::to_string(&record.files)?],
        )?;
        Ok(())
    }

    pub fn torrent(&self, id: DownloadId) -> StoreResult<TorrentRecord> {
        self.connection
            .query_row(
                "SELECT hash, source, resume, files, uploaded, finished, found_files FROM torrents WHERE download_id = ?1",
                [id.0],
                |row| {
                    let files: String = row.get(3)?;
                    Ok(TorrentRecord {
                        hash: row.get(0)?,
                        source: row.get::<_, Option<Vec<u8>>>(1)?.unwrap_or_default(),
                        resume: row.get::<_, Option<Vec<u8>>>(2)?.unwrap_or_default(),
                        files: serde_json::from_str(&files).unwrap_or_default(),
                        uploaded: row.get(4)?,
                        finished: row.get(5)?,
                        found_files: row.get(6)?,
                    })
                },
            )
            .optional()?
            .ok_or(StoreError::NotFound(id))
    }

    pub fn torrent_by_hash(&self, hash: &str) -> StoreResult<Option<DownloadId>> {
        Ok(self
            .connection
            .query_row("SELECT download_id FROM torrents WHERE hash = ?1", [hash], |row| row.get(0))
            .optional()?
            .map(DownloadId))
    }

    pub fn save_torrent_files(&mut self, id: DownloadId, files: &[TorrentFile]) -> StoreResult<()> {
        self.touch_torrent(id, "UPDATE torrents SET files = ?2 WHERE download_id = ?1", serde_json::to_string(files)?)
    }

    pub fn save_torrent_resume(&mut self, id: DownloadId, resume: &[u8]) -> StoreResult<()> {
        self.touch_torrent(id, "UPDATE torrents SET resume = ?2 WHERE download_id = ?1", resume)
    }

    pub fn note_found_files(&mut self, id: DownloadId) -> StoreResult<()> {
        self.touch_torrent(id, "UPDATE torrents SET found_files = ?2 WHERE download_id = ?1", true)
    }

    pub fn save_torrent_progress(&mut self, id: DownloadId, done: i64, uploaded: i64) -> StoreResult<()> {
        self.connection.execute("UPDATE downloads SET done_bytes = ?2 WHERE id = ?1", params![id.0, done.max(0)])?;
        self.touch_torrent(id, "UPDATE torrents SET uploaded = ?2 WHERE download_id = ?1", uploaded.max(0))
    }

    pub fn finish_torrent(&mut self, id: DownloadId, now: i64) -> StoreResult<bool> {
        let transaction = self.connection.transaction()?;
        let first = transaction
            .execute("UPDATE torrents SET finished = 1 WHERE download_id = ?1 AND finished = 0", [id.0])?
            == 1;
        if first {
            transaction.execute(
                "INSERT INTO finished_files (finished_at, bytes, ending) \
                 SELECT ?2, size, LOWER(ending) FROM (SELECT json_extract(value, '$.size') AS size, \
                 json_extract(value, '$.priority') AS priority, json_extract(value, '$.path') AS path, \
                 CASE WHEN INSTR(json_extract(value, '$.path'), '.') = 0 THEN '' ELSE SUBSTR(REPLACE(json_extract(value, '$.path'), \
                 RTRIM(json_extract(value, '$.path'), REPLACE(json_extract(value, '$.path'), '.', '')), ''), 1, 10) END AS ending \
                 FROM json_each((SELECT files FROM torrents WHERE download_id = ?1))) WHERE priority > 0",
                params![id.0, now],
            )?;
        }
        transaction.commit()?;
        Ok(first)
    }

    pub fn seeds_waiting(&self) -> StoreResult<Vec<DownloadId>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id FROM downloads JOIN torrents ON download_id = id WHERE status = 'queued' AND finished = 1 \
             AND removed_at IS NULL",
        )?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.map(|id| Ok(DownloadId(id?))).collect()
    }

    pub fn torrent_state(&self) -> StoreResult<Vec<u8>> {
        let saved = self
            .connection
            .query_row("SELECT state FROM torrent_session WHERE id = 1", [], |row| row.get(0))
            .optional()?;
        Ok(saved.unwrap_or_default())
    }

    pub fn save_torrent_state(&mut self, state: &[u8]) -> StoreResult<()> {
        self.connection.execute(
            "INSERT INTO torrent_session (id, state) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET state = excluded.state",
            [state],
        )?;
        Ok(())
    }

    fn touch_torrent(&mut self, id: DownloadId, sql: &str, value: impl rusqlite::ToSql) -> StoreResult<()> {
        match self.connection.execute(sql, params![id.0, value])? {
            0 => Err(StoreError::NotFound(id)),
            _ => Ok(()),
        }
    }
}
