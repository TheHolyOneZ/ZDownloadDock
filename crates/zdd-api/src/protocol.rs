use serde::{Deserialize, Serialize};
use serde_json::Value;
use zdd_app::{AppError, AppEvent, Expected, Wishes};
use zdd_core::DownloadId;

pub(crate) const LONGEST_LINE: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "call", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Call {
    Hello {
        #[serde(default)]
        browser: bool,
    },
    List,
    Get {
        id: DownloadId,
    },
    Add {
        links: String,
        #[serde(default)]
        wishes: Wishes,
    },
    TakeOver {
        link: String,
        #[serde(default)]
        expected: Expected,
        #[serde(default)]
        wishes: Wishes,
        #[serde(default)]
        hold: bool,
    },
    Begin {
        id: DownloadId,
    },
    Pause {
        ids: Vec<DownloadId>,
    },
    Resume {
        ids: Vec<DownloadId>,
    },
    Remove {
        ids: Vec<DownloadId>,
        #[serde(default)]
        with_files: bool,
    },
    Categories,
    Token {
        #[serde(default)]
        renew: bool,
    },
    Show,
    Watch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    #[serde(rename = "ticket")]
    pub id: u64,
    #[serde(flatten)]
    pub call: Call,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Answer { id: u64, value: Value },
    Problem { id: u64, error: AppError },
    Event { event: Box<AppEvent> },
    Missed { events: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub name: String,
    pub version: String,
    pub window: bool,
}
