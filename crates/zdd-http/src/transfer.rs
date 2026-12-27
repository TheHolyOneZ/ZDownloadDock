use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hyper::StatusCode;
use hyper::header::{HeaderName, HeaderValue};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use url::Url;
use zdd_core::{ByteRange, Checksum, RangeSet, ServerFacts};

use crate::checksum;
use crate::dial::{Dialer, Login};
use crate::disk::{self, Chunk};
use crate::error::TransferError;
use crate::lanes::{Lane, Lanes, Tier};
use crate::limit::Limiter;
use crate::names::file_name;
use crate::relay::{FIRST_PIECE, Relay, RelayWish, Relayed};
use crate::remote::{self, Body, SshSetup, is_supported, is_web};
use crate::request::{Ask, send};
use crate::segments::Board;

const SMALLEST_SEGMENT: u64 = 1024 * 1024;
const FIRST_WORKERS: usize = 4;
const WORKER_STEP: usize = 2;
const JUDGE_EVERY: Duration = Duration::from_millis(1500);
const WORTHWHILE: f64 = 1.08;
const LOOK_EVERY: Duration = Duration::from_millis(250);
const WAITING_CHUNKS: usize = 256;
const WORTH_A_RELAY: u64 = 8 * 1024 * 1024;
const RELAY_ANSWERS_WITHIN: Duration = Duration::from_secs(6);
const MOST_THROUGH_RELAY: usize = 4;
const MOST_LOST_CONNECTIONS: u32 = 16;

#[derive(Debug, Clone)]
pub struct Place {
    pub directory: PathBuf,
    pub name: String,
    pub connections: Option<usize>,
}

pub trait Ledger: Send + Sync + 'static {
    fn place(&self, _facts: &ServerFacts, _name: &str) -> Result<Option<Place>, TransferError> {
        Ok(None)
    }
    fn facts(&self, facts: &ServerFacts, name: &str) -> Result<(), String>;
    fn ranges(&self, ranges: &RangeSet) -> Result<(), String>;
    fn checking(&self) -> Result<(), String> {
        Ok(())
    }
    fn relay_failed(&self, _why: &str) {}
}

#[derive(Debug, Default)]
pub struct Live {
    pub received: AtomicU64,
    pub done: AtomicU64,
    pub connections: AtomicU32,
    pub shares: Mutex<BTreeMap<String, Arc<AtomicU64>>>,
}

impl Live {
    pub(crate) fn share(&self, lane: &str) -> Arc<AtomicU64> {
        let mut shares = self.shares.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(shares.entry(lane.to_owned()).or_default())
    }
}

pub struct Job {
    pub url: Url,
    pub directory: PathBuf,
    pub name: Option<String>,
    pub tag: String,
    pub headers: Vec<(HeaderName, HeaderValue)>,
    pub login: Option<Login>,
    pub facts: ServerFacts,
    pub finished: RangeSet,
    pub connections: usize,
    pub retries: u32,
    pub longest_pause: Duration,
    pub checksum: Option<Checksum>,
    pub ssh: SshSetup,
    pub dialer: Dialer,
    pub relay: Option<Relay>,
    pub lanes: Arc<Lanes>,
    pub network: Option<String>,
    pub limits: Vec<Arc<Limiter>>,
    pub ledger: Arc<dyn Ledger>,
    pub live: Arc<Live>,
    pub stop: CancellationToken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Finished(Finished),
    Stopped,
}

struct Plan {
    total: Option<u64>,
    ranged: bool,
    validator: Option<String>,
    facts: ServerFacts,
    name: String,
    part: PathBuf,
    relayed: Option<Relayed>,
}

struct Shared {
    job: Job,
    direct: Mutex<HashMap<String, Url>>,
    plan: Plan,
    board: Mutex<Board>,
}

enum End {
    Idle,
    Moved,
    Failed(TransferError),
}

struct Climb {
    lane: Arc<Lane>,
    received: Arc<AtomicU64>,
    pace: Arc<AtomicU64>,
    workers: usize,
    wanted: usize,
    allowed: usize,
    judged: (Instant, u64),
    best: f64,
    settled: bool,
}

