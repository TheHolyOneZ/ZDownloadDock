use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use zdd_core::{RelaySettings, RelayUse, Settings};
use zdd_http::{Relay, RelayLine};

use crate::access::blocking;
use crate::engine::{AppEvent, Engine};
use crate::{AppError, AppResult, ErrorCode};

const KEY: &str = "relay";
const PATIENCE: Duration = Duration::from_secs(12);
const TELL_AGAIN: i64 = 15 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct RelayCheck {
    pub key: String,
    pub problem: Option<String>,
}

impl Engine {
    fn relay_line(&self) -> Option<RelayLine> {
        RelayLine::parse(&self.passwords.read(KEY)?)
    }

    fn relay_with(&self, settings: &Settings, always: bool) -> Option<Relay> {
        settings.relay.site.as_ref()?;
        let line = self.relay_line()?;
        Relay::new(&line, self.proxy(&settings.proxy), always)
            .inspect_err(|error| tracing::warn!(%error, "the relay cannot be used"))
            .ok()
    }

    pub(crate) fn relay_for(&self, settings: &Settings, wish: Option<bool>) -> Option<Relay> {
        let always = match (wish, settings.relay.when) {
            (Some(false), _) | (None, RelayUse::Never) => return None,
            (Some(true), _) | (None, RelayUse::Always) => true,
            (None, RelayUse::WhenNeeded) => false,
        };
        self.relay_with(settings, always)
    }

    pub(crate) fn relay_failed(&self, why: &str) {
        tracing::warn!(why, "a download goes on without the relay");
        let now = self.clock.now();
        if now.saturating_sub(self.relay_told.load(Ordering::Relaxed)) > TELL_AGAIN {
            self.relay_told.store(now, Ordering::Relaxed);
            let detail = "Downloads go on without it. Check it under Settings, Network.".into();
            self.emit(AppEvent::Notice { title: "Your relay does not answer".into(), detail });
        }
    }

    pub async fn save_relay(self: &Arc<Self>, line: String) -> AppResult<bool> {
        let engine = Arc::clone(self);
        blocking(move || {
            let mut settings = engine.settings()?;
            if line.trim().is_empty() {
                engine.passwords.forget(KEY);
                settings.relay = RelaySettings::default();
                engine.save_settings(settings)?;
                return Ok(true);
            }
            let line = RelayLine::parse(&line).ok_or_else(|| {
                let why = "This is not the line of a relay. It begins with zddrelay:// and is shown by “zdd relay”.";
                AppError::new(ErrorCode::Input, why)
            })?;
            let kept = engine.passwords.keep(KEY, &line.text());
            settings.relay.site = Some(line.host);
            engine.relay_told.store(i64::MIN, Ordering::Relaxed);
            engine.save_settings(settings)?;
            Ok(kept)
        })
        .await
    }

    pub async fn check_relay(self: &Arc<Self>) -> AppResult<Vec<RelayCheck>> {
        let engine = Arc::clone(self);
        let relay = blocking(move || Ok(engine.relay_with(&engine.settings()?, true))).await?;
        let relay = relay.ok_or_else(|| {
            AppError::new(ErrorCode::NotPossibleNow, "The line of the relay is missing. Paste it again.")
        })?;
        let mut checks = tokio::task::JoinSet::new();
        for (place, lane) in self.networks.lanes.usable(None).into_iter().enumerate() {
            let relay = relay.clone();
            checks.spawn(async move {
                let answer = tokio::time::timeout(PATIENCE, relay.hello(&lane)).await;
                let problem = match answer {
                    Ok(Ok(_)) => None,
                    Ok(Err(error)) => Some(error.to_string()),
                    Err(_) => Some("There was no answer in time.".into()),
                };
                (place, RelayCheck { key: lane.key.clone(), problem })
            });
        }
        let mut found = checks.join_all().await;
        found.sort_by_key(|(place, _)| *place);
        Ok(found.into_iter().map(|(_, check)| check).collect())
    }
}
