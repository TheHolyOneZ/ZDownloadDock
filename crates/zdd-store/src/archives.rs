use rusqlite::{OptionalExtension, Row, params};
use zdd_core::{ArchiveProblem, ArchiveTrouble, DownloadId, Extraction, ExtractionId, ExtractionState};

use crate::store::Store;
use crate::{StoreError, StoreResult};

const COLUMNS: &str = "id, download_id, name, path, parts, packed_bytes, state, trouble, detail, place, results, \
                       files, bytes, skipped, removed, created_at, finished_at, folder, keep_parts, bold";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractionRecord {
    pub shown: Extraction,
    pub folder: String,
    pub keep_parts: bool,
    pub bold: bool,
}

#[derive(Debug, Clone)]
pub struct NewExtraction {
    pub download: Option<DownloadId>,
    pub name: String,
    pub path: String,
    pub folder: String,
    pub parts: u32,
    pub packed_bytes: i64,
    pub keep_parts: bool,
    pub state: ExtractionState,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Unpacked {
    pub place: String,
    pub results: Vec<String>,
    pub files: i64,
    pub bytes: i64,
    pub skipped: i64,
    pub removed: bool,
}

impl Store {
    pub fn add_extraction(&mut self, new: &NewExtraction) -> StoreResult<ExtractionRecord> {
        self.connection.execute(
            "INSERT INTO extractions (download_id, name, path, folder, parts, packed_bytes, keep_parts, state, \
             created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                new.download.map(|id| id.0),
                new.name,
                new.path,
                new.folder,
                new.parts,
                new.packed_bytes,
                new.keep_parts,
                new.state.as_str(),
                new.created_at
            ],
        )?;
        self.extraction(ExtractionId(self.connection.last_insert_rowid()))
    }

    pub fn extraction(&self, id: ExtractionId) -> StoreResult<ExtractionRecord> {
        self.connection
            .prepare_cached(&format!("SELECT {COLUMNS} FROM extractions WHERE id = ?1"))?
            .query_row([id.0], read)
            .optional()?
            .ok_or(StoreError::NoExtraction(id.0))?
    }

    pub fn extractions(&self) -> StoreResult<Vec<ExtractionRecord>> {
        let mut statement =
            self.connection.prepare_cached(&format!("SELECT {COLUMNS} FROM extractions ORDER BY id DESC"))?;
        let rows = statement.query_map([], read)?;
        rows.map(|row| row.map_err(StoreError::from).and_then(|parsed| parsed)).collect()
    }

    pub fn extractions_in(&self, state: ExtractionState) -> StoreResult<Vec<ExtractionRecord>> {
        let mut statement = self
            .connection
            .prepare_cached(&format!("SELECT {COLUMNS} FROM extractions WHERE state = ?1 ORDER BY id"))?;
        let rows = statement.query_map([state.as_str()], read)?;
        rows.map(|row| row.map_err(StoreError::from).and_then(|parsed| parsed)).collect()
    }

    pub fn set_extraction_state(
        &mut self,
        id: ExtractionId,
        state: ExtractionState,
        problem: Option<&ArchiveProblem>,
        now: i64,
    ) -> StoreResult<ExtractionRecord> {
        let ended = matches!(state, ExtractionState::Done | ExtractionState::Failed | ExtractionState::Stopped);
        self.connection.execute(
            "UPDATE extractions SET state = ?2, trouble = ?3, detail = ?4, finished_at = ?5 WHERE id = ?1",
            params![
                id.0,
                state.as_str(),
                problem.map(|problem| problem.kind.as_str()),
                problem.map(|problem| problem.detail.as_str()),
                ended.then_some(now)
            ],
        )?;
        self.extraction(id)
    }

    pub fn set_extraction_source(
        &mut self,
        id: ExtractionId,
        path: &str,
        name: &str,
        parts: u32,
        packed_bytes: i64,
    ) -> StoreResult<()> {
        self.connection.execute(
            "UPDATE extractions SET path = ?2, name = ?3, parts = ?4, packed_bytes = ?5 WHERE id = ?1",
            params![id.0, path, name, parts, packed_bytes],
        )?;
        Ok(())
    }

    pub fn allow_large_extraction(&mut self, id: ExtractionId) -> StoreResult<()> {
        self.connection.execute("UPDATE extractions SET bold = 1 WHERE id = ?1", [id.0])?;
        Ok(())
    }

    pub fn finish_extraction(&mut self, id: ExtractionId, unpacked: &Unpacked) -> StoreResult<()> {
        self.connection.execute(
            "UPDATE extractions SET place = ?2, results = ?3, files = ?4, bytes = ?5, skipped = ?6, removed = ?7 \
             WHERE id = ?1",
            params![
                id.0,
                unpacked.place,
                serde_json::to_string(&unpacked.results)?,
                unpacked.files,
                unpacked.bytes,
                unpacked.skipped,
                unpacked.removed
            ],
        )?;
        Ok(())
    }

    pub fn remove_extraction(&mut self, id: ExtractionId) -> StoreResult<()> {
        match self.connection.execute("DELETE FROM extractions WHERE id = ?1", [id.0])? {
            0 => Err(StoreError::NoExtraction(id.0)),
            _ => Ok(()),
        }
    }

    pub fn recover_extractions(&mut self) -> StoreResult<Vec<ExtractionRecord>> {
        let broken = self.extractions_in(ExtractionState::Running)?;
        self.connection.execute("UPDATE extractions SET state = 'queued' WHERE state = 'running'", [])?;
        Ok(broken)
    }
}

fn read(row: &Row<'_>) -> rusqlite::Result<StoreResult<ExtractionRecord>> {
    let id: i64 = row.get(0)?;
    let state: String = row.get(6)?;
    let Some(state) = ExtractionState::parse(&state) else {
        return Ok(Err(StoreError::Damaged(format!("unknown state of extraction {id}"))));
    };
    let trouble: Option<String> = row.get(7)?;
    let detail: Option<String> = row.get(8)?;
    let results: String = row.get(10)?;
    Ok(Ok(ExtractionRecord {
        shown: Extraction {
            id: ExtractionId(id),
            download: row.get::<_, Option<i64>>(1)?.map(DownloadId),
            name: row.get(2)?,
            path: row.get(3)?,
            parts: row.get(4)?,
            packed_bytes: row.get(5)?,
            state,
            problem: trouble.map(|kind| ArchiveProblem {
                kind: ArchiveTrouble::parse(&kind).unwrap_or(ArchiveTrouble::Internal),
                detail: detail.unwrap_or_default(),
            }),
            progress: None,
            place: row.get(9)?,
            results: serde_json::from_str(&results).unwrap_or_default(),
            files: row.get(11)?,
            bytes: row.get(12)?,
            skipped: row.get(13)?,
            removed: row.get(14)?,
            created_at: row.get(15)?,
            finished_at: row.get(16)?,
        },
        folder: row.get(17)?,
        keep_parts: row.get(18)?,
        bold: row.get(19)?,
    }))
}