struct Worker {
    id: usize,
    lane: Arc<Lane>,
    received: Arc<AtomicU64>,
    pace: Arc<AtomicU64>,
}

impl Climb {
    fn new(lane: Arc<Lane>, most: usize) -> Self {
        Self {
            lane,
            received: Arc::default(),
            pace: Arc::default(),
            workers: 0,
            wanted: FIRST_WORKERS.min(most),
            allowed: most,
            judged: (Instant::now(), 0),
            best: 0.0,
            settled: false,
        }
    }

    fn expected(&self) -> f64 {
        self.pace.load(Ordering::Relaxed) as f64
    }

    fn judge(&mut self) {
        let elapsed = self.judged.0.elapsed();
        if elapsed < JUDGE_EVERY {
            return;
        }
        let received = self.received.load(Ordering::Relaxed);
        let speed = (received - self.judged.1) as f64 / elapsed.as_secs_f64();
        self.judged = (Instant::now(), received);
        if self.workers > 0 {
            self.pace.store((speed / self.workers as f64) as u64, Ordering::Relaxed);
        }
        if !self.settled && self.workers >= self.wanted {
            if speed > self.best * WORTHWHILE {
                self.wanted = (self.wanted + WORKER_STEP).min(self.allowed);
            } else {
                self.settled = true;
            }
        }
        self.best = speed.max(self.best);
    }
}

pub async fn run(mut job: Job) -> Result<Outcome, TransferError> {
    if !is_supported(&job.url) {
        return Err(TransferError::BadLink(format!("{} links are not supported here", job.url.scheme())));
    }
    if job.login.is_none() && !job.url.username().is_empty() {
        let decode = |text: &str| percent_encoding::percent_decode_str(text).decode_utf8_lossy().into_owned();
        job.login =
            Some(Login { user: decode(job.url.username()), password: decode(job.url.password().unwrap_or_default()) });
    }
    let _ = job.url.set_username("");
    let _ = job.url.set_password(None);

    let stop = job.stop.clone();
    let mut failures = 0;
    let mut restarted = false;
    let mut asked_relay = false;
    let mut through = job.relay.as_ref().is_some_and(|relay| relay.always) && can_combine(&job);
    let mut relay_down = false;
    loop {
        let before = job.live.received.load(Ordering::Relaxed);
        let result = tokio::select! {
            biased;
            () = stop.cancelled() => return Ok(Outcome::Stopped),
            opened = first_answer(&job, through) => opened,
        };
        if let Ok((_, plan)) = &result
            && !through
            && !relay_down
            && job.relay.is_some()
            && !plan.ranged
            && plan.total.is_some_and(|total| total >= WORTH_A_RELAY)
            && can_combine(&job)
        {
            through = true;
            continue;
        }
        let error = match result {
            Ok((answer, plan)) => match transfer(job, answer, plan).await {
                (_, Ok(outcome)) => return Ok(outcome),
                (returned, Err(error)) => {
                    job = returned;
                    error
                }
            },
            Err(error) => error,
        };
        if stop.is_cancelled() {
            return Ok(Outcome::Stopped);
        }
        if through && (matches!(error, TransferError::Relay(_)) || (error.is_lost_connection() && !answers(&job).await))
        {
            job.ledger.relay_failed(&error.to_string());
            (through, relay_down) = (false, true);
            continue;
        }
        let has_part = job.finished.covered() > 0;
        if matches!(error, TransferError::Changed) && !through && !asked_relay && has_part && job.relay.is_some() {
            (through, asked_relay) = (true, true);
            continue;
        }
        if matches!(error, TransferError::Changed) && !restarted {
            tracing::info!("the file changed on the server, starting over");
            restarted = true;
            job.finished = RangeSet::new();
            job.facts = ServerFacts::default();
            job.ledger.ranges(&job.finished).map_err(TransferError::Ledger)?;
            continue;
        }
        if !error.is_temporary() {
            return Err(error);
        }
        failures = if job.live.received.load(Ordering::Relaxed) > before { 1 } else { failures + 1 };
        if failures > job.retries {
            return Err(error);
        }
        tracing::debug!(%error, failures, "trying again");
        if pause(&error, failures, job.longest_pause, &stop).await {
            return Ok(Outcome::Stopped);
        }
    }
}

