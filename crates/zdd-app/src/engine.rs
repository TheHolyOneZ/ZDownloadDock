use std::collections::HashMap;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, broadcast};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use url::Url;
use zdd_core::file_name::component;
use zdd_core::{
    Activity, Checksum, Download, DownloadId, DownloadKind, Extraction, ExtractionId, Failure, Field, HookEvent, Mode,
    Options, Priority, RangeSet, ServerFacts, Settings, Status,
};
use zdd_http::{Dialer, Job, Ledger, Limiter, Live, Outcome, Place, Proxy, SshSetup, TransferError, file_name, run};
use zdd_net::Changes;
use zdd_sources::Sites;
use zdd_store::{QueueEnd, Store, StoreError};

use crate::access::server_of;
use crate::archives::Archives;
use crate::clock::Clock;
use crate::gate::Gate;
use crate::hooks::Hooks;
use crate::links::{Rejected, read_links, without_password};
use crate::networks::{NetworkReport, Networks};
use crate::order::{Order, Subject, Wishes};
use crate::passwords::Passwords;
use crate::plugins::Plugins;
use crate::removal::Trash;
use crate::setup::Setup;
use crate::streams::{name_of_stream, named_video};
use crate::torrents::{LARGEST_TORRENT_FILE, Swarm, Task, TorrentEnd, Torrents};
use crate::traffic::{Flow, Meter, Traffic};
use crate::{AppError, AppResult, ErrorCode, GateState};

