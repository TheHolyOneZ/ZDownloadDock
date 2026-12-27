use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use zdd_core::{
    ByteRange, CategoryId, Download, DownloadId, DownloadKind, Failure, FailureKind, Field, Options, Priority,
    RangeSet, ServerFacts, Settings, Status,
};

use crate::{StoreError, StoreResult, schema};

pub(crate) const COLUMNS: &str = "id, kind, url, name, directory, status, priority, position, total_bytes, done_bytes, \
                                  favorite, failure_kind, failure_detail, created_at, started_at, finished_at, \
                                  start_at, category_id, tags, json_extract(options, '$.askPlace')";

const LONGEST_ENDING: usize = 10;

pub struct Store {
    pub(crate) connection: Connection,
}

#[derive(Debug, Clone)]
pub struct NewDownload {
    pub kind: DownloadKind,
    pub url: String,
    pub name: String,
    pub directory: String,
    pub priority: Priority,
    pub options: Options,
    pub category: Option<CategoryId>,
    pub tags: Vec<String>,
    pub by_hand: Vec<Field>,
    pub paused: bool,
    pub start_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueEnd {
    First,
    Last,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedFile {
    pub at: i64,
    pub bytes: i64,
    pub ending: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedLogin {
    pub id: i64,
    pub server: String,
    pub user: String,
}

impl Store {
    pub fn open(path: &Path) -> StoreResult<Self> {
        Self::with(Connection::open(path)?)
    }

    pub fn in_memory() -> StoreResult<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(mut connection: Connection) -> StoreResult<Self> {
        schema::prepare(&mut connection)?;
        Ok(Self { connection })
    }

    pub fn add(&mut self, new: &NewDownload) -> StoreResult<Download> {
        let transaction = self.connection.transaction()?;
        let id = insert(&transaction, new)?;
        let download = fetch(&transaction, id)?;
        transaction.commit()?;
        Ok(download)
    }

    pub fn add_many(&mut self, items: &[NewDownload]) -> StoreResult<Vec<Download>> {
        let transaction = self.connection.transaction()?;
        let added = items
            .iter()
            .map(|new| insert(&transaction, new).and_then(|id| fetch(&transaction, id)))
            .collect::<StoreResult<Vec<_>>>()?;
        transaction.commit()?;
        Ok(added)
    }

    pub fn get(&self, id: DownloadId) -> StoreResult<Download> {
        fetch(&self.connection, id)
    }

    pub fn list(&self) -> StoreResult<Vec<Download>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM downloads WHERE removed_at IS NULL ORDER BY position, id"
        ))?;
        let rows = statement.query_map([], read)?;
        rows.map(|row| row.map_err(StoreError::from).and_then(|parsed| parsed)).collect()
    }

