use rusqlite::{OptionalExtension, Row, Transaction, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use zdd_core::{
    Activity, Category, CategoryId, CategoryPlan, Change, Download, DownloadId, Field, Options, Priority, Rule, RuleId,
    RulePlan,
};

use crate::store::{COLUMNS, Store, fetch, read};
use crate::{StoreError, StoreResult};

const MOST_ACTIVITY: i64 = 5000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrangement {
    pub name: String,
    pub directory: String,
    pub category: Option<CategoryId>,
    pub tags: Vec<String>,
    pub priority: Priority,
    pub options: Options,
}

#[derive(Debug, Clone)]
pub struct NewActivity {
    pub at: i64,
    pub download: DownloadId,
    pub name: String,
    pub because: Vec<String>,
    pub changes: Vec<Change>,
}

fn next_position(transaction: &Transaction<'_>, table: &str) -> rusqlite::Result<i64> {
    transaction.query_row(&format!("SELECT COALESCE(MAX(position), 0) + 1 FROM {table}"), [], |row| row.get(0))
}

fn read_activity(row: &Row<'_>) -> rusqlite::Result<Activity> {
    let list = |text: String| serde_json::from_str(&text).unwrap_or_default();
    Ok(Activity {
        id: row.get(0)?,
        batch: row.get(1)?,
        at: row.get(2)?,
        download: row.get::<_, Option<i64>>(3)?.map(DownloadId),
        name: row.get(4)?,
        because: list(row.get(5)?),
        changes: serde_json::from_str(&row.get::<_, String>(6)?).unwrap_or_default(),
        undone_at: row.get(7)?,
    })
}

impl Store {
    fn plans<T: DeserializeOwned>(&self, table: &str) -> StoreResult<Vec<(i64, T)>> {
        let mut statement =
            self.connection.prepare_cached(&format!("SELECT id, plan FROM {table} ORDER BY position, id"))?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
        let mut plans = Vec::new();
        for row in rows {
            let (id, text) = row?;
            match serde_json::from_str(&text) {
                Ok(plan) => plans.push((id, plan)),
                Err(error) => tracing::warn!(table, id, %error, "a saved plan could not be read"),
            }
        }
        Ok(plans)
    }

    fn save_plan(&mut self, table: &str, id: Option<i64>, plan: &impl Serialize) -> StoreResult<i64> {
        let text = serde_json::to_string(plan)?;
        let transaction = self.connection.transaction()?;
        let id = match id {
            Some(id) => {
                if transaction.execute(&format!("UPDATE {table} SET plan = ?2 WHERE id = ?1"), params![id, text])? == 0
                {
                    return Err(StoreError::NoPlan(id));
                }
                id
            }
            None => {
                let position = next_position(&transaction, table)?;
                transaction.execute(
                    &format!("INSERT INTO {table} (position, plan) VALUES (?1, ?2)"),
                    params![position, text],
                )?;
                transaction.last_insert_rowid()
            }
        };
        transaction.commit()?;
        Ok(id)
    }

    fn remove_plan(&mut self, table: &str, id: i64) -> StoreResult<()> {
        match self.connection.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id])? {
            0 => Err(StoreError::NoPlan(id)),
            _ => Ok(()),
        }
    }

    fn order_plans(&mut self, table: &str, ids: impl Iterator<Item = i64>) -> StoreResult<()> {
        let transaction = self.connection.transaction()?;
        for (position, id) in (1i64..).zip(ids) {
            transaction.execute(&format!("UPDATE {table} SET position = ?2 WHERE id = ?1"), [id, position])?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn categories(&self) -> StoreResult<Vec<Category>> {
        let plans = self.plans("categories")?;
        Ok(plans.into_iter().map(|(id, plan)| Category { id: CategoryId(id), plan }).collect())
    }

    pub fn save_category(&mut self, id: Option<CategoryId>, plan: &CategoryPlan) -> StoreResult<CategoryId> {
        self.save_plan("categories", id.map(|id| id.0), plan).map(CategoryId)
    }

    pub fn remove_category(&mut self, id: CategoryId) -> StoreResult<()> {
        self.remove_plan("categories", id.0)
    }

    pub fn order_categories(&mut self, ids: &[CategoryId]) -> StoreResult<()> {
        self.order_plans("categories", ids.iter().map(|id| id.0))
    }

    pub fn rules(&self) -> StoreResult<Vec<Rule>> {
        let plans = self.plans("rules")?;
        Ok(plans.into_iter().map(|(id, plan)| Rule { id: RuleId(id), plan }).collect())
    }

    pub fn save_rule(&mut self, id: Option<RuleId>, plan: &RulePlan) -> StoreResult<RuleId> {
        self.save_plan("rules", id.map(|id| id.0), plan).map(RuleId)
    }

    pub fn remove_rule(&mut self, id: RuleId) -> StoreResult<()> {
        self.remove_plan("rules", id.0)
    }

    pub fn order_rules(&mut self, ids: &[RuleId]) -> StoreResult<()> {
        self.order_plans("rules", ids.iter().map(|id| id.0))
    }

    pub fn arrangement(&self, id: DownloadId) -> StoreResult<Arrangement> {
        let download = self.get(id)?;
        Ok(Arrangement {
            name: download.name,
            directory: download.directory,
            category: download.category,
            tags: download.tags,
            priority: download.priority,
            options: self.options(id)?,
        })
    }

    pub fn arrange(&mut self, items: &[(DownloadId, Arrangement)]) -> StoreResult<Vec<Download>> {
        let transaction = self.connection.transaction()?;
        let mut changed = Vec::with_capacity(items.len());
        for (id, new) in items {
            let done = transaction
                .prepare_cached(
                    "UPDATE downloads SET name = ?2, directory = ?3, category_id = ?4, tags = ?5, priority = ?6, \
                     options = ?7 WHERE id = ?1",
                )?
                .execute(params![
                    id.0,
                    new.name,
                    new.directory,
                    new.category.map(|category| category.0),
                    serde_json::to_string(&new.tags)?,
                    new.priority.as_str(),
                    serde_json::to_string(&new.options)?
                ])?;
            if done == 0 {
                return Err(StoreError::NotFound(*id));
            }
            changed.push(fetch(&transaction, *id)?);
        }
        transaction.commit()?;
        Ok(changed)
    }

    pub fn by_hand(&self, id: DownloadId) -> StoreResult<Vec<Field>> {
        let text: String = self
            .connection
            .query_row("SELECT by_hand FROM downloads WHERE id = ?1", [id.0], |row| row.get(0))
            .optional()?
            .ok_or(StoreError::NotFound(id))?;
        Ok(serde_json::from_str(&text).unwrap_or_default())
    }

    pub fn note_by_hand(&mut self, id: DownloadId, fields: &[Field]) -> StoreResult<()> {
        let mut known = self.by_hand(id)?;
        let before = known.len();
        for field in fields {
            if !known.contains(field) {
                known.push(*field);
            }
        }
        if known.len() > before {
            self.connection.execute(
                "UPDATE downloads SET by_hand = ?2 WHERE id = ?1",
                params![id.0, serde_json::to_string(&known)?],
            )?;
        }
        Ok(())
    }

    pub fn is_placed(&self, id: DownloadId) -> StoreResult<bool> {
        self.connection
            .query_row("SELECT placed FROM downloads WHERE id = ?1", [id.0], |row| row.get(0))
            .optional()?
            .ok_or(StoreError::NotFound(id))
    }

    pub fn note_placed(&mut self, id: DownloadId, bytes: Option<i64>) -> StoreResult<()> {
        self.connection.execute(
            "UPDATE downloads SET placed = 1, total_bytes = COALESCE(?2, total_bytes) WHERE id = ?1",
            params![id.0, bytes],
        )?;
        Ok(())
    }

    pub fn add_activity(&mut self, entries: &[NewActivity]) -> StoreResult<Vec<Activity>> {
        let transaction = self.connection.transaction()?;
        let batch: i64 = transaction.query_row("SELECT COALESCE(MAX(batch), 0) + 1 FROM activity", [], |r| r.get(0))?;
        let mut added = Vec::with_capacity(entries.len());
        for entry in entries {
            transaction
                .prepare_cached(
                    "INSERT INTO activity (batch, at, download_id, name, because, changes) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )?
                .execute(params![
                    batch,
                    entry.at,
                    entry.download.0,
                    entry.name,
                    serde_json::to_string(&entry.because)?,
                    serde_json::to_string(&entry.changes)?
                ])?;
            added.push(Activity {
                id: transaction.last_insert_rowid(),
                at: entry.at,
                batch,
                download: Some(entry.download),
                name: entry.name.clone(),
                because: entry.because.clone(),
                changes: entry.changes.clone(),
                undone_at: None,
            });
        }
        transaction.execute(
            "DELETE FROM activity WHERE id <= (SELECT COALESCE(MAX(id), 0) - ?1 FROM activity)",
            [MOST_ACTIVITY],
        )?;
        transaction.commit()?;
        Ok(added)
    }

    pub fn activity(&self, most: u32) -> StoreResult<Vec<Activity>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, batch, at, download_id, name, because, changes, undone_at FROM activity ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([most], read_activity)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn activity_of(&self, download: DownloadId) -> StoreResult<Vec<Activity>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, batch, at, download_id, name, because, changes, undone_at FROM activity WHERE download_id = ?1 \
             ORDER BY id DESC LIMIT 20",
        )?;
        let rows = statement.query_map([download.0], read_activity)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn activity_in(&self, batch: i64) -> StoreResult<Vec<Activity>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, batch, at, download_id, name, because, changes, undone_at FROM activity WHERE batch = ?1 \
             AND undone_at IS NULL ORDER BY id DESC",
        )?;
        let rows = statement.query_map([batch], read_activity)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn activity_undone(&mut self, id: i64, now: i64) -> StoreResult<()> {
        self.connection.execute("UPDATE activity SET undone_at = ?2 WHERE id = ?1", [id, now])?;
        Ok(())
    }

    pub fn clear_activity(&mut self) -> StoreResult<()> {
        self.connection.execute("DELETE FROM activity", [])?;
        Ok(())
    }

    pub fn hide(&mut self, ids: &[DownloadId], with_files: bool, now: i64) -> StoreResult<Vec<DownloadId>> {
        let transaction = self.connection.transaction()?;
        let mut hidden = Vec::new();
        for id in ids {
            let done = transaction
                .prepare_cached(
                    "UPDATE downloads SET removed_at = ?2, remove_files = ?3 WHERE id = ?1 AND removed_at IS NULL",
                )?
                .execute(params![id.0, now, with_files])?;
            if done > 0 {
                hidden.push(*id);
            }
        }
        transaction.commit()?;
        Ok(hidden)
    }

    pub fn unhide(&mut self, ids: &[DownloadId]) -> StoreResult<Vec<Download>> {
        let transaction = self.connection.transaction()?;
        let mut back = Vec::new();
        for id in ids {
            let done = transaction.execute(
                "UPDATE downloads SET removed_at = NULL, remove_files = 0 WHERE id = ?1 AND removed_at IS NOT NULL",
                [id.0],
            )?;
            if done > 0 {
                back.push(fetch(&transaction, *id)?);
            }
        }
        transaction.commit()?;
        Ok(back)
    }

    pub fn is_hidden(&self, id: DownloadId) -> StoreResult<bool> {
        let hidden = self
            .connection
            .query_row("SELECT removed_at IS NOT NULL FROM downloads WHERE id = ?1", [id.0], |row| row.get(0))
            .optional()?;
        Ok(hidden.unwrap_or(false))
    }

    pub fn hidden_until(&self, latest: i64) -> StoreResult<Vec<(Download, bool)>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS}, remove_files FROM downloads WHERE removed_at <= ?1 ORDER BY id"
        ))?;
        let rows = statement.query_map([latest], |row| Ok((read(row)?, row.get::<_, bool>("remove_files")?)))?;
        rows.map(|row| row.map_err(StoreError::from).and_then(|(download, files)| Ok((download?, files)))).collect()
    }

    pub fn same_file(&self, id: DownloadId, name: &str, bytes: i64) -> StoreResult<Vec<Download>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM downloads WHERE total_bytes = ?2 AND id <> ?1 AND removed_at IS NULL \
             AND kind <> 'torrent' ORDER BY id"
        ))?;
        let rows = statement.query_map(params![id.0, bytes], read)?;
        let found: Vec<Download> =
            rows.map(|row| row.map_err(StoreError::from).and_then(|parsed| parsed)).collect::<StoreResult<_>>()?;
        let wanted = plain_name(name);
        Ok(found.into_iter().filter(|other| plain_name(&other.name) == wanted).collect())
    }
}

fn plain_name(name: &str) -> String {
    let (stem, ending) = zdd_core::file_name::split_extension(name);
    let stem = stem
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .filter(|(_, number)| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(stem, |(before, _)| before);
    format!("{}.{}", stem.to_lowercase(), ending.to_lowercase())
}
