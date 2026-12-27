use serde::{Deserialize, Serialize};

use crate::{ApiSettings, ArchiveSettings, Schedule, SystemSettings, TorrentSettings, Webhook};

const MOST_WEBHOOKS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ClipboardWatch {
    #[default]
    Off,
    Ask,
    Add,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ProxyKind {
    #[default]
    None,
    Http,
    Socks5,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ProxySettings {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    pub user: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub appearance: Appearance,
    pub reduce_motion: bool,
    pub download_directory: Option<String>,
    pub simultaneous_downloads: u32,
    pub connections_per_download: u32,
    pub speed_limit: Option<i64>,
    pub retries: u32,
    pub longest_wait_seconds: u32,
    pub user_agent: Option<String>,
    pub proxy: ProxySettings,
    pub schedule: Schedule,
    pub networks: NetworkSettings,
    pub relay: RelaySettings,
    pub torrents: TorrentSettings,
    pub archives: ArchiveSettings,
    pub ask_twice: bool,
    pub ask_folder: bool,
    pub wide_rail: bool,
    pub clipboard: ClipboardWatch,
    pub system: SystemSettings,
    pub api: ApiSettings,
    pub webhooks: Vec<Webhook>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum NetworkRole {
    Preferred,
    Normal,
    Backup,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct NetworkRule {
    pub key: String,
    pub role: Option<NetworkRole>,
    pub speed_limit: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct NetworkSettings {
    pub several: bool,
    pub rules: Vec<NetworkRule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RelayUse {
    Never,
    #[default]
    WhenNeeded,
    Always,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct RelaySettings {
    pub site: Option<String>,
    pub when: RelayUse,
}

impl NetworkSettings {
    pub fn rule(&self, key: &str) -> Option<&NetworkRule> {
        self.rules.iter().find(|rule| rule.key == key)
    }

    fn checked(mut self) -> Self {
        for rule in &mut self.rules {
            rule.speed_limit = rule.speed_limit.filter(|limit| *limit > 0);
        }
        self.rules.retain(|rule| !rule.key.is_empty() && (rule.role.is_some() || rule.speed_limit.is_some()));
        self.rules.dedup_by(|a, b| a.key == b.key);
        self
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            reduce_motion: false,
            download_directory: None,
            simultaneous_downloads: 4,
            connections_per_download: 8,
            speed_limit: None,
            retries: 20,
            longest_wait_seconds: 60,
            user_agent: None,
            proxy: ProxySettings::default(),
            schedule: Schedule::default(),
            networks: NetworkSettings::default(),
            relay: RelaySettings::default(),
            torrents: TorrentSettings::default(),
            archives: ArchiveSettings::default(),
            ask_twice: true,
            ask_folder: false,
            wide_rail: false,
            clipboard: ClipboardWatch::Off,
            system: SystemSettings::default(),
            api: ApiSettings::default(),
            webhooks: Vec::new(),
        }
    }
}

impl ProxySettings {
    pub fn is_incomplete(&self) -> bool {
        self.kind != ProxyKind::None && (self.host.is_empty() || self.port == 0)
    }
}

impl Settings {
    pub fn checked(mut self) -> Self {
        self.simultaneous_downloads = self.simultaneous_downloads.clamp(1, 50);
        self.connections_per_download = self.connections_per_download.clamp(1, 32);
        self.speed_limit = self.speed_limit.filter(|limit| *limit > 0);
        self.retries = self.retries.min(1000);
        self.longest_wait_seconds = self.longest_wait_seconds.clamp(1, 3600);
        self.user_agent = self
            .user_agent
            .map(|agent| agent.trim().to_owned())
            .filter(|agent| !agent.is_empty() && agent.bytes().all(|byte| (32..127).contains(&byte)));
        self.proxy.host = self.proxy.host.trim().to_owned();
        self.schedule = self.schedule.checked();
        self.networks = self.networks.checked();
        self.torrents = self.torrents.checked();
        self.archives = self.archives.checked();
        self.download_directory = self.download_directory.filter(|path| !path.trim().is_empty());
        self.webhooks.truncate(MOST_WEBHOOKS);
        self
    }
}
