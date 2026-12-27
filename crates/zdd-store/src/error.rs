use zdd_core::{DownloadId, InvalidTransition};

pub type StoreResult<T> = Result<T, StoreError>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the database could not be read or written")]
    Database(#[from] rusqlite::Error),
    #[error(
        "the database was written by a newer version of ZDownloadDock (schema {found}, this version knows {known})"
    )]
    TooNew { found: i64, known: i64 },
    #[error("the database is damaged: {0}")]
    Damaged(String),
    #[error("there is no download {0}")]
    NotFound(DownloadId),
    #[error("there is no extraction {0}")]
    NoExtraction(i64),
    #[error("there is no entry {0}")]
    NoPlan(i64),
    #[error(transparent)]
    Transition(#[from] InvalidTransition),
    #[error("settings could not be saved")]
    Settings(#[from] serde_json::Error),
}
