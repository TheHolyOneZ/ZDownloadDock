use std::collections::HashMap;
use std::fmt::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tokio::sync::Semaphore;
use url::Url;
use zdd_core::{Download, DownloadId, DownloadKind, Header, HookEvent, Options, Priority, Settings, Status, Webhook};
use zdd_http::post;

use crate::access::blocking;
use crate::engine::Engine;
use crate::{AppError, AppResult, ErrorCode};

const MOST: usize = 20;
const AT_ONCE: usize = 6;
const MOST_WAITING: usize = 500;
const LONGEST_ADDRESS: usize = 2000;
const LONGEST_ANSWER: usize = 2000;
const PATIENCE: Duration = Duration::from_secs(15);
const PAUSES: [u64; 3] = [1, 5, 30];

pub(crate) struct Hooks {
    turns: Arc<Semaphore>,
    waiting: AtomicUsize,
    reports: Mutex<HashMap<String, HookReport>>,
}

impl Default for Hooks {
    fn default() -> Self {
        Self { turns: Arc::new(Semaphore::new(AT_ONCE)), waiting: AtomicUsize::new(0), reports: Mutex::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct HookReport {
    pub id: String,
    pub at: i64,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct HookSecrets {
    pub address: String,
    pub secret: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SavedHook {
    pub id: String,
    pub kept: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Told<'a> {
    event: HookEvent,
    at: i64,
    test: bool,
    text: &'a str,
    download: serde_json::Value,
}

enum Trouble {
    Passing(String),
    Lasting(String),
}

fn key_of(id: &str) -> String {
    format!("webhook {id}")
}

fn example(now: i64) -> Download {
    Download {
        id: DownloadId(0),
        kind: DownloadKind::Http,
        url: "https://example.org/example.zip".into(),
        name: "example.zip".into(),
        directory: String::new(),
        status: Status::Completed,
        priority: Priority::Normal,
        position: 0,
        total_bytes: Some(12_500_000),
        done_bytes: 12_500_000,
        favorite: false,
        category: None,
        tags: Vec::new(),
        failure: None,
        start_at: None,
        created_at: now,
        started_at: Some(now),
        finished_at: Some(now),
        asks_place: false,
    }
}

fn readable(bytes: i64) -> String {
    let mut amount = bytes.max(0) as f64;
    let mut unit = 0;
    while amount >= 999.5 && unit < 4 {
        amount /= 1000.0;
        unit += 1;
    }
    let digits = if unit == 0 || amount >= 99.95 { 0 } else { 1 };
    format!("{amount:.digits$} {}", ["B", "kB", "MB", "GB", "TB"][unit])
}

fn sentence(event: HookEvent, download: &Download) -> String {
    let name = &download.name;
    match event {
        HookEvent::Added => format!("{name} was added"),
        HookEvent::Failed => {
            let why = download.failure.as_ref().map_or("", |failure| failure.detail.as_str());
            if why.is_empty() { format!("{name} failed") } else { format!("{name} failed: {why}") }
        }
        HookEvent::Finished => match download.total_bytes {
            Some(bytes) => format!("{name} is finished ({})", readable(bytes)),
            None => format!("{name} is finished"),
        },
    }
}

fn is_host(address: &Url, name: &str) -> bool {
    address.host_str().is_some_and(|host| host == name || host.ends_with(&format!(".{name}")))
}

pub fn hook_message(address: &Url, event: HookEvent, download: &Download, at: i64, test: bool) -> Vec<u8> {
    let text = sentence(event, download);
    let text = if test { format!("Test from ZDownloadDock: {text}") } else { text };
    let body = if is_host(address, "discord.com") || is_host(address, "discordapp.com") {
        serde_json::json!({ "content": text.chars().take(1900).collect::<String>(), "allowed_mentions": { "parse": [] } })
    } else if is_host(address, "slack.com") {
        let safe = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        serde_json::json!({ "text": safe })
    } else {
        let site = Url::parse(&download.url).ok().and_then(|link| link.host_str().map(str::to_owned));
        let download = serde_json::json!({
            "id": download.id,
            "name": download.name,
            "kind": download.kind,
            "status": download.status,
            "site": site,
            "folder": download.directory,
            "bytes": download.total_bytes,
            "tags": download.tags,
            "failure": download.failure,
        });
        let told = Told { event, at, test, text: &text, download };
        serde_json::to_value(told).unwrap_or_default()
    };
    body.to_string().into_bytes()
}

fn signature(secret: &str, at: i64, body: &[u8]) -> String {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else { return String::new() };
    mac.update(format!("{at}.").as_bytes());
    mac.update(body);
    mac.finalize().into_bytes().iter().fold(String::from("sha256="), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

fn random(bytes: usize) -> AppResult<String> {
    let mut data = vec![0; bytes];
    getrandom::fill(&mut data).map_err(|error| AppError::new(ErrorCode::NotPossibleNow, error.to_string()))?;
    Ok(data.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    }))
}

fn read_address(text: &str) -> AppResult<Url> {
    let wrong = |why: &str| AppError::new(ErrorCode::Input, why);
    let text = text.trim();
    let address = Url::parse(text).ok().filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host());
    let address = address.filter(|_| text.len() <= LONGEST_ADDRESS);
    let address = address.ok_or_else(|| wrong("Write a full address that begins with https:// or http://."))?;
    if !address.username().is_empty() || address.password().is_some() {
        return Err(wrong("The address must not contain a user name or a password."));
    }
    Ok(address)
}

impl Engine {
    pub async fn save_webhook(
        self: &Arc<Self>,
        id: Option<String>,
        address: String,
        mut events: Vec<HookEvent>,
    ) -> AppResult<SavedHook> {
        let address = read_address(&address)?;
        events.dedup();
        let engine = Arc::clone(self);
        blocking(move || {
            let mut settings = engine.settings()?;
            let known = id.filter(|id| settings.webhooks.iter().any(|hook| hook.id == *id));
            if known.is_none() && settings.webhooks.len() >= MOST {
                return Err(AppError::new(ErrorCode::Input, format!("There can be {MOST} webhooks at most.")));
            }
            let id = known.map_or_else(|| random(8), Ok)?;
            let secret = match engine.hook_secrets_now(&id) {
                Some(kept) => kept.secret,
                None => random(24)?,
            };
            let site = address.host_str().unwrap_or_default().to_owned();
            let secrets = HookSecrets { address: address.to_string(), secret };
            let text = serde_json::to_string(&secrets).unwrap_or_default();
            let kept = engine.passwords.keep(&key_of(&id), &text);
            engine.hook_reports_now().remove(&id);
            let hook = Webhook { id: id.clone(), site, events };
            match settings.webhooks.iter_mut().find(|known| known.id == hook.id) {
                Some(known) => *known = hook,
                None => settings.webhooks.push(hook),
            }
            engine.save_settings(settings)?;
            Ok(SavedHook { id, kept })
        })
        .await
    }

    pub async fn remove_webhook(self: &Arc<Self>, id: String) -> AppResult<Settings> {
        let engine = Arc::clone(self);
        blocking(move || {
            let mut settings = engine.settings()?;
            settings.webhooks.retain(|hook| hook.id != id);
            engine.passwords.forget(&key_of(&id));
            engine.hook_reports_now().remove(&id);
            engine.save_settings(settings)
        })
        .await
    }

    pub async fn webhook_secrets(self: &Arc<Self>, id: String) -> AppResult<Option<HookSecrets>> {
        let engine = Arc::clone(self);
        blocking(move || Ok(engine.hook_secrets_now(&id))).await
    }

    pub fn webhook_reports(&self) -> Vec<HookReport> {
        self.hook_reports_now().values().cloned().collect()
    }

    pub async fn try_webhook(self: &Arc<Self>, id: String) -> AppResult<HookReport> {
        let now = self.clock.now();
        let example = example(now);
        let problem = match self.tell_hook(&id, HookEvent::Finished, &example, true).await {
            Ok(()) => None,
            Err(Trouble::Passing(why) | Trouble::Lasting(why)) => Some(why),
        };
        Ok(self.note_hook(&id, problem))
    }

    pub(crate) fn call_out(self: &Arc<Self>, event: HookEvent, download: &Download) {
        let Ok(settings) = self.settings() else { return };
        for hook in settings.webhooks.into_iter().filter(|hook| hook.events.contains(&event)) {
            if self.hooks.waiting.fetch_add(1, Ordering::Relaxed) >= MOST_WAITING {
                self.hooks.waiting.fetch_sub(1, Ordering::Relaxed);
                self.note_hook(&hook.id, Some("Too much happened at once. Some messages were left out.".into()));
                continue;
            }
            let (engine, download) = (Arc::clone(self), download.clone());
            tokio::spawn(async move {
                let quitting = engine.quitting.clone();
                tokio::select! {
                    () = quitting.cancelled() => {}
                    () = engine.deliver(&hook.id, event, &download) => {}
                }
                engine.hooks.waiting.fetch_sub(1, Ordering::Relaxed);
            });
        }
    }

    async fn deliver(self: &Arc<Self>, id: &str, event: HookEvent, download: &Download) {
        let mut pauses = PAUSES.into_iter();
        loop {
            let result = {
                let _turn = self.hooks.turns.acquire().await;
                self.tell_hook(id, event, download, false).await
            };
            let why = match result {
                Ok(()) => {
                    self.note_hook(id, None);
                    return;
                }
                Err(Trouble::Lasting(why)) => why,
                Err(Trouble::Passing(why)) => match pauses.next() {
                    Some(seconds) => {
                        tokio::time::sleep(Duration::from_secs(seconds)).await;
                        continue;
                    }
                    None => why,
                },
            };
            tracing::info!(id, why, "a webhook did not take the message");
            self.note_hook(id, Some(why));
            return;
        }
    }

    async fn tell_hook(
        self: &Arc<Self>,
        id: &str,
        event: HookEvent,
        download: &Download,
        test: bool,
    ) -> Result<(), Trouble> {
        let lasting = |why: &str| Trouble::Lasting(why.to_owned());
        let secrets = self.webhook_secrets(id.to_owned()).await.ok().flatten();
        let secrets = secrets.ok_or_else(|| lasting("The address is missing. Write it again."))?;
        let address = Url::parse(&secrets.address).map_err(|_| lasting("The address is not valid."))?;
        let at = self.clock.now();
        let body = hook_message(&address, event, download, at, test);
        let header = |name: &str, value: String| Header { name: name.into(), value };
        let headers = vec![
            header("Content-Type", "application/json".into()),
            header("X-ZDownloadDock-Time", at.to_string()),
            header("X-ZDownloadDock-Signature", signature(&secrets.secret, at, &body)),
        ];
        let engine = Arc::clone(self);
        let options = Options { headers, ..Options::default() };
        let job = tokio::task::spawn_blocking(move || engine.peek_job(&secrets.address, options)).await;
        let job = job.map_err(|error| Trouble::Lasting(error.to_string()))?;
        let mut job = job.map_err(|error| Trouble::Passing(error.to_string()))?;
        job.login = None;
        job.headers.retain(|(name, _)| name.as_str() != "authorization");
        let answer = tokio::time::timeout(PATIENCE, post(&job, body, LONGEST_ANSWER)).await;
        let answer = answer.map_err(|_| Trouble::Passing("There was no answer in time.".into()))?;
        let answer = answer.map_err(|error| Trouble::Passing(error.to_string()))?;
        match answer.status {
            200..300 => Ok(()),
            status @ (408 | 425 | 429 | 500..) => Err(Trouble::Passing(format!("The answer was {status}."))),
            status => Err(Trouble::Lasting(format!("The answer was {status}."))),
        }
    }

    fn hook_secrets_now(&self, id: &str) -> Option<HookSecrets> {
        serde_json::from_str(&self.passwords.read(&key_of(id))?).ok()
    }

    fn hook_reports_now(&self) -> std::sync::MutexGuard<'_, HashMap<String, HookReport>> {
        self.hooks.reports.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note_hook(&self, id: &str, problem: Option<String>) -> HookReport {
        let report = HookReport { id: id.to_owned(), at: self.clock.now(), problem };
        self.hook_reports_now().insert(id.to_owned(), report.clone());
        report
    }
}
