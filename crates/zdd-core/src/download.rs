use std::fmt;

use serde::{Deserialize, Serialize};

use crate::CategoryId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(transparent)]
pub struct DownloadId(pub i64);

impl fmt::Display for DownloadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

macro_rules! text_enum {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            pub fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

pub(crate) use text_enum;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum DownloadKind {
    Http,
    Ftp,
    Sftp,
    Torrent,
    Stream,
}

text_enum!(DownloadKind { Http => "http", Ftp => "ftp", Sftp => "sftp", Torrent => "torrent", Stream => "stream" });

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Connecting,
    Active,
    Paused,
    Verifying,
    Seeding,
    Completed,
    Failed,
}

text_enum!(Status {
    Queued => "queued",
    Connecting => "connecting",
    Active => "active",
    Paused => "paused",
    Verifying => "verifying",
    Seeding => "seeding",
    Completed => "completed",
    Failed => "failed",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a download cannot go from {} to {}", .from.as_str(), .to.as_str())]
pub struct InvalidTransition {
    pub from: Status,
    pub to: Status,
}

impl Status {
    pub const fn is_running(self) -> bool {
        matches!(self, Self::Connecting | Self::Active | Self::Verifying | Self::Seeding)
    }

    pub const fn can_pause(self) -> bool {
        matches!(self, Self::Queued | Self::Connecting | Self::Active)
    }

    pub const fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed)
    }

    pub const fn can_become(self, next: Self) -> bool {
        use Status::{Active, Completed, Connecting, Failed, Paused, Queued, Seeding, Verifying};
        match self {
            Queued => matches!(next, Connecting | Paused | Failed),
            Connecting => matches!(next, Active | Verifying | Queued | Paused | Failed),
            Active => matches!(next, Connecting | Verifying | Queued | Paused | Failed),
            Paused => matches!(next, Queued),
            Verifying => matches!(next, Seeding | Completed | Queued | Paused | Failed),
            Seeding => matches!(next, Active | Completed | Verifying | Paused | Queued | Failed),
            Completed => matches!(next, Queued | Seeding | Verifying),
            Failed => matches!(next, Queued),
        }
    }

    pub const fn advance(self, next: Self) -> Result<Self, InvalidTransition> {
        if self.can_become(next) { Ok(next) } else { Err(InvalidTransition { from: self, to: next }) }
    }

    pub const fn after_restart(self) -> Self {
        match self {
            Self::Connecting | Self::Active | Self::Verifying | Self::Seeding => Self::Queued,
            other => other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Low,
    #[default]
    Normal,
    High,
}

text_enum!(Priority { Low => "low", Normal => "normal", High => "high" });

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Network,
    NotFound,
    AccessDenied,
    LoginNeeded,
    LinkExpired,
    ChangedOnServer,
    DiskFull,
    Disk,
    Checksum,
    BadLink,
    Server,
    ServerUnknown,
    ServerChanged,
    Certificate,
    ProxyLogin,
    Duplicate,
    Stream,
    Internal,
}

text_enum!(FailureKind {
    Network => "network",
    NotFound => "not_found",
    AccessDenied => "access_denied",
    LoginNeeded => "login_needed",
    LinkExpired => "link_expired",
    ChangedOnServer => "changed_on_server",
    DiskFull => "disk_full",
    Disk => "disk",
    Checksum => "checksum",
    BadLink => "bad_link",
    Server => "server",
    ServerUnknown => "server_unknown",
    ServerChanged => "server_changed",
    Certificate => "certificate",
    ProxyLogin => "proxy_login",
    Duplicate => "duplicate",
    Stream => "stream",
    Internal => "internal",
});

impl FailureKind {
    pub const fn worth_retrying(self) -> bool {
        matches!(self, Self::Network | Self::Server)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub kind: FailureKind,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: DownloadId,
    pub kind: DownloadKind,
    pub url: String,
    pub name: String,
    pub directory: String,
    pub status: Status,
    pub priority: Priority,
    pub position: i64,
    pub total_bytes: Option<i64>,
    pub done_bytes: i64,
    pub favorite: bool,
    pub category: Option<CategoryId>,
    pub tags: Vec<String>,
    pub failure: Option<Failure>,
    pub start_at: Option<i64>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub asks_place: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerFacts {
    pub total_bytes: Option<i64>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub accepts_ranges: Option<bool>,
}