    pub fn find_by_url(&self, url: &str) -> StoreResult<Vec<Download>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM downloads WHERE url = ?1 AND removed_at IS NULL ORDER BY id"
        ))?;
        let rows = statement.query_map([url], read)?;
        rows.map(|row| row.map_err(StoreError::from).and_then(|parsed| parsed)).collect()
    }

    pub fn waiting(&self, now: i64, most: usize) -> StoreResult<Vec<Download>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM downloads WHERE status = 'queued' AND removed_at IS NULL AND (start_at IS NULL OR start_at <= ?1) \
             ORDER BY CASE priority WHEN 'high' THEN 0 WHEN 'normal' THEN 1 ELSE 2 END, position, id LIMIT ?2"
        ))?;
        let rows = statement.query_map(params![now, i64::try_from(most).unwrap_or(i64::MAX)], read)?;
        rows.map(|row| row.map_err(StoreError::from).and_then(|parsed| parsed)).collect()
    }

    pub fn next_start(&self, now: i64) -> StoreResult<Option<i64>> {
        Ok(self.connection.query_row(
            "SELECT MIN(start_at) FROM downloads WHERE status = 'queued' AND removed_at IS NULL AND start_at > ?1",
            [now],
            |row| row.get(0),
        )?)
    }

    pub fn next_purge(&self) -> StoreResult<Option<i64>> {
        Ok(self.connection.query_row("SELECT MIN(removed_at) FROM downloads", [], |row| row.get(0))?)
    }

    pub fn move_in_queue(&mut self, ids: &[DownloadId], end: QueueEnd) -> StoreResult<()> {
        let transaction = self.connection.transaction()?;
        {
            let (sql, order): (_, Box<dyn Iterator<Item = &DownloadId>>) = match end {
                QueueEnd::First => ("SELECT COALESCE(MIN(position), 0) - 1 FROM downloads", Box::new(ids.iter().rev())),
                QueueEnd::Last => ("SELECT COALESCE(MAX(position), 0) + 1 FROM downloads", Box::new(ids.iter())),
            };
            let mut statement =
                transaction.prepare_cached(&format!("UPDATE downloads SET position = ({sql}) WHERE id = ?1"))?;
            for id in order {
                if statement.execute([id.0])? == 0 {
                    return Err(StoreError::NotFound(*id));
                }
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn options(&self, id: DownloadId) -> StoreResult<Options> {
        let text: String = self
            .connection
            .query_row("SELECT options FROM downloads WHERE id = ?1", [id.0], |row| row.get(0))
            .optional()?
            .ok_or(StoreError::NotFound(id))?;
        merge(&text)
    }

    pub fn set_options(&mut self, id: DownloadId, options: &Options) -> StoreResult<()> {
        self.touch(id, "UPDATE downloads SET options = ?2 WHERE id = ?1", serde_json::to_string(options)?)
    }

    pub fn set_start_at(&mut self, id: DownloadId, start_at: Option<i64>) -> StoreResult<()> {
        self.touch(id, "UPDATE downloads SET start_at = ?2 WHERE id = ?1", start_at)
    }

    pub fn save_login(&mut self, server: &str, user: &str, now: i64) -> StoreResult<()> {
        self.connection.execute(
            "INSERT INTO logins (server, user, used_at) VALUES (?1, ?2, ?3) \
             ON CONFLICT (server, user) DO UPDATE SET used_at = excluded.used_at",
            params![server, user, now],
        )?;
        Ok(())
    }

    pub fn logins(&self) -> StoreResult<Vec<SavedLogin>> {
        let mut statement =
            self.connection.prepare_cached("SELECT id, server, user FROM logins ORDER BY server, user")?;
        let rows = statement.query_map([], read_login)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn login_for(&self, server: &str) -> StoreResult<Option<SavedLogin>> {
        Ok(self
            .connection
            .query_row(
                "SELECT id, server, user FROM logins WHERE server = ?1 ORDER BY used_at DESC, id DESC LIMIT 1",
                [server],
                read_login,
            )
            .optional()?)
    }

    pub fn remove_login(&mut self, id: i64) -> StoreResult<Option<SavedLogin>> {
        Ok(self
            .connection
            .query_row("DELETE FROM logins WHERE id = ?1 RETURNING id, server, user", [id], read_login)
            .optional()?)
    }

    pub fn trust(&mut self, server: &str, fingerprint: &str) -> StoreResult<()> {
        let transaction = self.connection.transaction()?;
        transaction.execute("DELETE FROM trusted_servers WHERE server = ?1", [server])?;
        transaction
            .execute("INSERT INTO trusted_servers (server, fingerprint) VALUES (?1, ?2)", [server, fingerprint])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn trusted(&self, server: &str) -> StoreResult<Vec<String>> {
        let mut statement =
            self.connection.prepare_cached("SELECT fingerprint FROM trusted_servers WHERE server = ?1")?;
        let rows = statement.query_map([server], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_status(&mut self, id: DownloadId, next: Status, now: i64) -> StoreResult<Download> {
        self.change_status(id, next, None, now)
    }

    pub fn fail(&mut self, id: DownloadId, failure: &Failure, now: i64) -> StoreResult<Download> {
        self.change_status(id, Status::Failed, Some(failure), now)
    }

    fn change_status(
        &mut self,
        id: DownloadId,
        next: Status,
        failure: Option<&Failure>,
        now: i64,
    ) -> StoreResult<Download> {
        let transaction = self.connection.transaction()?;
        let current = fetch(&transaction, id)?;
        let next = current.status.advance(next)?;
        let started = if next == Status::Connecting { current.started_at.or(Some(now)) } else { current.started_at };
        let finished = if next.is_finished() { Some(now) } else { None };
        transaction.execute(
            "UPDATE downloads SET status = ?2, failure_kind = ?3, failure_detail = ?4, started_at = ?5, \
             finished_at = ?6 WHERE id = ?1",
            params![
                id.0,
                next.as_str(),
                failure.map(|f| f.kind.as_str()),
                failure.map(|f| f.detail.as_str()),
                started,
                finished
            ],
        )?;
        let changed = fetch(&transaction, id)?;
        if next == Status::Completed && changed.kind != DownloadKind::Torrent {
            transaction.execute(
                "INSERT INTO finished_files (finished_at, bytes, ending) VALUES (?1, ?2, ?3)",
                params![now, changed.total_bytes.unwrap_or(changed.done_bytes), ending(&changed.name)],
            )?;
        }
        transaction.commit()?;
        Ok(changed)
    }

    pub fn finished_files(&self, since: i64) -> StoreResult<Vec<FinishedFile>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT finished_at, bytes, ending FROM finished_files WHERE finished_at >= ?1 ORDER BY finished_at",
        )?;
        let rows = statement
            .query_map([since], |row| Ok(FinishedFile { at: row.get(0)?, bytes: row.get(1)?, ending: row.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn clear_finished_files(&mut self) -> StoreResult<()> {
        self.connection.execute("DELETE FROM finished_files", [])?;
        Ok(())
    }

    pub fn rename(&mut self, id: DownloadId, name: &str) -> StoreResult<()> {
        self.touch(id, "UPDATE downloads SET name = ?2 WHERE id = ?1", name)
    }

    pub fn set_url(&mut self, id: DownloadId, url: &str) -> StoreResult<()> {
        self.touch(id, "UPDATE downloads SET url = ?2 WHERE id = ?1", url)
    }

    pub fn set_favorite(&mut self, id: DownloadId, favorite: bool) -> StoreResult<()> {
        self.touch(id, "UPDATE downloads SET favorite = ?2 WHERE id = ?1", favorite)
    }

    pub fn set_priority(&mut self, id: DownloadId, priority: Priority) -> StoreResult<()> {
        self.touch(id, "UPDATE downloads SET priority = ?2 WHERE id = ?1", priority.as_str())
    }

    fn touch(&mut self, id: DownloadId, sql: &str, value: impl rusqlite::ToSql) -> StoreResult<()> {
        match self.connection.prepare_cached(sql)?.execute(params![id.0, value])? {
            0 => Err(StoreError::NotFound(id)),
            _ => Ok(()),
        }
    }

    pub fn remove(&mut self, id: DownloadId) -> StoreResult<()> {
        match self.connection.execute("DELETE FROM downloads WHERE id = ?1", [id.0])? {
            0 => Err(StoreError::NotFound(id)),
            _ => Ok(()),
        }
    }

    pub fn server_facts(&self, id: DownloadId) -> StoreResult<ServerFacts> {
        self.connection
            .query_row(
                "SELECT total_bytes, etag, last_modified, accepts_ranges FROM downloads WHERE id = ?1",
                [id.0],
                |row| {
                    Ok(ServerFacts {
                        total_bytes: row.get(0)?,
                        etag: row.get(1)?,
                        last_modified: row.get(2)?,
                        accepts_ranges: row.get(3)?,
                    })
                },
            )
            .optional()?
            .ok_or(StoreError::NotFound(id))
    }

    pub fn set_server_facts(&mut self, id: DownloadId, facts: &ServerFacts) -> StoreResult<()> {
        let changed = self.connection.execute(
            "UPDATE downloads SET total_bytes = ?2, etag = ?3, last_modified = ?4, accepts_ranges = ?5 WHERE id = ?1",
            params![id.0, facts.total_bytes, facts.etag, facts.last_modified, facts.accepts_ranges],
        )?;
        if changed == 0 { Err(StoreError::NotFound(id)) } else { Ok(()) }
    }

    pub fn finished_ranges(&self, id: DownloadId) -> StoreResult<RangeSet> {
        let mut statement = self.connection.prepare_cached(
            "SELECT range_start, range_end FROM finished_ranges WHERE download_id = ?1 ORDER BY range_start",
        )?;
        let rows = statement.query_map([id.0], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?;
        let mut set = RangeSet::new();
        for row in rows {
            let (start, end) = row?;
            let range = u64::try_from(start)
                .ok()
                .zip(u64::try_from(end).ok())
                .and_then(|(start, end)| ByteRange::new(start, end))
                .ok_or_else(|| StoreError::Damaged(format!("range {start}-{end} of download {id}")))?;
            set.insert(range);
        }
        Ok(set)
    }

    pub fn save_finished_ranges(&mut self, id: DownloadId, ranges: &RangeSet) -> StoreResult<()> {
        let transaction = self.connection.transaction()?;
        let changed = transaction
            .execute("UPDATE downloads SET done_bytes = ?2 WHERE id = ?1", params![id.0, signed(ranges.covered())?])?;
        if changed == 0 {
            return Err(StoreError::NotFound(id));
        }
        transaction.execute("DELETE FROM finished_ranges WHERE download_id = ?1", [id.0])?;
        {
            let mut statement = transaction.prepare_cached(
                "INSERT INTO finished_ranges (download_id, range_start, range_end) VALUES (?1, ?2, ?3)",
            )?;
            for range in ranges.iter() {
                statement.execute(params![id.0, signed(range.start)?, signed(range.end)?])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn recover(&mut self) -> StoreResult<Vec<DownloadId>> {
        let transaction = self.connection.transaction()?;
        let mut recovered = Vec::new();
        for status in Status::ALL.iter().copied().filter(|status| status.after_restart() != *status) {
            let mut statement =
                transaction.prepare_cached("UPDATE downloads SET status = ?2 WHERE status = ?1 RETURNING id")?;
            let rows = statement.query_map([status.as_str(), status.after_restart().as_str()], |row| row.get(0))?;
            for id in rows {
                recovered.push(DownloadId(id?));
            }
        }
        transaction.commit()?;
        recovered.sort_unstable();
        Ok(recovered)
    }

    pub fn settings(&self) -> StoreResult<Settings> {
        let saved: Option<String> =
            self.connection.query_row("SELECT value FROM settings WHERE id = 1", [], |row| row.get(0)).optional()?;
        let Some(text) = saved else {
            return Ok(Settings::default());
        };
        read_settings(&text)
    }

    pub fn save_settings(&mut self, settings: Settings) -> StoreResult<Settings> {
        let settings = settings.checked();
        self.connection.execute(
            "INSERT INTO settings (id, value) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET value = excluded.value",
            [serde_json::to_string(&settings)?],
        )?;
        Ok(settings)
    }
}

pub fn read_settings(text: &str) -> StoreResult<Settings> {
    merge::<Settings>(text).map(Settings::checked)
}

fn merge<T: Default + Serialize + DeserializeOwned>(text: &str) -> StoreResult<T> {
    let mut merged = T::default();
    let Ok(Value::Object(saved)) = serde_json::from_str(text) else {
        tracing::warn!("saved values could not be read, using the defaults");
        return Ok(merged);
    };
    for (key, value) in saved {
        let Value::Object(mut candidate) = serde_json::to_value(&merged)? else { continue };
        if !candidate.contains_key(&key) {
            continue;
        }
        candidate.insert(key.clone(), value);
        match serde_json::from_value(Value::Object(candidate)) {
            Ok(next) => merged = next,
            Err(error) => tracing::warn!(key, %error, "one saved value could not be read, using its default"),
        }
    }
    Ok(merged)
}

fn ending(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ending)| ending.to_lowercase().chars().take(LONGEST_ENDING).collect())
        .unwrap_or_default()
}

fn read_login(row: &Row<'_>) -> rusqlite::Result<SavedLogin> {
    Ok(SavedLogin { id: row.get(0)?, server: row.get(1)?, user: row.get(2)? })
}

fn insert(transaction: &Transaction<'_>, new: &NewDownload) -> StoreResult<DownloadId> {
    transaction
        .prepare_cached(
            "INSERT INTO downloads (kind, url, name, directory, status, priority, position, created_at, \
             options, start_at, category_id, tags, by_hand) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, (SELECT COALESCE(MAX(position), 0) + 1 FROM downloads), ?7, ?8, ?9, \
             ?10, ?11, ?12)",
        )?
        .execute(params![
            new.kind.as_str(),
            new.url,
            new.name,
            new.directory,
            if new.paused { Status::Paused } else { Status::Queued }.as_str(),
            new.priority.as_str(),
            new.created_at,
            serde_json::to_string(&new.options)?,
            new.start_at,
            new.category.map(|category| category.0),
            serde_json::to_string(&new.tags)?,
            serde_json::to_string(&new.by_hand)?
        ])?;
    Ok(DownloadId(transaction.last_insert_rowid()))
}

pub(crate) fn fetch(connection: &Connection, id: DownloadId) -> StoreResult<Download> {
    connection
        .prepare_cached(&format!("SELECT {COLUMNS} FROM downloads WHERE id = ?1"))?
        .query_row([id.0], read)
        .optional()?
        .ok_or(StoreError::NotFound(id))?
}

pub(crate) fn read(row: &Row<'_>) -> rusqlite::Result<StoreResult<Download>> {
    let kind: String = row.get(1)?;
    let status: String = row.get(5)?;
    let priority: String = row.get(6)?;
    let failure_kind: Option<String> = row.get(11)?;
    let failure_detail: Option<String> = row.get(12)?;
    let (Some(kind), Some(status), Some(priority)) =
        (DownloadKind::parse(&kind), Status::parse(&status), Priority::parse(&priority))
    else {
        return Ok(Err(StoreError::Damaged(format!("unknown value in download {}", row.get::<_, i64>(0)?))));
    };
    Ok(Ok(Download {
        id: DownloadId(row.get(0)?),
        kind,
        url: row.get(2)?,
        name: row.get(3)?,
        directory: row.get(4)?,
        status,
        priority,
        position: row.get(7)?,
        total_bytes: row.get(8)?,
        done_bytes: row.get(9)?,
        favorite: row.get(10)?,
        failure: failure_kind.map(|kind| Failure {
            kind: FailureKind::parse(&kind).unwrap_or(FailureKind::Internal),
            detail: failure_detail.unwrap_or_default(),
        }),
        created_at: row.get(13)?,
        started_at: row.get(14)?,
        finished_at: row.get(15)?,
        start_at: row.get(16)?,
        category: row.get::<_, Option<i64>>(17)?.map(CategoryId),
        tags: serde_json::from_str(&row.get::<_, String>(18)?).unwrap_or_default(),
        asks_place: row.get::<_, Option<bool>>(19)?.unwrap_or(false),
    }))
}

fn signed(value: u64) -> StoreResult<i64> {
    i64::try_from(value).map_err(|_| StoreError::Damaged(format!("{value} is too large to store")))
}
