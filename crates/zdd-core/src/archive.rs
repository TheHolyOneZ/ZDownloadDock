use serde::{Deserialize, Serialize};

use crate::DownloadId;
use crate::download::text_enum;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(transparent)]
pub struct ExtractionId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum OwnFolder {
    #[default]
    Auto,
    Always,
    Never,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ArchiveSettings {
    pub automatic: bool,
    pub place: Option<String>,
    pub own_folder: OwnFolder,
    pub remove_after: bool,
    pub at_once: u32,
}

impl Default for ArchiveSettings {
    fn default() -> Self {
        Self { automatic: false, place: None, own_folder: OwnFolder::Auto, remove_after: false, at_once: 1 }
    }
}

impl ArchiveSettings {
    pub(crate) fn checked(mut self) -> Self {
        self.at_once = self.at_once.clamp(1, 4);
        self.place = self.place.filter(|place| !place.trim().is_empty());
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ExtractionState {
    Waiting,
    Queued,
    Running,
    Done,
    Failed,
    Stopped,
}

text_enum!(ExtractionState {
    Waiting => "waiting",
    Queued => "queued",
    Running => "running",
    Done => "done",
    Failed => "failed",
    Stopped => "stopped",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ArchiveTrouble {
    NeedsPassword,
    WrongPassword,
    MissingPart,
    Damaged,
    Unsupported,
    Dangerous,
    Suspicious,
    NoRoom,
    Disk,
    Gone,
    Internal,
}

text_enum!(ArchiveTrouble {
    NeedsPassword => "needs_password",
    WrongPassword => "wrong_password",
    MissingPart => "missing_part",
    Damaged => "damaged",
    Unsupported => "unsupported",
    Dangerous => "dangerous",
    Suspicious => "suspicious",
    NoRoom => "no_room",
    Disk => "disk",
    Gone => "gone",
    Internal => "internal",
});

impl ArchiveTrouble {
    pub const fn is_about_password(self) -> bool {
        matches!(self, Self::NeedsPassword | Self::WrongPassword)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
#[error("{detail}")]
pub struct ArchiveProblem {
    pub kind: ArchiveTrouble,
    pub detail: String,
}

impl ArchiveProblem {
    pub fn new(kind: ArchiveTrouble, detail: impl Into<String>) -> Self {
        Self { kind, detail: detail.into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ExtractionProgress {
    pub done: i64,
    pub total: Option<i64>,
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Extraction {
    pub id: ExtractionId,
    pub download: Option<DownloadId>,
    pub name: String,
    pub path: String,
    pub parts: u32,
    pub packed_bytes: i64,
    pub state: ExtractionState,
    pub problem: Option<ArchiveProblem>,
    pub progress: Option<ExtractionProgress>,
    pub place: Option<String>,
    pub results: Vec<String>,
    pub files: i64,
    pub bytes: i64,
    pub skipped: i64,
    pub removed: bool,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}