const DATABASE: &str = "zdownloaddock.sqlite";
const LOCK: &str = "running.lock";
const EVENT_BACKLOG: usize = 1024;
const TRAFFIC_EVERY: Duration = Duration::from_millis(500);
const NETWORKS_IN_USE: Duration = Duration::from_secs(1);
const NETWORKS_AT_REST: Duration = Duration::from_secs(30);
const NETWORK_SETTLES: Duration = Duration::from_millis(250);
const ROOM_FOR_HELD: usize = 100;
const LONGEST_REST: Duration = Duration::from_secs(15);
const PIECE_SCALE: u128 = 10_000;
const MOST_PIECES: usize = 64;
const CELLS: usize = 200;
const SECRET_HEADERS: [&str; 2] = ["cookie", "authorization"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AppEvent {
    Changed { downloads: Vec<Download> },
    Removed { ids: Vec<DownloadId> },
    Settings { settings: Box<Settings> },
    Traffic { traffic: Traffic },
    Gate { gate: Gate },
    Networks { report: NetworkReport },
    Extraction { extraction: Box<Extraction> },
    ExtractionRemoved { id: ExtractionId },
    Order { order: Order },
    Activity { entries: Vec<Activity> },
    ActivityUndone { batch: i64 },
    Notice { title: String, detail: String },
    Browser,
    Asks { ids: Vec<DownloadId> },
    Caught { links: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: String,
    pub settings: Settings,
    pub folder: String,
    pub gate: Gate,
    pub networks: NetworkReport,
    pub downloads: Vec<Download>,
    pub extractions: Vec<Extraction>,
    pub order: Order,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub options: Options,
    pub resumable: Option<bool>,
    pub pieces: Vec<(u32, u32)>,
    pub activity: Vec<Activity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Finished {
    pub at: i64,
    pub bytes: i64,
    pub ending: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub free: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Added {
    pub downloads: Vec<Download>,
    pub already_there: Vec<DownloadId>,
    pub rejected: Vec<Rejected>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wish {
    Run,
    Wait,
    Pause,
    Remove,
    Quit,
}

struct Running {
    stop: CancellationToken,
    meter: Meter,
    wish: Wish,
    total: Option<u64>,
    ranges: RangeSet,
    limiter: Arc<Limiter>,
    seeding: bool,
    swarm: Option<Swarm>,
    cells: Option<Vec<(u32, u32)>>,
}

#[derive(Default)]
struct Door {
    gate: Gate,
    skipped: bool,
}

pub struct Engine {
    store: Mutex<Store>,
    running: Mutex<HashMap<DownloadId, Running>>,
    events: broadcast::Sender<AppEvent>,
    pub(crate) hooks: Hooks,
    pub(crate) plugins: Plugins,
    pub(crate) relay_told: AtomicI64,
    pub(crate) wake: Notify,
    emptied: Notify,
    pub(crate) quitting: CancellationToken,
    pub(crate) torrents: Torrents,
    pub(crate) archives: Archives,
    limit: AtomicU64,
    torrent_limit: AtomicU64,
    limiter: Arc<Limiter>,
    dialer: Dialer,
    default_folder: PathBuf,
    ssh: SshSetup,
    door: Mutex<Door>,
    pub(crate) networks: Networks,
    look: Notify,
    users: Mutex<HashMap<String, String>>,
    pub(crate) passwords: Passwords,
    pub(crate) clock: Clock,
    pub(crate) trash: Trash,
    alone: Mutex<Option<File>>,
    undo_for: i64,
    purging: AtomicBool,
    pub(crate) removing: Mutex<()>,
    pub(crate) api_token: Mutex<String>,
    pub(crate) handing: Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>,
    pub(crate) told_waiting: AtomicI64,
    pub(crate) sites: Sites,
}

struct Progress {
    facts: ServerFacts,
    finished: RangeSet,
    live: Arc<Live>,
    stop: CancellationToken,
    limiter: Arc<Limiter>,
}

struct Book {
    engine: Arc<Engine>,
    id: DownloadId,
}

struct NoBook;

impl Ledger for NoBook {
    fn facts(&self, _: &ServerFacts, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn ranges(&self, _: &RangeSet) -> Result<(), String> {
        Ok(())
    }
}

impl Ledger for Book {
    fn place(&self, facts: &ServerFacts, name: &str) -> Result<Option<Place>, TransferError> {
        let placed = self.engine.place(self.id, name, facts.total_bytes)?;
        Ok(Some(Place {
            directory: PathBuf::from(placed.directory),
            name: placed.name,
            connections: placed.connections.map(|most| most as usize),
        }))
    }

    fn facts(&self, facts: &ServerFacts, name: &str) -> Result<(), String> {
        self.engine.on_facts(self.id, facts, name).map_err(|error| error.to_string())
    }

    fn ranges(&self, ranges: &RangeSet) -> Result<(), String> {
        self.engine.store().save_finished_ranges(self.id, ranges).map_err(|error| error.to_string())?;
        if let Some(running) = self.engine.running().get_mut(&self.id) {
            running.ranges = ranges.clone();
        }
        Ok(())
    }

    fn checking(&self) -> Result<(), String> {
        let checking = self.engine.store().set_status(self.id, Status::Verifying, self.engine.clock.now());
        self.engine.changed(vec![checking.map_err(|error| error.to_string())?]);
        Ok(())
    }

    fn relay_failed(&self, why: &str) {
        self.engine.relay_failed(why);
    }
}

impl Engine {
    pub fn open(setup: Setup) -> AppResult<Self> {
        create_private(&setup.data).map_err(|error| {
            AppError::new(ErrorCode::Folder, format!("{} could not be created: {error}", setup.data.display()))
        })?;
        let alone = stay_alone(&setup.data)?;
        let mut store = Store::open(&setup.data.join(DATABASE))?;
        let recovered = store.recover()?;
        if !recovered.is_empty() {
            tracing::info!(count = recovered.len(), "unfinished downloads are back in the queue");
        }
        let settings = store.settings()?;
        let limiter = Arc::new(Limiter::new(speed_limit(&settings)));
        let dialer = Dialer::new(Proxy::None)
            .map_err(|error| AppError::new(ErrorCode::Network, format!("secure connections do not work: {error}")))?;
        let (events, _) = broadcast::channel(EVENT_BACKLOG);
        let engine = Self {
            store: Mutex::new(store),
            running: Mutex::default(),
            events,
            wake: Notify::new(),
            emptied: Notify::new(),
            quitting: CancellationToken::new(),
            torrents: Torrents::default(),
            archives: Archives::new(setup.unpacker),
            limit: AtomicU64::new(speed_limit(&settings).unwrap_or(0)),
            torrent_limit: AtomicU64::new(0),
            limiter,
            dialer,
            default_folder: setup.downloads,
            ssh: setup.ssh,
            door: Mutex::default(),
            networks: Networks::new(setup.adapters, settings.networks),
            look: Notify::new(),
            users: Mutex::default(),
            passwords: Passwords::new(setup.vault),
            clock: setup.clock,
            trash: setup.trash,
            alone: Mutex::new(Some(alone)),
            undo_for: i64::try_from(setup.undo_for.as_millis()).unwrap_or(i64::MAX),
            purging: AtomicBool::new(false),
            removing: Mutex::default(),
            api_token: Mutex::default(),
            handing: Mutex::default(),
            told_waiting: AtomicI64::new(i64::MIN),
            sites: setup.sites,
            hooks: Hooks::default(),
            plugins: Plugins::open(&setup.data),
            relay_told: AtomicI64::new(i64::MIN),
        };
        engine.recover_archives()?;
        Ok(engine)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.events.subscribe()
    }

    async fn watch_networks(self: Arc<Self>) {
        let mut changes = Changes::listen();
        loop {
            let engine = Arc::clone(&self);
            let news = tokio::task::spawn_blocking(move || engine.networks.look(engine.clock.now())).await;
            if let Ok(Some(report)) = news {
                self.emit(AppEvent::Networks { report });
                self.retune();
                self.wake.notify_one();
            }
            let pause = if self.running().is_empty() { NETWORKS_AT_REST } else { NETWORKS_IN_USE };
            tokio::select! {
                () = self.quitting.cancelled() => return,
                () = self.look.notified() => {}
                () = changes.next() => tokio::time::sleep(NETWORK_SETTLES).await,
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    pub async fn work(self: Arc<Self>) {
        let engine = Arc::clone(&self);
        let known = tokio::task::spawn_blocking(move || engine.networks.look(engine.clock.now())).await;
        if let Ok(Some(report)) = known {
            self.emit(AppEvent::Networks { report });
        }
        tokio::spawn(Arc::clone(&self).watch_networks());
        self.unpack_next();
        self.purge_soon(true);
        let mut quiet = true;
        let mut next = Instant::now();
        loop {
            tokio::select! {
                biased;
                () = self.quitting.cancelled() => return,
                () = self.wake.notified() => {}
                () = tokio::time::sleep_until(next) => {}
            }
            if let Err(error) = self.follow_schedule().and_then(|()| self.fill()) {
                tracing::error!(%error, "the queue could not go on");
            }
            self.purge_soon(false);
            let now = Instant::now();
            let soon = now + TRAFFIC_EVERY;
            if now < next {
                let wait = if self.running().is_empty() { self.rest() } else { TRAFFIC_EVERY };
                next = next.min(now + wait);
                continue;
            }
            let traffic = self.measure();
            let now_quiet = traffic.flows.is_empty();
            if !(quiet && now_quiet) {
                self.emit(AppEvent::Traffic { traffic });
            }
            quiet = now_quiet;
            next = if quiet { now + self.rest() } else { soon };
        }
    }

    fn purge_soon(self: &Arc<Self>, all: bool) {
        let latest = if all { i64::MAX } else { self.clock.now().saturating_sub(self.undo_for) };
        let waiting = self.store().hidden_until(latest).is_ok_and(|hidden| !hidden.is_empty());
        if !waiting || self.purging.swap(true, Ordering::AcqRel) {
            return;
        }
        let engine = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            engine.purge(latest);
            engine.purging.store(false, Ordering::Release);
        });
    }

    fn rest(&self) -> Duration {
        let now = self.clock.now();
        let next = {
            let store = self.store();
            let purge = store.next_purge().ok().flatten().map(|at| at.saturating_add(self.undo_for).max(now + 50));
            let start = store.next_start(now).ok().flatten();
            purge.into_iter().chain(start).min()
        };
        match next {
            Some(start) => {
                let wait = u64::try_from(start.saturating_sub(now)).unwrap_or(0);
                Duration::from_millis(wait.saturating_add(5)).min(LONGEST_REST)
            }
            _ => LONGEST_REST,
        }
    }

    fn follow_schedule(&self) -> AppResult<()> {
        let settings = self.store().settings()?;
        let (gate, mode, changed) = {
            let mut door = self.door();
            let now = self.clock.moment();
            if settings.schedule.mode(now) == Mode::Open {
                door.skipped = false;
            }
            let (gate, mode) = Gate::read(&settings.schedule, now, door.skipped);
            let changed = door.gate != gate;
            door.gate = gate;
            (gate, mode, changed)
        };
        let own = speed_limit(&settings);
        self.limit.store(
            match mode {
                Mode::Slow(slow) => own.map_or(slow, |own| own.min(slow)),
                Mode::Open | Mode::Closed => own.unwrap_or(0),
            },
            Ordering::Relaxed,
        );
        self.share_limit();
        if mode == Mode::Closed {
            self.stop_all(Wish::Wait);
        }
        if changed {
            self.emit(AppEvent::Gate { gate });
        }
        Ok(())
    }

    fn share_limit(&self) {
        let limit = Some(self.limit.load(Ordering::Relaxed)).filter(|limit| *limit > 0);
        let (torrents, others) = {
            let running = self.running();
            let torrents =
                running.values().filter(|running| running.swarm.is_some() && !running.seeding).count() as u64;
            (torrents, running.len() as u64 - running.values().filter(|one| one.swarm.is_some()).count() as u64)
        };
        let part = |mine: u64| {
            limit.map(|limit| if torrents * others == 0 { limit } else { limit * mine / (torrents + others) })
        };
        self.limiter.set(part(others));
        let next = part(torrents).unwrap_or(0);
        if self.torrent_limit.swap(next, Ordering::Relaxed) != next {
            self.retune();
        }
    }

    pub(crate) fn torrent_limits(&self) -> (Option<i64>, Option<i64>) {
        let down = i64::try_from(self.torrent_limit.load(Ordering::Relaxed)).ok().filter(|limit| *limit > 0);
        let up = self.store().settings().ok().and_then(|settings| settings.torrents.upload_limit);
        (down, up)
    }

    pub(crate) fn note_swarm(&self, id: DownloadId, swarm: Swarm) {
        if let Some(running) = self.running().get_mut(&id) {
            running.swarm = Some(swarm);
        }
    }

    pub(crate) fn note_cells(&self, id: DownloadId, have: &[u8]) {
        if let Some(running) = self.running().get_mut(&id) {
            running.cells = Some(cells(have));
        }
    }

    pub(crate) fn mark_seeding(&self, id: DownloadId, seeding: bool) {
        if let Some(running) = self.running().get_mut(&id) {
            running.seeding = seeding;
        }
    }

    pub(crate) fn wish_of(&self, id: DownloadId) -> Option<Wish> {
        self.running().get(&id).map(|running| running.wish)
    }

    pub fn skip_schedule(&self, skip: bool) {
        self.door().skipped = skip;
        self.wake.notify_one();
    }

    pub(crate) fn stop_all(&self, wish: Wish) {
        for running in self.running().values_mut().filter(|running| running.wish == Wish::Run) {
            running.wish = wish;
            running.stop.cancel();
        }
    }

    pub async fn quit(&self, patience: Duration) {
        self.quitting.cancel();
        self.stop_all(Wish::Quit);
        self.archives.stop_all();
        let all_ended = async {
            loop {
                let (ended, unpacked) = (self.emptied.notified(), self.archives.ended.notified());
                if self.running().is_empty() && self.archives.is_idle() {
                    return;
                }
                tokio::select! {
                    () = ended => {}
                    () = unpacked => {}
                }
            }
        };
        if tokio::time::timeout(patience, all_ended).await.is_err() {
            tracing::warn!("some downloads did not stop in time");
        }
        self.close_torrents();
        self.alone.lock().unwrap_or_else(PoisonError::into_inner).take();
    }

    pub fn snapshot(&self) -> AppResult<Snapshot> {
        let store = self.store();
        let settings = store.settings()?;
        Ok(Snapshot {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            folder: self.folder(&settings).to_string_lossy().into_owned(),
            settings,
            gate: self.door().gate,
            networks: self.networks.report(),
            downloads: store.list()?,
            extractions: store.extractions()?.into_iter().map(|record| record.shown).collect(),
            order: Order { categories: store.categories()?, rules: store.rules()? },
        })
    }

    pub fn settings(&self) -> AppResult<Settings> {
        Ok(self.store().settings()?)
    }

    pub fn save_settings(self: &Arc<Self>, settings: Settings) -> AppResult<Settings> {
        let (before, saved) = {
            let mut store = self.store();
            (store.settings()?, store.save_settings(settings)?)
        };
        if before.proxy != saved.proxy {
            self.stop_all(Wish::Wait);
        }
        if before.networks != saved.networks {
            self.networks.follow(saved.networks.clone());
            self.look.notify_one();
        }
        if before.proxy != saved.proxy || before.networks != saved.networks || before.torrents != saved.torrents {
            self.retune();
        }
        self.emit(AppEvent::Settings { settings: Box::new(saved.clone()) });
        self.wake.notify_one();
        if before.archives.at_once != saved.archives.at_once {
            self.unpack_next();
        }
        Ok(saved)
    }

    pub fn add_links(self: &Arc<Self>, text: &str) -> AppResult<Added> {
        self.add_links_with(text, &Wishes::default())
    }

    pub fn add_links_with(self: &Arc<Self>, text: &str, wishes: &Wishes) -> AppResult<Added> {
        let wishes = self.check_wishes(wishes)?;
        let (links, rejected) = read_links(text);
        let mut added = Added { rejected, ..Added::default() };
        let (magnets, links): (Vec<_>, Vec<_>) =
            links.into_iter().partition(|link| link.kind() == DownloadKind::Torrent);
        for magnet in magnets {
            let one =
                self.add_torrent(&without_password(magnet.url.as_str()), magnet.url.as_str(), Vec::new(), &wishes)?;
            added.rejected.extend(one.rejected);
            added.already_there.extend(one.already_there);
            added.downloads.extend(one.downloads);
        }
        for link in &links {
            if let Some(password) = link.password.clone().filter(|_| !link.url.username().is_empty()) {
                self.take_link_password(&link.url, password)?;
            }
        }
        {
            let mut store = self.store();
            let sorting = self.sorting(&store)?;
            let now = self.clock.now();
            let mut new = Vec::new();
            for link in links {
                let same = store.find_by_url(link.url.as_str())?;
                if let Some(open) = same.iter().find(|download| download.status != Status::Completed) {
                    added.already_there.push(open.id);
                    continue;
                }
                let (name, size, certain) = match &wishes.known {
                    Some((name, size)) => (name.clone(), *size, true),
                    None if link.kind() == DownloadKind::Stream => {
                        (named_video(name_of_stream(&link.url)), None, false)
                    }
                    None => (file_name(&link.url, None), None, false),
                };
                let own = wishes.name.as_deref().map(|name| component(name.trim())).filter(|name| !name.is_empty());
                let name = match own {
                    Some(own) if link.kind() == DownloadKind::Stream => named_video(own),
                    Some(own) => own,
                    None => name,
                };
                let subject = Subject { name: &name, link: link.url.as_str(), source: link.kind(), size, certain };
                new.push(sorting.plan_new(&subject, &wishes, now));
            }
            let others = store.add_many(&new)?;
            drop(store);
            self.changed(others.clone());
            added.downloads.extend(others);
        }
        if !added.downloads.is_empty() {
            self.wake.notify_one();
        }
        self.welcome(&added);
        Ok(added)
    }

    pub(crate) fn welcome(self: &Arc<Self>, added: &Added) {
        for download in &added.downloads {
            self.call_out(HookEvent::Added, download);
        }
        let ids: Vec<DownloadId> = added.downloads.iter().filter(|one| one.asks_place).map(|one| one.id).collect();
        if !ids.is_empty() {
            self.emit(AppEvent::Asks { ids });
        }
    }

    pub fn pause(&self, ids: &[DownloadId]) -> AppResult<()> {
        let mut changed = Vec::new();
        for id in ids {
            if self.ask_to_stop(*id, Wish::Pause) {
                continue;
            }
            let mut store = self.store();
            if store.get(*id)?.status == Status::Queued {
                changed.push(store.set_status(*id, Status::Paused, self.clock.now())?);
            }
        }
        self.changed(changed);
        Ok(())
    }

    pub fn resume(&self, ids: &[DownloadId]) -> AppResult<()> {
        let mut changed = Vec::new();
        for id in ids {
            if let Some(running) = self.running().get_mut(id)
                && running.wish == Wish::Pause
            {
                running.wish = Wish::Wait;
                continue;
            }
            let mut store = self.store();
            let known = store.get(*id)?;
            if matches!(known.status, Status::Paused | Status::Failed) {
                if known.asks_place {
                    let options = Options { ask_place: None, ..store.options(*id)? };
                    store.set_options(*id, &options)?;
                }
                changed.push(store.set_status(*id, Status::Queued, self.clock.now())?);
            }
        }
        self.changed(changed);
        self.wake.notify_one();
        Ok(())
    }

    pub fn set_favorite(&self, id: DownloadId, favorite: bool) -> AppResult<Download> {
        let download = {
            let mut store = self.store();
            store.set_favorite(id, favorite)?;
            store.get(id)?
        };
        self.changed(vec![download.clone()]);
        Ok(download)
    }

    pub fn details(&self, id: DownloadId) -> AppResult<Details> {
        let store = self.store();
        let facts = store.server_facts(id)?;
        let total = facts.total_bytes.and_then(|total| u64::try_from(total).ok());
        Ok(Details {
            options: store.options(id)?,
            resumable: facts.accepts_ranges,
            pieces: pieces(&store.finished_ranges(id)?, total),
            activity: store.activity_of(id)?,
        })
    }

    pub fn set_options(&self, id: DownloadId, options: Options, start_at: Option<i64>) -> AppResult<Details> {
        let options = options.checked().map_err(|problem| AppError::new(ErrorCode::Input, problem.to_string()))?;
        let start_at = start_at.filter(|start| *start > self.clock.now());
        let (before, download) = {
            let mut store = self.store();
            let before = store.options(id)?;
            store.set_options(id, &options)?;
            store.note_by_hand(id, &decided(&before, &options))?;
            store.set_start_at(id, start_at)?;
            (before, store.get(id)?)
        };
        if let Some(running) = self.running().get_mut(&id) {
            running.limiter.set(limit_of(&options));
            let same_work = download.kind == DownloadKind::Torrent
                || Options { speed_limit: options.speed_limit, ..before } == options;
            if running.wish == Wish::Run && (!same_work || start_at.is_some()) {
                running.wish = Wish::Wait;
                running.stop.cancel();
            }
        }
        if download.kind == DownloadKind::Torrent {
            self.follow_torrent_options(id, &options);
        }
        self.changed(vec![download]);
        self.wake.notify_one();
        self.details(id)
    }

    pub fn set_priority(&self, ids: &[DownloadId], priority: Priority) -> AppResult<()> {
        self.reorder(ids, |store| {
            ids.iter().try_for_each(|id| {
                store.set_priority(*id, priority)?;
                store.note_by_hand(*id, &[Field::Priority])
            })
        })
    }

    pub fn move_in_queue(&self, ids: &[DownloadId], first: bool) -> AppResult<()> {
        self.reorder(ids, |store| store.move_in_queue(ids, if first { QueueEnd::First } else { QueueEnd::Last }))
    }

    fn reorder(&self, ids: &[DownloadId], change: impl FnOnce(&mut Store) -> Result<(), StoreError>) -> AppResult<()> {
        let changed = {
            let mut store = self.store();
            change(&mut store)?;
            ids.iter().map(|id| store.get(*id)).collect::<Result<Vec<_>, _>>()?
        };
        self.changed(changed);
        self.wake.notify_one();
        Ok(())
    }

    pub fn history(&self, since: i64) -> AppResult<Vec<Finished>> {
        let files = self.store().finished_files(since)?;
        Ok(files.into_iter().map(|file| Finished { at: file.at, bytes: file.bytes, ending: file.ending }).collect())
    }

    pub fn clear_history(&self) -> AppResult<()> {
        Ok(self.store().clear_finished_files()?)
    }

    pub fn space(&self) -> AppResult<Space> {
        let folder = self.folder(&self.store().settings()?);
        let existing = folder.ancestors().find(|path| path.exists()).unwrap_or(&folder);
        let found = fs4::statvfs(existing)
            .map_err(|error| AppError::new(ErrorCode::Folder, format!("The disk could not be read: {error}")))?;
        let signed = |bytes: u64| i64::try_from(bytes).unwrap_or(i64::MAX);
        Ok(Space { free: signed(found.available_space()), total: signed(found.total_space()) })
    }

    pub fn finished_file(&self, id: DownloadId) -> AppResult<PathBuf> {
        let download = self.store().get(id)?;
        let path = Path::new(&download.directory).join(&download.name);
        if matches!(download.status, Status::Completed | Status::Seeding) && path.exists() {
            Ok(path)
        } else if let Some(unpacked) = self.unpacked_result(id) {
            Ok(unpacked)
        } else {
            Err(AppError::new(ErrorCode::NotFound, format!("{} is no longer in its folder.", download.name)))
        }
    }

    fn fill(self: &Arc<Self>) -> AppResult<()> {
        if self.quitting.is_cancelled() {
            return Ok(());
        }
        if self.door().gate.state == GateState::Closed {
            return Ok(());
        }
        let (running, seeding) = {
            let all = self.running();
            let seeding = all.values().filter(|running| running.seeding).count();
            (all.keys().copied().collect::<Vec<DownloadId>>(), seeding)
        };
        let (waiting, settings) = {
            let store = self.store();
            let settings = store.settings()?;
            if settings.proxy.is_incomplete() {
                return Ok(());
            }
            let seeds = store.seeds_waiting()?.into_iter().filter(|id| !running.contains(id));
            let mut seeds = seeds.map(|id| store.get(id)).collect::<Result<Vec<_>, _>>()?;
            let free = (settings.simultaneous_downloads as usize).saturating_sub(running.len() - seeding);
            if free == 0 && seeds.is_empty() {
                return Ok(());
            }
            let mut waiting = store.waiting(self.clock.now(), free + running.len() + ROOM_FOR_HELD)?;
            waiting.retain(|download| {
                let held = || {
                    let options = store.options(download.id).unwrap_or_default();
                    options.network.is_some_and(|key| !self.networks.is_ready(&key))
                };
                !running.contains(&download.id) && !seeds.iter().any(|seed| seed.id == download.id) && !held()
            });
            waiting.truncate(free);
            seeds.append(&mut waiting);
            (seeds, settings)
        };
        for download in waiting {
            self.begin(download, &settings)?;
        }
        Ok(())
    }

    fn begin(self: &Arc<Self>, download: Download, settings: &Settings) -> AppResult<()> {
        let id = download.id;
        let (facts, finished, options) = {
            let store = self.store();
            (store.server_facts(id)?, store.finished_ranges(id)?, store.options(id)?)
        };
        let limiter = Arc::new(Limiter::new(limit_of(&options)));
        let live = Arc::new(Live::default());
        live.done.store(finished.covered(), std::sync::atomic::Ordering::Relaxed);
        let stop = CancellationToken::new();
        let seeding =
            download.kind == DownloadKind::Torrent && self.store().torrent(id).is_ok_and(|record| record.finished);
        self.running().insert(
            id,
            Running {
                stop: stop.clone(),
                meter: Meter::new(Arc::clone(&live)),
                wish: Wish::Run,
                total: facts.total_bytes.and_then(|total| u64::try_from(total).ok()),
                ranges: finished.clone(),
                limiter: Arc::clone(&limiter),
                seeding,
                swarm: None,
                cells: None,
            },
        );
        if download.kind == DownloadKind::Torrent {
            return self.begin_torrent(Task { download, options, live, stop });
        }
        self.look.notify_one();
        let connecting = self.store().set_status(id, Status::Connecting, self.clock.now());
        match connecting {
            Ok(connecting) => self.changed(vec![connecting]),
            Err(StoreError::Transition(_) | StoreError::NotFound(_)) => {
                self.running().remove(&id);
                return Ok(());
            }
            Err(error) => {
                self.running().remove(&id);
                return Err(error.into());
            }
        }
        let engine = Arc::clone(self);
        let settings = settings.clone();
        let is_stream = download.kind == DownloadKind::Stream;
        let (name, wish) = (download.name.clone(), options.stream.clone().unwrap_or_default());
        tokio::spawn(async move {
            let preparing = {
                let engine = Arc::clone(&engine);
                tokio::task::spawn_blocking(move || {
                    engine.prepare(&download, &settings, options, Progress { facts, finished, live, stop, limiter })
                })
            };
            let result = match preparing.await {
                Ok(Ok(job)) if is_stream => engine.run_stream(job, name, wish).await,
                Ok(Ok(job)) => run(job).await,
                Ok(Err(error)) => Err(error),
                Err(error) => Err(TransferError::Ledger(error.to_string())),
            };
            if let Err(error) = engine.settle(id, result) {
                tracing::error!(%error, %id, "the end of a download could not be saved");
            }
            engine.emptied.notify_waiters();
            engine.wake.notify_one();
        });
        Ok(())
    }

    fn begin_torrent(self: &Arc<Self>, task: Task) -> AppResult<()> {
        let id = task.download.id;
        let connecting = self.store().set_status(id, Status::Connecting, self.clock.now());
        match connecting {
            Ok(connecting) => self.changed(vec![connecting]),
            Err(error) => {
                self.running().remove(&id);
                return if matches!(error, StoreError::Transition(_) | StoreError::NotFound(_)) {
                    Ok(())
                } else {
                    Err(error.into())
                };
            }
        }
        let engine = Arc::clone(self);
        tokio::spawn(async move {
            let result = engine.run_torrent(task).await;
            if let Err(error) = engine.settle_torrent(id, result) {
                tracing::error!(%error, %id, "the end of a torrent could not be saved");
            }
            engine.emptied.notify_waiters();
            engine.wake.notify_one();
        });
        Ok(())
    }

    fn settle_torrent(self: &Arc<Self>, id: DownloadId, result: Result<TorrentEnd, Failure>) -> AppResult<()> {
        let wish = self.running().remove(&id).map_or(Wish::Run, |running| running.wish);
        let now = self.clock.now();
        let download = {
            let mut store = self.store();
            match result {
                Ok(TorrentEnd::Finished) => store.set_status(id, Status::Completed, now)?,
                Ok(TorrentEnd::Stopped) if wish == Wish::Pause && store.torrent(id)?.finished => {
                    store.set_status(id, Status::Completed, now)?
                }
                Ok(TorrentEnd::Stopped) => {
                    store.set_status(id, if wish == Wish::Pause { Status::Paused } else { Status::Queued }, now)?
                }
                Err(failure) => {
                    tracing::info!(%id, kind = failure.kind.as_str(), detail = failure.detail, "a torrent failed");
                    store.fail(id, &failure, now)?
                }
            }
        };
        if wish != Wish::Remove {
            self.changed(vec![download.clone()]);
            if download.status == Status::Failed {
                self.call_out(HookEvent::Failed, &download);
            }
        }
        Ok(())
    }

    fn open_torrent_file(self: &Arc<Self>, download: &Download) {
        if download.kind == DownloadKind::Torrent || !download.name.to_lowercase().ends_with(".torrent") {
            return;
        }
        let path = Path::new(&download.directory).join(&download.name);
        if fs::metadata(&path).is_ok_and(|found| found.len() <= LARGEST_TORRENT_FILE) {
            let added = fs::read(&path)
                .map_err(|error| AppError::new(ErrorCode::Folder, error.to_string()))
                .and_then(|data| self.add_torrent_file(&download.name, data, &Wishes::default()));
            if let Err(error) = added {
                tracing::warn!(%error, "a downloaded torrent file could not be added");
            }
        }
    }

    fn prepare(
        self: &Arc<Self>,
        download: &Download,
        settings: &Settings,
        options: Options,
        progress: Progress,
    ) -> Result<Job, TransferError> {
        let known = progress.facts.accepts_ranges.is_some();
        let ledger = Arc::new(Book { engine: Arc::clone(self), id: download.id });
        let job = self.job(&download.url, settings, options, progress, ledger)?;
        Ok(Job {
            directory: PathBuf::from(&download.directory),
            name: known.then(|| download.name.clone()),
            tag: download.id.to_string(),
            ..job
        })
    }

    pub(crate) fn peek_job(&self, link: &str, options: Options) -> Result<Job, TransferError> {
        let settings = self.store().settings().map_err(|error| TransferError::Ledger(error.to_string()))?;
        let progress = Progress {
            facts: ServerFacts::default(),
            finished: RangeSet::new(),
            live: Arc::default(),
            stop: self.quitting.child_token(),
            limiter: Arc::new(Limiter::new(None)),
        };
        self.job(link, &settings, options, progress, Arc::new(NoBook))
    }

    fn job(
        &self,
        link: &str,
        settings: &Settings,
        options: Options,
        progress: Progress,
        ledger: Arc<dyn Ledger>,
    ) -> Result<Job, TransferError> {
        let inside = |error: AppError| TransferError::Ledger(error.message);
        let url = Url::parse(link).map_err(|error| TransferError::BadLink(error.to_string()))?;
        let login = self.login_for(&url).map_err(inside)?;
        let trusted = self.store().trusted(&server_of(&url)).map_err(|error| inside(error.into()))?;
        let agent = settings.user_agent.iter().map(|agent| ("user-agent", agent.as_str()));
        let own = options.headers.iter().map(|header| (header.name.as_str(), header.value.as_str()));
        let token = self.token_for(&url).map(|token| format!("Bearer {token}"));
        let asks_itself = options.headers.iter().any(|header| header.name.eq_ignore_ascii_case("authorization"));
        let token = token.iter().filter(|_| !asks_itself).map(|token| ("authorization", token.as_str()));
        let mut headers = Vec::new();
        for (name, value) in agent.chain(token).chain(own) {
            let (Ok(key), Ok(content)) = (name.parse(), value.parse()) else {
                return Err(TransferError::BadLink(format!("the header {name} is not valid")));
            };
            headers.push((key, content));
        }
        Ok(Job {
            url,
            directory: PathBuf::new(),
            name: None,
            tag: String::new(),
            headers,
            login,
            facts: progress.facts,
            finished: progress.finished,
            connections: options.connections.unwrap_or(settings.connections_per_download) as usize,
            retries: settings.retries,
            longest_pause: Duration::from_secs(settings.longest_wait_seconds.into()),
            checksum: options.checksum.as_deref().and_then(Checksum::parse),
            ssh: SshSetup { trusted, ..self.ssh.clone() },
            dialer: self.dialer.through(self.proxy(&settings.proxy)),
            lanes: Arc::clone(&self.networks.lanes),
            relay: self.relay_for(settings, options.relay),
            network: options.network,
            limits: vec![Arc::clone(&self.limiter), progress.limiter],
            ledger,
            live: progress.live,
            stop: progress.stop,
        })
    }

    fn settle(self: &Arc<Self>, id: DownloadId, result: Result<Outcome, TransferError>) -> AppResult<()> {
        let wish = self.running().remove(&id).map_or(Wish::Run, |running| running.wish);
        let download = {
            let mut store = self.store();
            match result {
                Ok(Outcome::Finished(finished)) => {
                    if let Some(name) = finished.path.file_name() {
                        store.rename(id, &name.to_string_lossy())?;
                    }
                    let facts = store.server_facts(id)?;
                    let bytes = i64::try_from(finished.bytes).ok();
                    store.set_server_facts(id, &ServerFacts { total_bytes: bytes, ..facts })?;
                    if store.get(id)?.status != Status::Verifying {
                        store.set_status(id, Status::Verifying, self.clock.now())?;
                    }
                    forget_visit(&mut store, id)?;
                    store.set_status(id, Status::Completed, self.clock.now())?
                }
                Ok(Outcome::Stopped) => {
                    let next = if wish == Wish::Pause { Status::Paused } else { Status::Queued };
                    store.set_status(id, next, self.clock.now())?
                }
                Err(error) => {
                    let failure = error.failure();
                    tracing::info!(%id, kind = failure.kind.as_str(), detail = failure.detail, "a download failed");
                    store.fail(id, &failure, self.clock.now())?
                }
            }
        };
        if wish != Wish::Remove {
            self.changed(vec![download.clone()]);
            if download.status == Status::Failed {
                self.call_out(HookEvent::Failed, &download);
            }
            if download.status == Status::Completed {
                self.open_torrent_file(&download);
                self.after_download(&download);
            }
        }
        Ok(())
    }

    pub(crate) fn on_facts(&self, id: DownloadId, facts: &ServerFacts, name: &str) -> Result<(), StoreError> {
        if let Some(running) = self.running().get_mut(&id) {
            running.total = facts.total_bytes.and_then(|total| u64::try_from(total).ok());
        }
        let download = {
            let mut store = self.store();
            store.set_server_facts(id, facts)?;
            store.rename(id, name)?;
            if store.get(id)?.status == Status::Connecting {
                store.set_status(id, Status::Active, self.clock.now())?
            } else {
                store.get(id)?
            }
        };
        self.changed(vec![download]);
        Ok(())
    }

    pub(crate) fn limit_running(&self, id: DownloadId, options: &Options) {
        if let Some(running) = self.running().get(&id) {
            running.limiter.set(limit_of(options));
        }
    }

    pub(crate) fn wish_again(&self, id: DownloadId) {
        if let Some(running) = self.running().get_mut(&id)
            && running.wish == Wish::Remove
        {
            running.wish = Wish::Wait;
        }
    }

    pub(crate) fn ask_to_stop(&self, id: DownloadId, wish: Wish) -> bool {
        let mut all = self.running();
        let Some(running) = all.get_mut(&id) else {
            return false;
        };
        if running.wish != Wish::Remove {
            running.wish = wish;
        }
        running.stop.cancel();
        true
    }

    fn measure(&self) -> Traffic {
        let mut flows: Vec<Flow> = self
            .running()
            .iter_mut()
            .map(|(id, running)| {
                let (done_bytes, speed, connections) = running.meter.read();
                let shares = self.networks.place(running.meter.shares());
                let pieces = running.cells.clone().unwrap_or_else(|| pieces(&running.ranges, running.total));
                Flow { id: *id, done_bytes, speed, connections, pieces, shares, swarm: running.swarm.clone() }
            })
            .collect();
        flows.sort_by_key(|flow| flow.id);
        let flows_run = !flows.is_empty();
        self.share_limit();
        Traffic {
            speed: flows.iter().map(|flow| flow.speed).sum(),
            up: flows.iter().filter_map(|flow| flow.swarm.as_ref()).map(|swarm| swarm.up).sum(),
            flows,
            lanes: self.networks.measure(flows_run),
        }
    }

    pub(crate) fn folder(&self, settings: &Settings) -> PathBuf {
        settings.download_directory.as_ref().map_or_else(|| self.default_folder.clone(), PathBuf::from)
    }

    pub(crate) fn changed(&self, downloads: Vec<Download>) {
        if !downloads.is_empty() {
            self.emit(AppEvent::Changed { downloads });
        }
    }

    pub(crate) fn emit(&self, event: AppEvent) {
        let _ = self.events.send(event);
    }

    pub(crate) fn gate(&self) -> Gate {
        self.door().gate
    }

    fn door(&self) -> MutexGuard<'_, Door> {
        self.door.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn session_users(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.users.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn running(&self) -> MutexGuard<'_, HashMap<DownloadId, Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn pieces(ranges: &RangeSet, total: Option<u64>) -> Vec<(u32, u32)> {
    let Some(total) = total.filter(|total| *total > 0) else {
        return Vec::new();
    };
    let share = |at: u64| (u128::from(at.min(total)) * PIECE_SCALE / u128::from(total)) as u32;
    ranges.iter().take(MOST_PIECES).map(|range| (share(range.start), share(range.end))).collect()
}

fn cells(have: &[u8]) -> Vec<(u32, u32)> {
    let width = PIECE_SCALE as usize / CELLS;
    (0..CELLS)
        .filter_map(|cell| {
            let (from, to) = (cell * have.len() / CELLS, ((cell + 1) * have.len()).div_ceil(CELLS));
            let part = have.get(from..to).filter(|part| !part.is_empty())?;
            let done = part.iter().filter(|piece| **piece != 0).count() * width / part.len();
            let start = u32::try_from(cell * width).ok()?;
            (done > 0).then_some((start, start + u32::try_from(done).ok()?))
        })
        .collect()
}

fn forget_visit(store: &mut Store, id: DownloadId) -> AppResult<()> {
    let mut options = store.options(id)?;
    let before = options.headers.len();
    options.headers.retain(|header| !SECRET_HEADERS.contains(&header.name.to_ascii_lowercase().as_str()));
    if options.headers.len() < before {
        store.set_options(id, &options)?;
    }
    Ok(())
}

fn decided(before: &Options, after: &Options) -> Vec<Field> {
    [
        (before.speed_limit != after.speed_limit, Field::SpeedLimit),
        (before.connections != after.connections, Field::Connections),
        (before.network != after.network, Field::Network),
        (before.extract != after.extract, Field::Extract),
        (before.extract_to != after.extract_to, Field::ExtractTo),
        (before.remove_archive != after.remove_archive, Field::RemoveArchive),
    ]
    .into_iter()
    .filter_map(|(changed, field)| changed.then_some(field))
    .collect()
}

fn speed_limit(settings: &Settings) -> Option<u64> {
    settings.speed_limit.and_then(|limit| u64::try_from(limit).ok()).filter(|limit| *limit > 0)
}

fn limit_of(options: &Options) -> Option<u64> {
    options.speed_limit.and_then(|limit| u64::try_from(limit).ok())
}

fn stay_alone(folder: &Path) -> AppResult<File> {
    let open = File::options().create(true).truncate(false).write(true).open(folder.join(LOCK));
    let file =
        open.map_err(|error| AppError::new(ErrorCode::Folder, format!("The data folder is not usable: {error}")))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => {
            Err(AppError::new(ErrorCode::AlreadyRunning, "ZDownloadDock is already running, maybe without a window."))
        }
        Err(TryLockError::Error(error)) => {
            tracing::warn!(%error, "this disk cannot lock files");
            Ok(file)
        }
    }
}

pub(crate) fn create_private(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}
