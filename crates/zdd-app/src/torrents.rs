use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use zdd_core::file_name::{first_free, sanitize};
use zdd_core::{
    Download, DownloadId, DownloadKind, Encryption, Failure, FailureKind, Options, ProxyKind, ServerFacts, Settings,
    Status, TorrentFile,
};
use zdd_http::{Live, Proxy};
use zdd_store::{StoreError, TorrentRecord};
use zdd_torrent::{Event, Phase, Preview, Session, Source, StatusRow, TorrentError, Tuning, inspect, read_magnet};

use crate::engine::{Added, Engine};
use crate::links::Rejected;
use crate::order::{Subject, Wishes};
use crate::{AppError, AppEvent, AppResult, ErrorCode};

const LOOK_EVERY: Duration = Duration::from_millis(500);
const DRAW_EVERY: Duration = Duration::from_millis(1500);
const SAVE_EVERY: Duration = Duration::from_secs(60);
const SAVE_WITHIN: Duration = Duration::from_secs(4);
const LISTEN_FOR: Duration = Duration::from_millis(500);
const USUAL_PRIORITY: u8 = 4;
pub(crate) const LARGEST_TORRENT_FILE: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SwarmPhase {
    Asking,
    Checking,
    Downloading,
    Seeding,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Swarm {
    pub phase: SwarmPhase,
    pub up: i64,
    pub uploaded: i64,
    pub peers: u32,
    pub seeds: u32,
    pub checked: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TorrentPeer {
    pub address: String,
    pub client: String,
    pub down: i64,
    pub up: i64,
    pub progress: u32,
    pub encrypted: bool,
    pub incoming: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TorrentTracker {
    pub url: String,
    pub working: bool,
    pub tried: bool,
    pub seeds: Option<u32>,
    pub peers: Option<u32>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TorrentDetails {
    pub hash: String,
    pub uploaded: i64,
    pub files: Vec<TorrentFile>,
    pub peers: Vec<TorrentPeer>,
    pub trackers: Vec<TorrentTracker>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TorrentAction {
    Recheck,
    AskTrackers,
}

#[derive(Default)]
pub(crate) struct Torrents {
    session: Mutex<Option<Session>>,
    listeners: Mutex<HashMap<String, mpsc::UnboundedSender<Event>>>,
}

pub(crate) struct Task {
    pub(crate) download: Download,
    pub(crate) options: Options,
    pub(crate) live: Arc<Live>,
    pub(crate) stop: CancellationToken,
}

#[derive(Default)]
struct Start {
    files: Vec<TorrentFile>,
    priorities: Vec<u8>,
    root: String,
}

pub(crate) enum TorrentEnd {
    Finished,
    Stopped,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn trouble(kind: FailureKind) -> impl Fn(TorrentError) -> Failure {
    move |error| Failure { kind, detail: error.0 }
}

fn inside(error: impl std::fmt::Display) -> Failure {
    Failure { kind: FailureKind::Internal, detail: error.to_string() }
}

fn rate(limit: Option<i64>) -> i32 {
    limit.map_or(0, |limit| i32::try_from(limit).unwrap_or(i32::MAX))
}

fn files_of(preview: &Preview) -> Vec<TorrentFile> {
    preview
        .files
        .iter()
        .map(|file| TorrentFile { path: file.path.clone(), size: file.size, done: 0, priority: USUAL_PRIORITY })
        .collect()
}

fn root_of(files: &[TorrentFile], name: &str) -> String {
    files
        .first()
        .and_then(|file| file.path.split(['/', '\\']).next())
        .filter(|root| !root.is_empty())
        .map_or_else(|| sanitize(name), ToOwned::to_owned)
}

impl Engine {
    pub fn add_torrent_file(self: &Arc<Self>, name: &str, data: Vec<u8>, wishes: &Wishes) -> AppResult<Added> {
        let added = self.add_torrent(name, "", data, &self.check_wishes(wishes)?)?;
        self.welcome(&added);
        Ok(added)
    }

    pub(crate) fn add_torrent(
        self: &Arc<Self>,
        shown: &str,
        magnet: &str,
        source: Vec<u8>,
        wishes: &Wishes,
    ) -> AppResult<Added> {
        let read = if source.is_empty() { read_magnet(magnet) } else { inspect(&source) };
        let preview = match read {
            Ok(preview) => preview,
            Err(error) => {
                tracing::info!(%error, "a torrent was refused");
                let reason = if source.is_empty() {
                    "This magnet link is not valid."
                } else {
                    "This is not a valid torrent file."
                };
                let rejected = vec![Rejected { text: shown.to_owned(), reason: reason.into() }];
                return Ok(Added { rejected, ..Added::default() });
            }
        };
        let files = files_of(&preview);
        let mut store = self.store();
        if let Some(id) = store.torrent_by_hash(&preview.hash)? {
            let hidden = store.is_hidden(id)?;
            if hidden {
                drop(store);
                self.restore(&[id])?;
                store = self.store();
            }
            match store.get(id) {
                Ok(download) if hidden => return Ok(Added { downloads: vec![download], ..Added::default() }),
                Err(StoreError::NotFound(_)) => {}
                known => {
                    return known.map(|_| Added { already_there: vec![id], ..Added::default() }).map_err(Into::into);
                }
            }
        }
        let name = if preview.name.is_empty() {
            format!("Magnet {}", &preview.hash[..8])
        } else {
            root_of(&files, &preview.name)
        };
        let url = if magnet.is_empty() { format!("magnet:?xt=urn:btih:{}", preview.hash) } else { magnet.to_owned() };
        let subject = Subject {
            name: &name,
            link: &url,
            source: DownloadKind::Torrent,
            size: Some(preview.total).filter(|total| *total > 0),
            certain: !files.is_empty(),
        };
        let new = self.sorting(&store)?.plan_new(&subject, wishes, self.clock.now());
        let added = store.add(&new)?;
        store
            .add_torrent(added.id, &TorrentRecord { hash: preview.hash, source, files, ..TorrentRecord::default() })?;
        if preview.total > 0 {
            store.set_server_facts(
                added.id,
                &ServerFacts { total_bytes: Some(preview.total), ..ServerFacts::default() },
            )?;
        }
        let added = store.get(added.id)?;
        drop(store);
        self.emit(AppEvent::Changed { downloads: vec![added.clone()] });
        self.wake.notify_one();
        Ok(Added { downloads: vec![added], ..Added::default() })
    }

    fn tuning(&self, settings: &Settings) -> Tuning {
        let own = &settings.torrents;
        let port = own.port;
        let limits = self.torrent_limits();
        let interfaces = self.networks.torrent_interfaces();
        let listen = match &interfaces {
            Some(names) => names.iter().map(|name| format!("{name}:{port}")).collect::<Vec<_>>().join(","),
            None => format!("0.0.0.0:{port},[::]:{port}"),
        };
        let proxy = self.proxy(&settings.proxy);
        let plain = matches!(proxy, Proxy::None);
        let (proxy_kind, proxy_host, proxy_port, login) = match proxy {
            Proxy::None => (0, String::new(), 0, None),
            Proxy::Http { host, port, login } => (1, host, port, login),
            Proxy::Socks5 { host, port, login } => (2, host, port, login),
        };
        let (proxy_user, proxy_password) = login.map(|login| (login.user, login.password)).unwrap_or_default();
        Tuning {
            listen,
            outgoing: interfaces.map(|names| names.join(",")).unwrap_or_default(),
            agent: format!("ZDownloadDock/{}", env!("CARGO_PKG_VERSION")),
            download_limit: rate(limits.0),
            upload_limit: rate(limits.1),
            connections: i32::try_from(own.connections).unwrap_or(i32::MAX),
            dht: own.find_peers && settings.proxy.kind != ProxyKind::Http,
            local_peers: own.local_peers && plain,
            port_mapping: own.open_port && plain,
            utp: settings.proxy.kind != ProxyKind::Http,
            encryption: match own.encryption {
                Encryption::Off => 0,
                Encryption::Prefer => 1,
                Encryption::Require => 2,
            },
            proxy_kind,
            proxy_host,
            proxy_port,
            proxy_user,
            proxy_password,
        }
    }

    pub(crate) fn retune(&self) {
        let session = locked(&self.torrents.session).clone();
        let Some(session) = session else { return };
        let settings = self.store().settings();
        match settings {
            Ok(settings) => {
                if let Err(error) = session.tune(&self.tuning(&settings)) {
                    tracing::warn!(%error, "torrent settings were not accepted");
                }
            }
            Err(error) => tracing::warn!(%error, "torrent settings could not be read"),
        }
    }

    fn session(self: &Arc<Self>) -> Result<Session, Failure> {
        let (state, settings) = {
            let store = self.store();
            (store.torrent_state().unwrap_or_default(), store.settings().map_err(inside)?)
        };
        let tuning = self.tuning(&settings);
        let mut kept = locked(&self.torrents.session);
        if let Some(session) = kept.as_ref() {
            return Ok(session.clone());
        }
        let session = Session::open(&state, &tuning).map_err(trouble(FailureKind::Internal))?;
        *kept = Some(session.clone());
        let engine = Arc::clone(self);
        let heard = session.clone();
        let started = std::thread::Builder::new().name("torrents".into()).spawn(move || {
            while !engine.quitting.is_cancelled() || !locked(&engine.torrents.listeners).is_empty() {
                for event in heard.events(LISTEN_FOR) {
                    engine.hand_out(event);
                }
            }
        });
        if let Err(error) = started {
            *kept = None;
            return Err(inside(error));
        }
        Ok(session)
    }

    fn hand_out(&self, event: Event) {
        let (Event::FilesKnown { hash }
        | Event::Finished { hash }
        | Event::Failed { hash, .. }
        | Event::Saved { hash, .. }
        | Event::NothingToSave { hash }
        | Event::Removed { hash }) = &event;
        if let Some(listener) = locked(&self.torrents.listeners).get(hash) {
            let _ = listener.send(event);
        }
    }

    pub(crate) fn close_torrents(&self) {
        let session = locked(&self.torrents.session).take();
        if let Some(session) = session
            && let Err(error) = self.store().save_torrent_state(&session.state())
        {
            tracing::warn!(%error, "the list of torrent peers could not be saved");
        }
    }

    pub(crate) async fn run_torrent(self: &Arc<Self>, task: Task) -> Result<TorrentEnd, Failure> {
        let engine = Arc::clone(self);
        let id = task.download.id;
        let (session, record) = tokio::task::spawn_blocking(move || {
            let record = engine.store().torrent(id).map_err(inside)?;
            Ok::<_, Failure>((engine.session()?, record))
        })
        .await
        .map_err(inside)??;
        let (sender, events) = mpsc::unbounded_channel();
        locked(&self.torrents.listeners).insert(record.hash.clone(), sender);
        let result = self.follow_torrent(&session, &record, task, events).await;
        locked(&self.torrents.listeners).remove(&record.hash);
        result
    }

    fn sort_torrent(&self, task: &mut Task, files: &[TorrentFile]) -> Result<(), Failure> {
        let id = task.download.id;
        let total = files.iter().map(|file| file.size).sum();
        let placed =
            self.place(id, &root_of(files, &task.download.name), Some(total)).map_err(|error| error.failure())?;
        task.download.directory = placed.directory;
        task.options = self.store().options(id).map_err(inside)?;
        Ok(())
    }

    fn load(&self, session: &Session, record: &TorrentRecord, task: &mut Task) -> Result<(), Failure> {
        let fresh = record.resume.is_empty() && !record.files.is_empty();
        if fresh {
            self.sort_torrent(task, &record.files)?;
        }
        let start = if fresh { self.arrange_files(task, record.files.clone())? } else { Start::default() };
        let hash = session
            .add(&Source {
                magnet: &task.download.url,
                torrent: &record.source,
                resume: &record.resume,
                folder: &task.download.directory,
                priorities: &start.priorities,
                root: &start.root,
            })
            .map_err(trouble(FailureKind::BadLink))?;
        if hash != record.hash {
            let _ = session.remove(&hash, false);
            return Err(inside("the torrent has another identity than expected"));
        }
        self.apply_torrent_options(session, &hash, &task.options);
        Ok(())
    }

    fn apply_torrent_options(&self, session: &Session, hash: &str, options: &Options) {
        let limited = session.limit(hash, rate(options.speed_limit), rate(options.upload_limit));
        let ordered = session.sequential(hash, options.in_order.unwrap_or(false));
        if let Err(error) = limited.and(ordered) {
            tracing::warn!(%error, "options of a torrent were not accepted");
        }
    }

    async fn follow_torrent(
        self: &Arc<Self>,
        session: &Session,
        record: &TorrentRecord,
        mut task: Task,
        mut events: mpsc::UnboundedReceiver<Event>,
    ) -> Result<TorrentEnd, Failure> {
        let id = task.download.id;
        let hash = record.hash.as_str();
        self.load(session, record, &mut task)?;
        let mut known = false;
        let mut seeding = false;
        let mut empty = false;
        let mut saved = Instant::now();
        let mut drawn = Instant::now();
        let mut tick = tokio::time::interval(LOOK_EVERY);
        let outcome = loop {
            tokio::select! {
                biased;
                () = task.stop.cancelled() => break Ok(TorrentEnd::Stopped),
                event = events.recv() => match event {
                    Some(Event::Failed { reason, .. }) => break Err(disk_failure(reason)),
                    Some(Event::Saved { data, .. }) => {
                        self.store().save_torrent_resume(id, &data).map_err(inside)?;
                    }
                    Some(_) => {}
                    None => break Err(inside("the torrent engine stopped")),
                },
                _ = tick.tick() => {}
            }
            let Some(status) = session.statuses().into_iter().find(|status| status.hash == hash) else {
                break Err(inside("the torrent is gone"));
            };
            if !status.error.is_empty() {
                break Err(disk_failure(status.error));
            }
            self.report(id, &task.live, &status);
            if !status.has_metadata || matches!(status.phase(), Phase::CheckingFiles | Phase::CheckingResume) {
                continue;
            }
            if !known {
                known = true;
                let mut files = self.read_files(session, hash);
                if record.resume.is_empty() && record.files.is_empty() {
                    self.sort_torrent(&mut task, &files)?;
                    let start = self.arrange_files(&task, files)?;
                    session
                        .begin(hash, &task.download.directory, &start.priorities, &start.root)
                        .map_err(trouble(FailureKind::Disk))?;
                    self.apply_torrent_options(session, hash, &task.options);
                    files = start.files;
                }
                let chosen = self.store().options(id).map_err(inside)?.files;
                if let Some(chosen) = chosen.filter(|chosen| {
                    chosen.len() == files.len() && files.iter().map(|file| file.priority).ne(chosen.iter().copied())
                }) {
                    session.choose(hash, &chosen).map_err(trouble(FailureKind::Internal))?;
                    for (file, priority) in files.iter_mut().zip(chosen) {
                        file.priority = priority;
                    }
                }
                empty = files.iter().all(|file| file.size == 0);
                self.learn_files(id, &files, &status.name).map_err(inside)?;
                continue;
            }
            if status.total == 0 && !empty {
                continue;
            }
            if drawn.elapsed() >= DRAW_EVERY {
                drawn = Instant::now();
                self.note_cells(id, &session.pieces(hash).unwrap_or_default());
            }
            if status.finished && !seeding {
                seeding = true;
                self.begin_seeding(id, session, hash, &status).map_err(inside)?;
                session.save(hash).map_err(trouble(FailureKind::Internal))?;
            } else if !status.finished && seeding {
                seeding = false;
                self.download_again(id).map_err(inside)?;
            }
            if seeding && self.has_shared_enough(&status, &task.options) {
                break Ok(TorrentEnd::Finished);
            }
            if saved.elapsed() >= SAVE_EVERY {
                saved = Instant::now();
                self.keep_progress(id, session, hash, &status);
                session.save(hash).map_err(trouble(FailureKind::Internal))?;
            }
        };
        self.put_away(id, session, hash, &mut events).await;
        outcome
    }

    fn arrange_files(&self, task: &Task, mut files: Vec<TorrentFile>) -> Result<Start, Failure> {
        let folder = Path::new(&task.download.directory);
        let found = |file: &TorrentFile| std::fs::symlink_metadata(folder.join(&file.path)).ok();
        let same = |file: &TorrentFile, found: &std::fs::Metadata| {
            found.is_file() && i64::try_from(found.len()).is_ok_and(|size| size == file.size)
        };
        let mut start = Start::default();
        if files.iter().any(|file| found(file).is_some_and(|found| !same(file, &found))) {
            let root = root_of(&files, "");
            start.root = first_free(&root, |name| folder.join(name).exists());
            for file in &mut files {
                file.path = format!("{}{}", start.root, &file.path[root.len()..]);
            }
        } else if files.iter().any(|file| found(file).is_some()) {
            self.store().note_found_files(task.download.id).map_err(inside)?;
        }
        let chosen = task.options.files.clone().filter(|chosen| chosen.len() == files.len());
        start.priorities = chosen.unwrap_or_else(|| vec![USUAL_PRIORITY; files.len()]);
        for (file, priority) in files.iter_mut().zip(&start.priorities) {
            file.priority = *priority;
        }
        start.files = files;
        Ok(start)
    }

    fn download_again(&self, id: DownloadId) -> Result<(), StoreError> {
        let download = self.store().set_status(id, Status::Active, self.clock.now())?;
        self.mark_seeding(id, false);
        self.changed(vec![download]);
        Ok(())
    }

    fn report(&self, id: DownloadId, live: &Live, status: &StatusRow) {
        let whole = |value: i64| u64::try_from(value).unwrap_or(0);
        live.received.store(whole(status.received), Ordering::Relaxed);
        live.done.store(whole(status.done), Ordering::Relaxed);
        live.connections.store(status.peers.unsigned_abs(), Ordering::Relaxed);
        let phase = match status.phase() {
            Phase::CheckingFiles | Phase::CheckingResume => SwarmPhase::Checking,
            _ if !status.has_metadata => SwarmPhase::Asking,
            _ if status.finished => SwarmPhase::Seeding,
            _ => SwarmPhase::Downloading,
        };
        self.note_swarm(
            id,
            Swarm {
                phase,
                up: status.up.into(),
                uploaded: status.uploaded,
                peers: status.peers.unsigned_abs(),
                seeds: status.seeds.unsigned_abs(),
                checked: status.checked,
            },
        );
    }

    fn learn_files(&self, id: DownloadId, files: &[TorrentFile], name: &str) -> Result<(), StoreError> {
        self.store().save_torrent_files(id, files)?;
        let total = files.iter().filter(|file| file.priority > 0).map(|file| file.size).sum();
        let facts = ServerFacts { total_bytes: Some(total), ..ServerFacts::default() };
        self.on_facts(id, &facts, &root_of(files, name))
    }

    fn read_files(&self, session: &Session, hash: &str) -> Vec<TorrentFile> {
        session
            .files(hash)
            .unwrap_or_default()
            .into_iter()
            .map(|file| TorrentFile { path: file.path, size: file.size, done: file.done, priority: file.priority })
            .collect()
    }

    fn begin_seeding(
        self: &Arc<Self>,
        id: DownloadId,
        session: &Session,
        hash: &str,
        status: &StatusRow,
    ) -> Result<(), StoreError> {
        self.keep_progress(id, session, hash, status);
        let now = self.clock.now();
        let (first, download) = {
            let mut store = self.store();
            let first = !store.torrent(id)?.finished;
            store.finish_torrent(id, now)?;
            if store.get(id)?.status != Status::Seeding {
                store.set_status(id, Status::Verifying, now)?;
                store.set_status(id, Status::Seeding, now)?;
            }
            (first, store.get(id)?)
        };
        self.mark_seeding(id, true);
        self.changed(vec![download.clone()]);
        if first {
            self.after_download(&download);
        }
        self.wake.notify_one();
        Ok(())
    }

    fn has_shared_enough(&self, status: &StatusRow, options: &Options) -> bool {
        let Ok(settings) = self.store().settings() else { return false };
        let ratio = options.ratio_percent.or(settings.torrents.ratio_percent);
        let by_ratio = ratio
            .is_some_and(|percent| i128::from(status.uploaded) * 100 >= i128::from(status.total) * i128::from(percent));
        let by_time =
            settings.torrents.seed_minutes.is_some_and(|minutes| status.seeding_seconds >= i64::from(minutes) * 60);
        by_ratio || by_time
    }

    fn keep_progress(&self, id: DownloadId, session: &Session, hash: &str, status: &StatusRow) {
        let files = self.read_files(session, hash);
        let mut store = self.store();
        let kept = store.save_torrent_progress(id, status.done, status.uploaded);
        let listed = if files.is_empty() { Ok(()) } else { store.save_torrent_files(id, &files) };
        if let Err(error) = kept.and(listed) {
            tracing::warn!(%error, "the progress of a torrent could not be saved");
        }
    }

    async fn put_away(
        &self,
        id: DownloadId,
        session: &Session,
        hash: &str,
        events: &mut mpsc::UnboundedReceiver<Event>,
    ) {
        let _ = session.pause(hash);
        if let Some(status) = session.statuses().into_iter().find(|status| status.hash == hash)
            && status.has_metadata
        {
            self.keep_progress(id, session, hash, &status);
        }
        if session.save(hash).is_ok() {
            let answer = async {
                while let Some(event) = events.recv().await {
                    match event {
                        Event::Saved { data, .. } => return Some(data),
                        Event::NothingToSave { .. } => return None,
                        _ => {}
                    }
                }
                None
            };
            match tokio::time::timeout(SAVE_WITHIN, answer).await {
                Ok(Some(data)) => {
                    if let Err(error) = self.store().save_torrent_resume(id, &data) {
                        tracing::warn!(%error, "a torrent could not be saved");
                    }
                }
                Ok(None) => {}
                Err(_) => tracing::warn!("a torrent did not save its state in time"),
            }
        }
        if session.remove(hash, false).is_ok() {
            let gone = async {
                while let Some(event) = events.recv().await {
                    if matches!(event, Event::Removed { .. }) {
                        return;
                    }
                }
            };
            let _ = tokio::time::timeout(SAVE_WITHIN, gone).await;
        }
    }

    pub fn torrent_port(&self) -> Option<u16> {
        locked(&self.torrents.session).as_ref().map(Session::port).filter(|port| *port > 0)
    }

    pub fn torrent_details(&self, id: DownloadId) -> AppResult<TorrentDetails> {
        let record = self.store().torrent(id)?;
        let session = locked(&self.torrents.session).clone();
        let mut details = TorrentDetails {
            hash: record.hash.clone(),
            uploaded: record.uploaded,
            files: record.files,
            peers: Vec::new(),
            trackers: Vec::new(),
        };
        let Some(session) = session else { return Ok(details) };
        let hash = record.hash.as_str();
        let files = self.read_files(&session, hash);
        if !files.is_empty() {
            details.files = files;
        }
        let count = |value: i32| u32::try_from(value).ok();
        details.peers = session
            .peers(hash)
            .unwrap_or_default()
            .into_iter()
            .map(|peer| TorrentPeer {
                address: peer.address,
                client: peer.client,
                down: peer.down.into(),
                up: peer.up.into(),
                progress: peer.progress / 100,
                encrypted: peer.encrypted,
                incoming: peer.incoming,
            })
            .collect();
        details.peers.sort_by_key(|peer| std::cmp::Reverse(peer.down + peer.up));
        details.trackers = session
            .trackers(hash)
            .unwrap_or_default()
            .into_iter()
            .map(|tracker| TorrentTracker {
                url: tracker.url,
                working: tracker.working,
                tried: tracker.tried,
                seeds: count(tracker.seeds),
                peers: count(tracker.peers),
                message: tracker.message,
            })
            .collect();
        if let Some(status) = session.statuses().into_iter().find(|status| status.hash == hash) {
            details.uploaded = status.uploaded;
        }
        Ok(details)
    }

    pub fn choose_torrent_files(&self, id: DownloadId, priorities: Vec<u8>) -> AppResult<()> {
        if priorities.iter().all(|priority| *priority == 0) {
            return Err(AppError::new(ErrorCode::Input, "Choose at least one file."));
        }
        let (record, mut options) = {
            let store = self.store();
            (store.torrent(id)?, store.options(id)?)
        };
        if record.files.len() != priorities.len() {
            return Err(AppError::new(ErrorCode::Input, "The list of files has changed."));
        }
        let mut files = record.files;
        for (file, priority) in files.iter_mut().zip(&priorities) {
            file.priority = (*priority).min(7);
        }
        let total = files.iter().filter(|file| file.priority > 0).map(|file| file.size).sum();
        options.files = Some(priorities.clone());
        let download = {
            let mut store = self.store();
            store.set_options(id, &options)?;
            store.save_torrent_files(id, &files)?;
            store.set_server_facts(id, &ServerFacts { total_bytes: Some(total), ..ServerFacts::default() })?;
            store.get(id)?
        };
        if let Some(session) = locked(&self.torrents.session).clone() {
            let _ = session.choose(&record.hash, &priorities).and_then(|()| session.announce(&record.hash));
        }
        self.changed(vec![download]);
        Ok(())
    }

    pub fn torrent_action(&self, id: DownloadId, action: TorrentAction) -> AppResult<()> {
        let hash = self.store().torrent(id)?.hash;
        let session = locked(&self.torrents.session).clone();
        let done = session.ok_or_else(|| TorrentError("not running".into())).and_then(|session| match action {
            TorrentAction::Recheck => session.recheck(&hash),
            TorrentAction::AskTrackers => session.announce(&hash),
        });
        done.map_err(|_| AppError::new(ErrorCode::NotPossibleNow, "Resume this torrent first."))
    }

    pub(crate) fn follow_torrent_options(&self, id: DownloadId, options: &Options) {
        let Ok(record) = self.store().torrent(id) else { return };
        if let Some(session) = locked(&self.torrents.session).clone() {
            self.apply_torrent_options(&session, &record.hash, options);
        }
    }
}

fn disk_failure(reason: String) -> Failure {
    let text = reason.to_lowercase();
    let kind = if text.contains("no space") || text.contains("disk full") || text.contains("not enough space") {
        FailureKind::DiskFull
    } else {
        FailureKind::Disk
    };
    Failure { kind, detail: reason }
}
