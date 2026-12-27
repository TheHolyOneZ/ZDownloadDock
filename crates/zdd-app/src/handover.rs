use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;
use zdd_core::{Download, DownloadId, DownloadKind, Header, Options, ServerFacts, Status};
use zdd_http::{Peeked, TransferError, peek};

use crate::engine::{AppEvent, Engine};
use crate::links::read_links;
use crate::order::Wishes;
use crate::{AppError, AppResult, ErrorCode, GateState};

const HOLD: i64 = 5_000;
const JUST_NOW: i64 = 15_000;
const TELL_AGAIN: i64 = 10 * 60_000;
const ANSWER_WITHIN: Duration = Duration::from_secs(12);
const PAGES: [&str; 2] = ["text/html", "application/xhtml+xml"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Expected {
    pub size: Option<i64>,
    pub media: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    pub id: DownloadId,
    pub waits: Option<String>,
}

fn refuse(why: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::NotPossibleNow, why)
}

fn differs(found: &Peeked, expected: &Expected) -> Option<&'static str> {
    if let (Some(found), Some(wanted)) = (found.facts.total_bytes, expected.size.filter(|size| *size > 0))
        && found != wanted
    {
        return Some("The server gives the app another file than the browser.");
    }
    let page = |media: &str| PAGES.contains(&media);
    let found_page = found.media.as_deref().is_some_and(page);
    let wanted_page = expected.media.as_deref().is_some_and(|media| page(&media.to_ascii_lowercase()));
    (found_page && !wanted_page).then_some("The server gives the app a web page instead of the file.")
}

fn reason(error: &TransferError) -> String {
    match error {
        TransferError::Busy { .. } | TransferError::Status(403 | 429 | 503) => {
            "The server allows only one connection for this link.".into()
        }
        other => other.failure().detail,
    }
}

impl Engine {
    pub async fn take_over(
        self: &Arc<Self>,
        link: &str,
        expected: &Expected,
        wishes: &Wishes,
        hold: bool,
    ) -> AppResult<Taken> {
        let (links, rejected) = read_links(link);
        if let Some(rejected) = rejected.first() {
            return Err(AppError::new(ErrorCode::Input, rejected.reason.clone()));
        }
        let [only] = links.as_slice() else {
            return Err(AppError::new(ErrorCode::Input, "Only one link at a time can be taken over."));
        };
        let mut wishes = self.check_wishes(wishes)?;
        let turn = self.turn_for(&only.url);
        let _turn = turn.lock().await;
        if let Some(known) = self.taken_already(&only.url, &wishes.headers)? {
            return Ok(self.taken(&known));
        }
        if only.kind() == DownloadKind::Http {
            let found = self.look_at(&only.url, &wishes.headers).await?;
            if let Some(why) = differs(&found, expected) {
                return Err(refuse(why));
            }
            wishes.known = Some((found.name, found.facts.total_bytes));
        }
        wishes.ask = self.settings()?.ask_folder;
        wishes.start_at = hold.then(|| self.clock.now() + HOLD);
        let added = self.add_links_with(link, &wishes)?;
        let id = added.downloads.first().map(|download| download.id).or_else(|| added.already_there.first().copied());
        let id = id.ok_or_else(|| refuse("The download was not added."))?;
        let download = {
            let mut store = self.store();
            if let Some((_, total_bytes @ Some(_))) = wishes.known {
                store.set_server_facts(id, &ServerFacts { total_bytes, ..ServerFacts::default() })?;
            }
            store.get(id)?
        };
        self.changed(vec![download.clone()]);
        Ok(self.taken(&download))
    }

    fn turn_for(&self, link: &Url) -> Arc<tokio::sync::Mutex<()>> {
        let mut handing = self.handing.lock().unwrap_or_else(PoisonError::into_inner);
        handing.retain(|_, turn| turn.strong_count() > 0);
        if let Some(turn) = handing.get(link.as_str()).and_then(std::sync::Weak::upgrade) {
            return turn;
        }
        let turn = Arc::<tokio::sync::Mutex<()>>::default();
        handing.insert(link.as_str().to_owned(), Arc::downgrade(&turn));
        turn
    }

    fn taken_already(&self, link: &Url, headers: &[Header]) -> AppResult<Option<Download>> {
        let now = self.clock.now();
        let known = {
            let mut store = self.store();
            let same = store.find_by_url(link.as_str())?.into_iter();
            let fits = |one: &Download| one.status != Status::Completed || one.created_at > now - JUST_NOW;
            let Some(known) = same.rev().find(fits) else { return Ok(None) };
            if known.asks_place {
                drop(store);
                self.emit(AppEvent::Asks { ids: vec![known.id] });
                return Ok(Some(known));
            }
            if matches!(known.status, Status::Paused | Status::Failed) && !headers.is_empty() {
                let options = Options { headers: headers.to_vec(), ..store.options(known.id)? };
                store.set_options(known.id, &options)?;
            }
            known
        };
        if matches!(known.status, Status::Paused | Status::Failed) {
            self.resume(&[known.id])?;
        }
        Ok(Some(known))
    }

    async fn look_at(self: &Arc<Self>, link: &Url, headers: &[Header]) -> AppResult<Peeked> {
        let engine = Arc::clone(self);
        let (target, headers) = (link.to_string(), headers.to_vec());
        let job =
            tokio::task::spawn_blocking(move || engine.peek_job(&target, Options { headers, ..Options::default() }));
        let job = job.await.map_err(|error| refuse(error.to_string()))?.map_err(|error| refuse(reason(&error)))?;
        match tokio::time::timeout(ANSWER_WITHIN, peek(&job)).await {
            Ok(found) => found.map_err(|error| refuse(reason(&error))),
            Err(_) => Err(refuse("The server took too long to answer the app.")),
        }
    }

    fn taken(&self, download: &Download) -> Taken {
        if download.asks_place {
            return Taken { id: download.id, waits: Some("The app asks where to save it.".into()) };
        }
        let gate = self.gate();
        if gate.state != GateState::Closed {
            return Taken { id: download.id, waits: None };
        }
        let waits = match (gate.opens_in_days, gate.opens_at) {
            (Some(days), Some(at)) => {
                let clock = format!("{:02}:{:02}", at / 60, at % 60);
                match days {
                    0 => format!("Your schedule pauses downloads until {clock}."),
                    1 => format!("Your schedule pauses downloads until tomorrow, {clock}."),
                    more => format!("Your schedule pauses downloads for {more} days."),
                }
            }
            _ => "Your schedule pauses all downloads.".to_owned(),
        };
        let now = self.clock.now();
        if now.saturating_sub(self.told_waiting.load(Ordering::Relaxed)) > TELL_AGAIN {
            self.told_waiting.store(now, Ordering::Relaxed);
            self.emit(AppEvent::Notice { title: format!("{} waits", download.name), detail: waits.clone() });
        }
        Taken { id: download.id, waits: Some(waits) }
    }

    pub fn let_go(&self, id: DownloadId) -> AppResult<()> {
        let download = {
            let mut store = self.store();
            let held = store.get(id)?.start_at.is_some_and(|start| start <= self.clock.now() + HOLD);
            if !held {
                return Ok(());
            }
            store.set_start_at(id, None)?;
            store.get(id)?
        };
        self.changed(vec![download]);
        self.wake.notify_one();
        Ok(())
    }

    pub fn seen_by_a_browser(&self) {
        self.emit(AppEvent::Browser);
    }
}
