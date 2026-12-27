use serde::{Deserialize, Serialize};
use zdd_store::StoreError;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    NotFound,
    NotPossibleNow,
    DatabaseTooNew,
    DatabaseDamaged,
    Database,
    Folder,
    Input,
    Network,
    AlreadyRunning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[error("{message}")]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl From<StoreError> for AppError {
    fn from(error: StoreError) -> Self {
        let code = match &error {
            StoreError::NotFound(_) | StoreError::NoExtraction(_) | StoreError::NoPlan(_) => ErrorCode::NotFound,
            StoreError::Transition(_) => ErrorCode::NotPossibleNow,
            StoreError::TooNew { .. } => ErrorCode::DatabaseTooNew,
            StoreError::Damaged(_) => ErrorCode::DatabaseDamaged,
            StoreError::Database(_) | StoreError::Settings(_) => ErrorCode::Database,
        };
        tracing::error!(?error, "storage problem");
        Self::new(code, error.to_string())
    }
}