async fn answers(job: &Job) -> bool {
    let Some(relay) = &job.relay else { return false };
    let lanes = job.lanes.all().into_iter().filter(|lane| !lane.gone.is_cancelled() && lane.tier() != Tier::Never);
    let mut calls = JoinSet::new();
    for lane in lanes {
        let relay = relay.clone();
        calls.spawn(async move {
            let answer = tokio::time::timeout(RELAY_ANSWERS_WITHIN, relay.hello(&lane)).await;
            (matches!(answer, Ok(Ok(_))), lane)
        });
    }
    let called = calls.join_all().await;
    let alive = called.iter().any(|(answered, _)| *answered);
    for (answered, lane) in called {
        if answered || !alive {
            lane.gauge.worked();
        }
    }
    alive
}

fn can_combine(job: &Job) -> bool {
    is_web(&job.url) && job.lanes.usable(job.network.as_deref()).len() > 1
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peeked {
    pub facts: ServerFacts,
    pub name: String,
    pub media: Option<String>,
}

pub async fn peek(job: &Job) -> Result<Peeked, TransferError> {
    let (source, plan) = first_answer(job, false).await?;
    let media = match &source.body {
        Body::Http(answer) => answer.media(),
        Body::Ftp(_) | Body::Sftp(_) => None,
    };
    Ok(Peeked { facts: plan.facts, name: plan.name, media })
}

async fn pause(error: &TransferError, failures: u32, longest: Duration, stop: &CancellationToken) -> bool {
    let asked = match error {
        TransferError::Busy { seconds: Some(seconds), .. } => Some(Duration::from_secs(*seconds)),
        _ => None,
    };
    let growing = Duration::from_millis(400).saturating_mul(2u32.saturating_pow(failures.saturating_sub(1)));
    let wait = asked.unwrap_or(growing).min(longest).mul_f64(0.8 + 0.4 * fastrand::f64());
    tokio::select! {
        () = stop.cancelled() => true,
        () = tokio::time::sleep(wait) => false,
    }
}

struct Source {
    lane: Arc<Lane>,
    direct: Url,
    body: Body,
}

async fn first_answer(job: &Job, through: bool) -> Result<(Source, Plan), TransferError> {
    let lane = job.lanes.first(job.network.as_deref())?;
    let answer = tokio::select! {
        biased;
        () = lane.gone.cancelled() => Err(TransferError::Network("the network went away".into())),
        answer = first_answer_on(job, &lane, through) => answer,
    };
    match &answer {
        Ok(_) => lane.gauge.worked(),
        Err(error) if error.is_lost_connection() => lane.gauge.failed(),
        Err(_) => {}
    }
    answer
}

async fn first_answer_on(job: &Job, lane: &Arc<Lane>, through: bool) -> Result<(Source, Plan), TransferError> {
    let dialer = job.dialer.via(lane);
    let old_total = job.facts.total_bytes.and_then(|total| u64::try_from(total).ok());
    let known_part = job.name.as_deref().map(|name| part_path(&job.directory, name, &job.tag));
    let resume =
        job.finished.covered() > 0 && known_part.as_deref().is_some_and(|part| disk::can_resume(part, old_total));
    let start = match (resume, old_total) {
        (true, Some(total)) => job.finished.missing(total).first().map_or(0, |gap| gap.start),
        _ => 0,
    };
    let mut relayed = None;
    let (source, facts, name) = if let Some(relay) = job.relay.as_ref().filter(|_| through) {
        let (source, facts, name, line) = first_relay_answer(job, relay, lane, start, resume).await?;
        relayed = Some(line);
        (source, facts, name)
    } else if is_web(&job.url) {
        first_web_answer(job, lane, &dialer, start, resume).await?
    } else {
        let remote = remote::open(&dialer, &job.url, job.login.as_ref(), &job.ssh, start).await?;
        let facts = ServerFacts {
            total_bytes: remote.total.and_then(|total| i64::try_from(total).ok()),
            etag: None,
            last_modified: remote.modified,
            accepts_ranges: Some(remote.ranged),
        };
        (
            Source { lane: Arc::clone(lane), direct: job.url.clone(), body: remote.body },
            facts,
            file_name(&job.url, None),
        )
    };
    let total = facts.total_bytes.and_then(|total| u64::try_from(total).ok());
    let ranged = facts.accepts_ranges == Some(true);
    if resume && (!ranged || total != old_total || !same_file(&job.facts, &facts)) {
        return Err(TransferError::Changed);
    }
    let name = job.name.clone().unwrap_or(name);
    let part = part_path(&job.directory, &name, &job.tag);
    let plan = Plan { total, ranged, validator: validator(&facts), facts, name, part, relayed };
    Ok((source, plan))
}

async fn first_relay_answer(
    job: &Job,
    relay: &Relay,
    lane: &Arc<Lane>,
    start: u64,
    resume: bool,
) -> Result<(Source, ServerFacts, String, Relayed), TransferError> {
    let mut headers: Vec<(String, String)> = Vec::new();
    for (name, value) in &job.headers {
        headers.push((name.as_str().to_owned(), value.to_str().unwrap_or_default().to_owned()));
    }
    if let Some(login) = &job.login {
        headers.push(("authorization".into(), login.basic()));
    }
    let validator = if resume { validator(&job.facts) } else { None };
    let wish = RelayWish { link: job.url.to_string(), headers, from: start, validator };
    let (opened, relayed) = relay.open(lane, &wish).await?;
    if start >= opened.total {
        return Err(TransferError::Changed);
    }
    let end = opened.total.min(start + FIRST_PIECE);
    let answer = relay.piece(lane, &relayed, (start, end), start).await?;
    let facts = ServerFacts {
        total_bytes: i64::try_from(opened.total).ok(),
        etag: opened.etag,
        last_modified: opened.modified,
        accepts_ranges: Some(true),
    };
    let direct = relayed.link.clone();
    Ok((Source { lane: Arc::clone(lane), direct, body: Body::Http(answer) }, facts, opened.name, relayed))
}

async fn first_web_answer(
    job: &Job,
    lane: &Arc<Lane>,
    dialer: &Dialer,
    start: u64,
    resume: bool,
) -> Result<(Source, ServerFacts, String), TransferError> {
    let validator = if resume { validator(&job.facts) } else { None };
    let ask = Ask {
        url: &job.url,
        home: &job.url,
        headers: &job.headers,
        login: job.login.as_ref(),
        range: Some((start, None)),
        validator: validator.as_deref(),
        message: None,
    };
    let mut answer = send(dialer, &ask).await?;
    if answer.status == StatusCode::RANGE_NOT_SATISFIABLE {
        if resume {
            return Err(TransferError::Changed);
        }
        answer = send(dialer, &Ask { range: None, ..ask }).await?;
    }
    let (total, ranged) = match answer.status {
        StatusCode::PARTIAL_CONTENT => {
            let range = answer.content_range().ok_or(TransferError::Nonsense("a part without its position"))?;
            if range.start != start {
                return Err(TransferError::Nonsense("a different part than asked for"));
            }
            (range.total, range.total.is_some())
        }
        StatusCode::OK => (answer.length(), false),
        _ => return Err(answer.problem()),
    };
    let facts = ServerFacts {
        total_bytes: total.and_then(|total| i64::try_from(total).ok()),
        etag: answer.etag(),
        last_modified: answer.last_modified(),
        accepts_ranges: Some(ranged),
    };
    let name = file_name(&answer.url, Some(&answer.headers));
    Ok((Source { lane: Arc::clone(lane), direct: answer.url.clone(), body: Body::Http(answer) }, facts, name))
}

fn same_file(old: &ServerFacts, new: &ServerFacts) -> bool {
    match (&old.etag, &new.etag) {
        (Some(old), Some(new)) => old == new,
        _ => match (&old.last_modified, &new.last_modified) {
            (Some(old), Some(new)) => old == new,
            _ => true,
        },
    }
}

fn validator(facts: &ServerFacts) -> Option<String> {
    facts.etag.clone().filter(|tag| !tag.starts_with("W/")).or_else(|| facts.last_modified.clone())
}

pub fn part_path(directory: &Path, name: &str, tag: &str) -> PathBuf {
    let mut end = name.len().min(190);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    directory.join(format!("{}.{tag}.zdd-part", &name[..end]))
}

async fn transfer(mut job: Job, source: Source, mut plan: Plan) -> (Job, Result<Outcome, TransferError>) {
    if job.name.is_none() {
        match job.ledger.place(&plan.facts, &plan.name) {
            Ok(Some(place)) => {
                plan.part = part_path(&place.directory, &place.name, &job.tag);
                plan.name = place.name;
                job.directory = place.directory;
                job.connections = place.connections.unwrap_or(job.connections);
            }
            Ok(None) => {}
            Err(error) => return (job, Err(error)),
        }
    }
    let resume = plan.ranged && job.finished.covered() > 0 && disk::can_resume(&plan.part, plan.total);
    if !resume {
        job.finished = RangeSet::new();
    }
    let part = plan.part.clone();
    let total = plan.total;
    let opened = tokio::task::spawn_blocking(move || disk::open_part(&part, total, resume)).await;
    let file = match opened {
        Ok(Ok(file)) => Arc::new(file),
        Ok(Err(error)) => return (job, Err(error.into())),
        Err(error) => return (job, Err(TransferError::network(error))),
    };
    if let Err(error) = job.ledger.facts(&plan.facts, &plan.name).and_then(|()| job.ledger.ranges(&job.finished)) {
        return (job, Err(TransferError::Ledger(error)));
    }
    job.facts = plan.facts.clone();
    job.name = Some(plan.name.clone());

    job.live.done.store(job.finished.covered(), Ordering::Relaxed);
    let gaps = job.finished.missing(total.unwrap_or(u64::MAX));
    let (chunks, received) = mpsc::channel(WAITING_CHUNKS);
    let writer = {
        let (file, ranges, ledger) = (Arc::clone(&file), job.finished.clone(), Arc::clone(&job.ledger));
        tokio::task::spawn_blocking(move || disk::write_all(&file, ranges, received, &ledger))
    };
    let shared = Arc::new(Shared {
        direct: Mutex::new(HashMap::from([(source.lane.key.clone(), source.direct)])),
        board: Mutex::new(match &plan.relayed {
            Some(relayed) => Board::in_order(gaps, relayed.span),
            None => Board::new(gaps),
        }),
        job,
        plan,
    });
    let halt = shared.job.stop.child_token();
    let ended = conduct(&shared, (Arc::clone(&source.lane), source.body), chunks, &halt).await;
    if let (Some(relay), Some(relayed)) = (&shared.job.relay, &shared.plan.relayed) {
        let (relay, relayed, lane) = (relay.clone(), relayed.clone(), Arc::clone(&source.lane));
        tokio::spawn(async move { relay.done(&lane, &relayed).await });
    }
    shared.job.live.connections.store(0, Ordering::Relaxed);
    let written = writer.await;

    let Some(Shared { mut job, plan, .. }) = Arc::into_inner(shared) else {
        unreachable!("every worker has ended");
    };
    let ranges = match written {
        Ok(Ok(ranges)) => ranges,
        Ok(Err(error)) => return (job, Err(error)),
        Err(error) => return (job, Err(TransferError::Ledger(error.to_string()))),
    };
    job.finished = ranges;
    if let Err(error) = ended {
        return (job, Err(error));
    }
    if job.stop.is_cancelled() {
        return (job, Ok(Outcome::Stopped));
    }
    let bytes = job.finished.covered();
    if total.is_some_and(|total| !job.finished.is_complete(total) || bytes != total) {
        return (job, Err(TransferError::Network("the server closed the connection too early".into())));
    }
    if let Some(wanted) = job.checksum.clone() {
        if let Err(error) = job.ledger.checking() {
            return (job, Err(TransferError::Ledger(error)));
        }
        let (read, stop) = (Arc::clone(&file), job.stop.clone());
        let kind = wanted.kind;
        let length = file.set_len(bytes);
        let found = tokio::task::spawn_blocking(move || length.and_then(|()| checksum::of(&read, kind, &stop))).await;
        match found {
            Ok(Ok(Some(found))) if checksum::fits(&wanted, &found) => {}
            Ok(Ok(Some(found))) => {
                job.finished = RangeSet::new();
                let forgotten = job.ledger.ranges(&job.finished).map_err(TransferError::Ledger);
                return (job, forgotten.and(Err(TransferError::Checksum { wanted: wanted.hex, found })));
            }
            Ok(Ok(None)) => return (job, Ok(Outcome::Stopped)),
            Ok(Err(error)) => return (job, Err(crate::error::DiskError(error).into())),
            Err(error) => return (job, Err(TransferError::Ledger(error.to_string()))),
        }
    }
    let directory = job.directory.clone();
    let published = tokio::task::spawn_blocking(move || {
        file.set_len(bytes).and_then(|()| file.sync_all()).map_err(crate::error::DiskError)?;
        drop(file);
        disk::publish(&plan.part, &directory, &plan.name)
    })
    .await;
    let result = match published {
        Ok(Ok(path)) => Ok(Outcome::Finished(Finished { path, bytes })),
        Ok(Err(error)) => Err(error.into()),
        Err(error) => Err(TransferError::Ledger(error.to_string())),
    };
    (job, result)
}

async fn conduct(
    shared: &Arc<Shared>,
    (first_lane, body): (Arc<Lane>, Body),
    chunks: mpsc::Sender<Chunk>,
    halt: &CancellationToken,
) -> Result<(), TransferError> {
    let ranged = shared.plan.ranged;
    let most = match (&shared.plan.relayed, ranged) {
        (Some(_), _) => shared.job.connections.clamp(1, MOST_THROUGH_RELAY),
        (None, true) => shared.job.connections.max(1),
        (None, false) => 1,
    };
    let live = Arc::clone(&shared.job.live);
    let mut climbs = vec![Climb::new(first_lane, most)];
    let mut workers = Workers::new();
    let mut next_worker = 0;
    let mut spawn = |workers: &mut Workers, climb: &mut Climb, first: Option<(ByteRange, Body)>| {
        let (shared, chunks, halt) = (Arc::clone(shared), chunks.clone(), halt.clone());
        let worker = Worker {
            id: next_worker,
            lane: Arc::clone(&climb.lane),
            received: Arc::clone(&climb.received),
            pace: Arc::clone(&climb.pace),
        };
        next_worker += 1;
        climb.workers += 1;
        workers.spawn(async move {
            let gauge = Arc::clone(&worker.lane.gauge);
            gauge.connections.fetch_add(1, Ordering::Relaxed);
            let end = work(&shared, &worker, first, &chunks, &halt).await;
            gauge.connections.fetch_sub(1, Ordering::Relaxed);
            (worker.lane.key.clone(), end)
        });
    };
    let opening = board(shared).claim(0, SMALLEST_SEGMENT, 0.0);
    if let Some(range) = opening {
        spawn(&mut workers, &mut climbs[0], Some((range, body)));
    }

    let mut result = Ok(());
    let mut complete = false;
    let mut failures = 0;
    let mut tick = tokio::time::interval(LOOK_EVERY);
    loop {
        live.connections.store(workers.len() as u32, Ordering::Relaxed);
        tokio::select! {
            ended = workers.join_next() => match ended {
                None => break,
                Some(Ok((key, end))) => {
                    let elsewhere = shared.job.lanes.usable(shared.job.network.as_deref());
                    let Some(climb) = climbs.iter_mut().find(|climb| climb.lane.key == key) else { continue };
                    climb.workers -= 1;
                    let End::Failed(error) = end else {
                        if matches!(end, End::Moved) {
                            tracing::debug!(lane = key, "a network went away, its parts go to the others");
                            place_new(shared, &mut climbs, &mut workers, most, &mut spawn);
                        }
                        continue;
                    };
                    let refused = matches!(error, TransferError::Busy { .. }
                            | TransferError::Login
                            | TransferError::Refused(_)
                            | TransferError::Status(401 | 403 | 404 | 410 | 500..=599)
                    );
                    let others = !workers.is_empty()
                        || (ranged && error.is_lost_connection() && elsewhere.iter().any(|lane| lane.key != key));
                    if others && (refused || error.is_temporary()) && failures < MOST_LOST_CONNECTIONS {
                        failures += 1;
                        if refused {
                            climb.allowed = climb.workers.max(usize::from(workers.is_empty()));
                        }
                        climb.wanted = climb.wanted.min(climb.allowed);
                        tracing::debug!(%error, lane = key, connections = climb.workers, "one connection less");
                    } else {
                        result = Err(error);
                        halt.cancel();
                    }
                }
                Some(Err(error)) => {
                    result = Err(TransferError::Ledger(error.to_string()));
                    halt.cancel();
                }
            },
            _ = tick.tick(), if result.is_ok() && !halt.is_cancelled() => {
                if shared.plan.total.is_some() && board(shared).is_done() {
                    complete = true;
                    halt.cancel();
                    continue;
                }
            }
        }
        if ranged && result.is_ok() && !halt.is_cancelled() {
            place_new(shared, &mut climbs, &mut workers, most, &mut spawn);
        }
    }
    let unfinished = shared.plan.total.is_some() && !board(shared).is_done();
    if result.is_ok() && !complete && !halt.is_cancelled() && unfinished {
        return Err(TransferError::Network("some parts are still missing".into()));
    }
    result
}

type Workers = JoinSet<(String, End)>;

fn place_new(
    shared: &Shared,
    climbs: &mut Vec<Climb>,
    workers: &mut Workers,
    most: usize,
    spawn: &mut impl FnMut(&mut Workers, &mut Climb, Option<(ByteRange, Body)>),
) {
    let usable = shared.job.lanes.usable(shared.job.network.as_deref());
    let is_usable = |climb: &Climb| usable.iter().any(|lane| Arc::ptr_eq(lane, &climb.lane));
    climbs.retain(|climb| climb.workers > 0 || is_usable(climb));
    for lane in &usable {
        if !climbs.iter().any(|climb| climb.lane.key == lane.key) {
            climbs.push(Climb::new(Arc::clone(lane), most));
        }
    }
    climbs.iter_mut().for_each(Climb::judge);
    loop {
        let next = climbs
            .iter_mut()
            .filter(|climb| climb.workers < climb.wanted.min(climb.allowed) && is_usable(climb))
            .min_by_key(|climb| (climb.lane.tier(), climb.workers));
        let Some(climb) = next else { return };
        if !board(shared).has_work(SMALLEST_SEGMENT, climb.expected()) {
            return;
        }
        spawn(workers, climb, None);
    }
}

fn board(shared: &Shared) -> MutexGuard<'_, Board> {
    shared.board.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn work(
    shared: &Shared,
    worker: &Worker,
    mut first: Option<(ByteRange, Body)>,
    chunks: &mpsc::Sender<Chunk>,
    halt: &CancellationToken,
) -> End {
    loop {
        let (range, answer) = match first.take() {
            Some((range, answer)) => (range, Some(answer)),
            None => {
                let expected = worker.pace.load(Ordering::Relaxed) as f64;
                match board(shared).claim(worker.id, SMALLEST_SEGMENT, expected) {
                    Some(range) => (range, None),
                    None => return End::Idle,
                }
            }
        };
        let result = tokio::select! {
            biased;
            () = halt.cancelled() => Ok(()),
            () = worker.lane.gone.cancelled() => {
                board(shared).release(worker.id);
                return End::Moved;
            }
            result = segment(shared, worker, range, answer, chunks) => result,
        };
        board(shared).release(worker.id);
        if halt.is_cancelled() {
            return End::Idle;
        }
        if let Err(error) = result {
            if error.is_lost_connection() {
                worker.lane.gauge.failed();
            }
            return End::Failed(error);
        }
    }
}

async fn segment(
    shared: &Shared,
    worker: &Worker,
    range: ByteRange,
    first: Option<Body>,
    chunks: &mpsc::Sender<Chunk>,
) -> Result<(), TransferError> {
    let mut answer = match first {
        Some(answer) => answer,
        None => ask_for(shared, &worker.lane, range).await?,
    };
    let mut offset = range.start;
    let share = shared.job.live.share(&worker.lane.key);
    let mut answered = false;
    while let Some(mut data) = answer.chunk().await? {
        board(shared).hold(worker.id);
        for limit in &shared.job.limits {
            limit.take(data.len()).await;
        }
        worker.lane.limiter.take(data.len()).await;
        if !answered {
            answered = true;
            worker.lane.gauge.worked();
        }
        let (wanted, done) = board(shared).accept(worker.id, data.len() as u64);
        if wanted > 0 {
            data.truncate(wanted as usize);
            shared.job.live.received.fetch_add(wanted, Ordering::Relaxed);
            shared.job.live.done.fetch_add(wanted, Ordering::Relaxed);
            worker.received.fetch_add(wanted, Ordering::Relaxed);
            worker.lane.gauge.received.fetch_add(wanted, Ordering::Relaxed);
            share.fetch_add(wanted, Ordering::Relaxed);
            if chunks.send(Chunk { offset, data }).await.is_err() {
                return Err(TransferError::Ledger("the file is no longer being written".into()));
            }
            offset += wanted;
        }
        if done {
            return Ok(());
        }
    }
    if shared.plan.total.is_none() {
        board(shared).accept(worker.id, u64::MAX);
        return Ok(());
    }
    Err(TransferError::Network("the server closed the connection too early".into()))
}

async fn ask_for(
    shared: &Shared,
    lane: &Arc<Lane>,
    ByteRange { start, end }: ByteRange,
) -> Result<Body, TransferError> {
    let job = &shared.job;
    if let (Some(relay), Some(relayed)) = (&job.relay, &shared.plan.relayed) {
        let keep = board(shared).lowest();
        let answer = relay.piece(lane, relayed, (start, end), keep).await?;
        let range = answer.content_range().ok_or(TransferError::Nonsense("a part without its position"))?;
        if (range.start, range.end, range.total) != (start, end, shared.plan.total) {
            return Err(TransferError::Nonsense("a different part than asked for"));
        }
        return Ok(Body::Http(answer));
    }
    let dialer = job.dialer.via(lane);
    if !is_web(&job.url) {
        let remote = remote::open(&dialer, &job.url, job.login.as_ref(), &job.ssh, start).await?;
        let facts = ServerFacts { last_modified: remote.modified, ..ServerFacts::default() };
        if !remote.ranged || remote.total != shared.plan.total || !same_file(&shared.plan.facts, &facts) {
            return Err(TransferError::Changed);
        }
        return Ok(remote.body);
    }
    let known = shared.direct.lock().unwrap_or_else(PoisonError::into_inner).get(&lane.key).cloned();
    let direct = known.clone().unwrap_or_else(|| job.url.clone());
    let ask = Ask {
        url: &direct,
        home: &job.url,
        headers: &job.headers,
        login: job.login.as_ref(),
        range: Some((start, Some(end))),
        validator: shared.plan.validator.as_deref(),
        message: None,
    };
    let mut answer = send(&dialer, &ask).await?;
    if matches!(answer.status.as_u16(), 401 | 403 | 404 | 410) && direct != job.url {
        answer = send(&dialer, &Ask { url: &job.url, ..ask }).await?;
    }
    if known.as_ref() != Some(&answer.url) {
        shared.direct.lock().unwrap_or_else(PoisonError::into_inner).insert(lane.key.clone(), answer.url.clone());
    }
    match answer.status {
        StatusCode::PARTIAL_CONTENT => {}
        StatusCode::OK | StatusCode::RANGE_NOT_SATISFIABLE => return Err(TransferError::Changed),
        _ => return Err(answer.problem()),
    }
    let range = answer.content_range().ok_or(TransferError::Nonsense("a part without its position"))?;
    if range.start != start || range.end > end {
        return Err(TransferError::Nonsense("a different part than asked for"));
    }
    let facts = ServerFacts { etag: answer.etag(), last_modified: answer.last_modified(), ..ServerFacts::default() };
    if range.total != shared.plan.total || !same_file(&shared.plan.facts, &facts) {
        return Err(TransferError::Changed);
    }
    Ok(Body::Http(answer))
}
