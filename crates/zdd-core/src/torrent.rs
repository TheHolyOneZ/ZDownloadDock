use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Encryption {
    Off,
    #[default]
    Prefer,
    Require,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TorrentSettings {
    pub port: u16,
    pub upload_limit: Option<i64>,
    pub ratio_percent: Option<u32>,
    pub seed_minutes: Option<u32>,
    pub connections: u32,
    pub find_peers: bool,
    pub local_peers: bool,
    pub open_port: bool,
    pub encryption: Encryption,
}

impl Default for TorrentSettings {
    fn default() -> Self {
        Self {
            port: 0,
            upload_limit: None,
            ratio_percent: Some(100),
            seed_minutes: None,
            connections: 300,
            find_peers: true,
            local_peers: true,
            open_port: true,
            encryption: Encryption::default(),
        }
    }
}

impl TorrentSettings {
    pub(crate) fn checked(mut self) -> Self {
        self.upload_limit = self.upload_limit.filter(|limit| *limit > 0);
        self.connections = self.connections.clamp(10, 5000);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TorrentFile {
    pub path: String,
    pub size: i64,
    pub done: i64,
    pub priority: u8,
}
