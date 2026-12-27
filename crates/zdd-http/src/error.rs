use std::io;

use zdd_core::{Failure, FailureKind};

#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    #[error("{0}")]
    BadLink(String),
    #[error("the connection failed: {0}")]
    Network(String),
    #[error("the server sent nothing for {0} seconds")]
    Silent(u64),
    #[error("the server answered {0}")]
    Status(u16),
    #[error("the server did not accept the login")]
    Login,
    #[error("the server refused: {0}")]
    Refused(String),
    #[error("{0}")]
    ServerUnknown(String),
    #[error("{0}")]
    ServerChanged(String),
    #[error("the server could not prove who it is: {0}")]
    Certificate(String),
    #[error("the checksum should be {wanted} but is {found}")]
    Checksum { wanted: String, found: String },
    #[error("the server asked to wait")]
    Busy { seconds: Option<u64>, status: u16 },
    #[error("the file on the server is not the one this download started with")]
    Changed,
    #[error("the server sent an answer that makes no sense: {0}")]
    Nonsense(&'static str),
    #[error("the file could not be written: {0}")]
    Disk(#[from] DiskError),
    #[error("{0}")]
    Twin(String),
    #[error("{0}")]
    Stream(String),
    #[error("the relay did not help: {0}")]
    Relay(String),
    #[error("progress could not be saved: {0}")]
    Ledger(String),
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct DiskError(pub io::Error);

impl From<io::Error> for DiskError {
    fn from(error: io::Error) -> Self {
        Self(error)
    }
}

impl TransferError {
    pub fn network(error: impl std::fmt::Display) -> Self {
        Self::Network(error.to_string())
    }

    pub(crate) fn is_lost_connection(&self) -> bool {
        matches!(self, Self::Network(_) | Self::Silent(_))
    }

    pub fn is_temporary(&self) -> bool {
        match self {
            Self::Network(_) | Self::Silent(_) | Self::Busy { .. } => true,
            Self::Status(status) => matches!(status, 408 | 425 | 500 | 502 | 504),
            _ => false,
        }
    }

    pub fn failure(&self) -> Failure {
        let kind = match self {
            Self::BadLink(_) => FailureKind::BadLink,
            Self::Network(_) | Self::Silent(_) | Self::Relay(_) => FailureKind::Network,
            Self::Status(401) | Self::Login => FailureKind::LoginNeeded,
            Self::Status(407) => FailureKind::ProxyLogin,
            Self::Status(403) => FailureKind::AccessDenied,
            Self::Status(404) => FailureKind::NotFound,
            Self::Status(410) => FailureKind::LinkExpired,
            Self::ServerUnknown(_) => FailureKind::ServerUnknown,
            Self::ServerChanged(_) => FailureKind::ServerChanged,
            Self::Certificate(_) => FailureKind::Certificate,
            Self::Checksum { .. } => FailureKind::Checksum,
            Self::Status(_) | Self::Busy { .. } | Self::Nonsense(_) | Self::Refused(_) => FailureKind::Server,
            Self::Changed => FailureKind::ChangedOnServer,
            Self::Disk(DiskError(error)) => match error.kind() {
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => FailureKind::DiskFull,
                _ => FailureKind::Disk,
            },
            Self::Twin(_) => FailureKind::Duplicate,
            Self::Stream(_) => FailureKind::Stream,
            Self::Ledger(_) => FailureKind::Internal,
        };
        Failure { kind, detail: self.to_string() }
    }
}
