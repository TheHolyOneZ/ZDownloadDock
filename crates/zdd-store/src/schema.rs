use rusqlite::{Connection, TransactionBehavior};

use crate::{StoreError, StoreResult};

const MIGRATIONS: [&str; 6] = [
    include_str!("migrations/0001_start.sql"),
    include_str!("migrations/0002_web.sql"),
    include_str!("migrations/0003_history.sql"),
    include_str!("migrations/0004_torrents.sql"),
    include_str!("migrations/0005_archives.sql"),
    include_str!("migrations/0006_order.sql"),
];

pub(crate) fn prepare(connection: &mut Connection) -> StoreResult<()> {
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    connection.pragma_update(None, "foreign_keys", true)?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    check(connection)?;
    migrate(connection)
}

fn check(connection: &Connection) -> StoreResult<()> {
    let report: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if report == "ok" { Ok(()) } else { Err(StoreError::Damaged(report)) }
}

fn migrate(connection: &mut Connection) -> StoreResult<()> {
    let known = MIGRATIONS.len() as i64;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found: i64 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if found > known {
        return Err(StoreError::TooNew { found, known });
    }
    for (index, script) in MIGRATIONS.iter().enumerate().skip(found.max(0) as usize) {
        transaction.execute_batch(script)?;
        transaction.pragma_update(None, "user_version", index as i64 + 1)?;
        tracing::info!(version = index + 1, "database updated");
    }
    transaction.commit()?;
    Ok(())
}
