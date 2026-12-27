use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SystemSettings {
    pub tray: bool,
    pub keep_running: bool,
    pub notify_finished: bool,
    pub notify_problems: bool,
    pub keep_awake: bool,
    pub look_for_updates: bool,
}

impl Default for SystemSettings {
    fn default() -> Self {
        Self {
            tray: true,
            keep_running: true,
            notify_finished: true,
            notify_problems: true,
            keep_awake: true,
            look_for_updates: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ApiSettings {
    pub enabled: bool,
    pub port: u16,
}

impl Default for ApiSettings {
    fn default() -> Self {
        Self { enabled: false, port: 8990 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum HookEvent {
    Added,
    Finished,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Webhook {
    pub id: String,
    pub site: String,
    pub events: Vec<HookEvent>,
}
