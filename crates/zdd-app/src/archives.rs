use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use zdd_archive::{Done, PartSet, Request, SetKey, Unpacker, clean_up, looks_like_archive};
use zdd_core::{
    ArchiveProblem, ArchiveTrouble, Download, DownloadId, DownloadKind, ExtractionId, ExtractionProgress,
    ExtractionState, HookEvent, Status,
};
use zdd_store::{ExtractionRecord, NewExtraction, Unpacked};

use crate::access::blocking;
use crate::engine::{AppEvent, Engine};
use crate::{AppError, AppResult, ErrorCode};

const TELL_EVERY: Duration = Duration::from_millis(250);
const MOST_PASSWORDS: usize = 300;
const LONGEST_PASSWORD: usize = 500;
const VAULT_PIECE: usize = 900;
const MOST_IN_ONE_DOWNLOAD: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ExtractionAction {
    Stop,
    Start,
    StartAnyway,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wish {
    Run,
    Stop,
    Remove,
    Quit,
}

struct Try {
    password: String,
    saved: bool,
}

struct Working {
    stop: CancellationToken,
    wish: Wish,
}

pub(crate) struct Archives {
    unpacker: Unpacker,
    working: Mutex<HashMap<ExtractionId, Working>>,
    typed: Mutex<Vec<String>>,
    tries: Mutex<HashMap<ExtractionId, Try>>,
    planning: Mutex<()>,
    pub(crate) ended: Notify,
}

impl Archives {
    pub(crate) fn new(unpacker: Unpacker) -> Self {
        Self {
            unpacker,
            working: Mutex::default(),
            typed: Mutex::default(),
            tries: Mutex::default(),
            planning: Mutex::default(),
            ended: Notify::new(),
        }
    }

    fn working(&self) -> MutexGuard<'_, HashMap<ExtractionId, Working>> {
        self.working.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn typed(&self) -> MutexGuard<'_, Vec<String>> {
        self.typed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tries(&self) -> MutexGuard<'_, HashMap<ExtractionId, Try>> {
        self.tries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn planning(&self) -> MutexGuard<'_, ()> {
        self.planning.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.working().is_empty()
    }

    pub(crate) fn stop_all(&self) {
        for working in self.working().values_mut() {
            if working.wish == Wish::Run {
                working.wish = Wish::Quit;
            }
            working.stop.cancel();
        }
    }
}

struct Found {
    set: PartSet,
    path: String,
    name: String,
    packed_bytes: i64,
}

fn look(path: &Path) -> io::Result<Found> {
    let set = PartSet::find(path)?;
    let first = set.parts.first().cloned().unwrap_or_else(|| path.to_owned());
    let packed = set.parts.iter().map(|part| fs::metadata(part).map(|found| found.len())).sum::<io::Result<u64>>()?;
    Ok(Found {
        path: first.to_string_lossy().into_owned(),
        name: first.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
        packed_bytes: i64::try_from(packed).unwrap_or(i64::MAX),
        set,
    })
}

fn same_set(a: &Path, b: &Path) -> bool {
    let key = |path: &Path| path.file_name().and_then(|name| SetKey::of(&name.to_string_lossy()));
    a == b || (a.parent() == b.parent() && key(a).is_some() && key(a) == key(b))
}

fn covers(record: &ExtractionRecord, download: &Download) -> bool {
    match record.shown.finished_at {
        None => true,
        Some(ended) => record.shown.download == Some(download.id) || download.finished_at.is_some_and(|at| ended >= at),
    }
}

fn missing(name: String) -> ArchiveProblem {
    ArchiveProblem::new(ArchiveTrouble::MissingPart, name)
}

impl Engine {
    pub(crate) fn recover_archives(&self) -> AppResult<()> {
        let broken = self.store().recover_extractions()?;
        for broken in broken {
            clean_up(Path::new(&broken.folder), &broken.shown.id.0.to_string());
        }
        Ok(())
    }

    fn archives_of(&self, download: &Download) -> AppResult<Vec<PathBuf>> {
        let folder = Path::new(&download.directory);
        let mut files = if download.kind == DownloadKind::Torrent {
            let record = self.store().torrent(download.id)?;
            record.files.iter().filter(|file| file.priority > 0).map(|file| folder.join(&file.path)).collect()
        } else {
            vec![folder.join(&download.name)]
        };
        files.retain(|path| {
            path.file_name().is_some_and(|name| looks_like_archive(&name.to_string_lossy())) && path.is_file()
        });
        files.truncate(MOST_IN_ONE_DOWNLOAD);
        Ok(files)
    }

    fn unfinished_sibling(&self, path: &Path) -> AppResult<Option<String>> {
        let all = self.store().list()?;
        let open = all.into_iter().filter(|other| !matches!(other.status, Status::Completed | Status::Seeding));
        Ok(open
            .filter(|other| other.kind != DownloadKind::Torrent)
            .find(|other| same_set(&Path::new(&other.directory).join(&other.name), path))
            .map(|other| other.name))
    }

    pub(crate) fn after_download(self: &Arc<Self>, download: &Download) {
        self.call_out(HookEvent::Finished, download);
        self.tell_plugins(download);
        if let Err(error) = self.look_for_archives(download) {
            tracing::warn!(%error, id = %download.id, "a finished download could not be checked for archives");
        }
    }

    fn look_for_archives(self: &Arc<Self>, download: &Download) -> AppResult<()> {
        let files = self.archives_of(download)?;
        if files.is_empty() {
            return Ok(());
        }
        let _alone = self.archives.planning();
        let (options, settings, known) = {
            let store = self.store();
            (store.options(download.id)?, store.settings()?, store.extractions()?)
        };
        let wanted = options.extract.unwrap_or(settings.archives.automatic);
        let mut done: Vec<PathBuf> = Vec::new();
        for file in files {
            if done.iter().any(|other| same_set(other, &file)) {
                continue;
            }
            done.push(file.clone());
            let mut mine = known.iter().filter(|record| same_set(Path::new(&record.shown.path), &file));
            if let Some(waiting) = mine.clone().find(|record| record.shown.state == ExtractionState::Waiting) {
                self.look_again(waiting)?;
            } else if wanted && !mine.any(|record| covers(record, download)) {
                self.plan(&file, Some(download), false)?;
            }
        }
        Ok(())
    }

    fn plan(self: &Arc<Self>, file: &Path, download: Option<&Download>, now: bool) -> AppResult<ExtractionId> {
        let found = look(file)
            .map_err(|error| AppError::new(ErrorCode::NotFound, format!("The archive could not be read: {error}")))?;
        let settings = self.store().settings()?;
        let torrent = download.is_some_and(|download| download.kind == DownloadKind::Torrent);
        let beside = match download {
            Some(download) if torrent => PathBuf::from(&download.directory),
            _ => file.parent().unwrap_or(Path::new(".")).to_owned(),
        };
        let own = match download {
            Some(download) => self.store().options(download.id)?.extract_to,
            None => None,
        };
        let folder = own.or(settings.archives.place).map_or(beside, PathBuf::from);
        let sibling = if now { None } else { self.unfinished_sibling(file)? };
        let waits = found.set.missing.clone().or(sibling);
        let record = {
            let mut store = self.store();
            let record = store.add_extraction(&NewExtraction {
                download: download.map(|download| download.id),
                name: found.name,
                path: found.path,
                folder: folder.to_string_lossy().into_owned(),
                parts: u32::try_from(found.set.parts.len()).unwrap_or(1).max(1),
                packed_bytes: found.packed_bytes,
                keep_parts: torrent,
                state: if waits.is_some() { ExtractionState::Waiting } else { ExtractionState::Queued },
                created_at: self.clock.now(),
            })?;
            match waits {
                Some(name) => store.set_extraction_state(
                    record.shown.id,
                    ExtractionState::Waiting,
                    Some(&missing(name)),
                    self.clock.now(),
                )?,
                None => record,
            }
        };
        let id = record.shown.id;
        self.show(record);
        self.unpack_next();
        Ok(id)
    }

    fn look_again(self: &Arc<Self>, record: &ExtractionRecord) -> AppResult<()> {
        let path = Path::new(&record.shown.path);
        let id = record.shown.id;
        let waits = match look(path) {
            Ok(found) => {
                let parts = u32::try_from(found.set.parts.len()).unwrap_or(1).max(1);
                self.store().set_extraction_source(id, &found.path, &found.name, parts, found.packed_bytes)?;
                found.set.missing.or(self.unfinished_sibling(path)?).map(missing)
            }
            Err(error) => Some(ArchiveProblem::new(ArchiveTrouble::Gone, error.to_string())),
        };
        let state = if waits.is_some() { ExtractionState::Waiting } else { ExtractionState::Queued };
        self.move_on(id, state, waits.as_ref())?;
        self.unpack_next();
        Ok(())
    }

    fn move_on(&self, id: ExtractionId, state: ExtractionState, problem: Option<&ArchiveProblem>) -> AppResult<()> {
        let record = self.store().set_extraction_state(id, state, problem, self.clock.now())?;
        self.show(record);
        Ok(())
    }

    fn show(&self, record: ExtractionRecord) {
        self.emit(AppEvent::Extraction { extraction: Box::new(record.shown) });
    }

    pub fn extract_download(self: &Arc<Self>, id: DownloadId) -> AppResult<()> {
        let download = self.store().get(id)?;
        if !matches!(download.status, Status::Completed | Status::Seeding) {
            return Err(AppError::new(ErrorCode::NotPossibleNow, "This download is not finished yet."));
        }
        let files = self.archives_of(&download)?;
        if files.is_empty() {
            let why = if download.kind == DownloadKind::Torrent {
                format!("There is no archive in {}.", download.name)
            } else {
                format!("{} is no longer in its folder, or it is not an archive.", download.name)
            };
            return Err(AppError::new(ErrorCode::NotFound, why));
        }
        let mut done: Vec<PathBuf> = Vec::new();
        for file in files {
            if !done.iter().any(|other| same_set(other, &file)) {
                self.extract_now(&file, Some(&download))?;
                done.push(file);
            }
        }
        Ok(())
    }

    pub fn extract_file(self: &Arc<Self>, path: &Path) -> AppResult<()> {
        self.extract_now(path, None)
    }

    fn extract_now(self: &Arc<Self>, file: &Path, download: Option<&Download>) -> AppResult<()> {
        let _alone = self.archives.planning();
        let open = self.store().extractions()?.into_iter().find(|record| {
            let state = record.shown.state;
            state != ExtractionState::Done && same_set(Path::new(&record.shown.path), file)
        });
        match open {
            Some(record) if matches!(record.shown.state, ExtractionState::Queued | ExtractionState::Running) => Ok(()),
            Some(record) => self.restart(&record),
            None => self.plan(file, download, true).map(|_| ()),
        }
    }

    fn restart(self: &Arc<Self>, record: &ExtractionRecord) -> AppResult<()> {
        let id = record.shown.id;
        if let Ok(found) = look(Path::new(&record.shown.path)) {
            let parts = u32::try_from(found.set.parts.len()).unwrap_or(1).max(1);
            self.store().set_extraction_source(id, &found.path, &found.name, parts, found.packed_bytes)?;
            if let Some(name) = found.set.missing {
                return self.move_on(id, ExtractionState::Waiting, Some(&missing(name)));
            }
        }
        self.move_on(id, ExtractionState::Queued, None)?;
        self.unpack_next();
        Ok(())
    }

    pub fn act_on_extraction(self: &Arc<Self>, id: ExtractionId, action: ExtractionAction) -> AppResult<()> {
        let record = self.store().extraction(id)?;
        let wish = match action {
            ExtractionAction::Stop => Wish::Stop,
            ExtractionAction::Remove => Wish::Remove,
            ExtractionAction::Start | ExtractionAction::StartAnyway => {
                if matches!(record.shown.state, ExtractionState::Running | ExtractionState::Queued) {
                    return Ok(());
                }
                if action == ExtractionAction::StartAnyway {
                    self.store().allow_large_extraction(id)?;
                }
                return self.restart(&record);
            }
        };
        if let Some(working) = self.archives.working().get_mut(&id) {
            working.wish = wish;
            working.stop.cancel();
            return Ok(());
        }
        if wish == Wish::Remove {
            self.store().remove_extraction(id)?;
            self.emit(AppEvent::ExtractionRemoved { id });
            return Ok(());
        }
        if matches!(record.shown.state, ExtractionState::Queued | ExtractionState::Waiting) {
            self.move_on(id, ExtractionState::Stopped, None)?;
        }
        Ok(())
    }

    pub fn clear_extractions(&self) -> AppResult<()> {
        let done = self.store().extractions_in(ExtractionState::Done)?;
        for record in done {
            self.store().remove_extraction(record.shown.id)?;
            self.emit(AppEvent::ExtractionRemoved { id: record.shown.id });
        }
        Ok(())
    }

    pub(crate) fn unpack_next(self: &Arc<Self>) {
        if self.quitting.is_cancelled() {
            return;
        }
        let next = || -> AppResult<Vec<ExtractionRecord>> {
            let store = self.store();
            let at_once = store.settings()?.archives.at_once as usize;
            let mut queued = store.extractions_in(ExtractionState::Queued)?;
            drop(store);
            let mut working = self.archives.working();
            queued.retain(|record| !working.contains_key(&record.shown.id));
            queued.truncate(at_once.saturating_sub(working.len()));
            for record in &queued {
                working.insert(record.shown.id, Working { stop: CancellationToken::new(), wish: Wish::Run });
            }
            Ok(queued)
        };
        match next() {
            Ok(records) => records.into_iter().for_each(|record| self.begin_unpacking(record)),
            Err(error) => tracing::error!(%error, "the next archive could not be found"),
        }
    }

    fn begin_unpacking(self: &Arc<Self>, record: ExtractionRecord) {
        let engine = Arc::clone(self);
        tokio::spawn(async move {
            let id = record.shown.id;
            if let Err(error) = engine.unpack(record).await {
                tracing::error!(%error, id = id.0, "the end of an extraction could not be saved");
            }
            engine.archives.working().remove(&id);
            engine.archives.ended.notify_waiters();
            engine.unpack_next();
        });
    }

    async fn unpack(self: &Arc<Self>, record: ExtractionRecord) -> AppResult<()> {
        let id = record.shown.id;
        let Some(stop) = self.archives.working().get(&id).map(|working| working.stop.clone()) else {
            return Ok(());
        };
        let running = self.store().set_extraction_state(id, ExtractionState::Running, None, self.clock.now())?;
        self.show(running.clone());
        let engine = Arc::clone(self);
        let prepared = tokio::task::spawn_blocking(move || {
            let mut settings = engine.store().settings()?.archives;
            if let Some(download) = record.shown.download {
                let own = engine.store().options(download)?.remove_archive;
                settings.remove_after = own.unwrap_or(settings.remove_after);
            }
            Ok::<_, AppError>((settings, engine.archive_passwords(), look(Path::new(&record.shown.path))))
        });
        let (settings, passwords, found) =
            prepared.await.unwrap_or_else(|error| Err(AppError::new(ErrorCode::NotPossibleNow, error.to_string())))?;
        let result = match found {
            Err(_) => Some(Err(ArchiveProblem::new(ArchiveTrouble::Gone, "The archive is no longer in its folder."))),
            Ok(Found { set: PartSet { missing: Some(name), .. }, .. }) => Some(Err(missing(name))),
            Ok(found) => {
                let request = Request {
                    parts: found.set.parts.clone(),
                    title: found.set.title,
                    folder: PathBuf::from(&running.folder),
                    tag: id.0.to_string(),
                    passwords: passwords.clone(),
                    own_folder: settings.own_folder,
                    bold: running.bold,
                    durable: settings.remove_after && !running.keep_parts,
                };
                let shown = running.shown.clone();
                let mut told = Instant::now();
                let tell = |progress: zdd_archive::Progress| {
                    if told.elapsed() >= TELL_EVERY {
                        told = Instant::now();
                        let signed = |bytes: u64| i64::try_from(bytes).unwrap_or(i64::MAX);
                        let mut extraction = shown.clone();
                        extraction.progress = Some(ExtractionProgress {
                            done: signed(progress.done),
                            total: progress.total.map(signed),
                            file: progress.file,
                        });
                        self.emit(AppEvent::Extraction { extraction: Box::new(extraction) });
                    }
                };
                let result = self.archives.unpacker.unpack(request, &stop, tell).await;
                result.map(|result| result.map(|done| (done, found.set.parts)))
            }
        };
        let wish = self.archives.working().get(&id).map_or(Wish::Run, |working| working.wish);
        let tried = self.archives.tries().remove(&id);
        if let (Some(tried), Some(Err(problem))) = (tried, &result)
            && problem.kind == ArchiveTrouble::WrongPassword
        {
            let engine = Arc::clone(self);
            blocking(move || engine.forget_try(&tried)).await?;
        }
        match result {
            Some(Ok((done, parts))) => {
                let remove = settings.remove_after && !running.keep_parts;
                let engine = Arc::clone(self);
                tokio::task::spawn_blocking(move || engine.finish_unpacking(id, done, &parts, remove))
                    .await
                    .unwrap_or_else(|error| Err(AppError::new(ErrorCode::NotPossibleNow, error.to_string())))?;
            }
            Some(Err(problem)) => {
                tracing::info!(id = id.0, kind = problem.kind.as_str(), detail = problem.detail, "unpacking failed");
                let waits = problem.kind == ArchiveTrouble::MissingPart;
                let state = if waits { ExtractionState::Waiting } else { ExtractionState::Failed };
                self.move_on(id, state, Some(&problem))?;
            }
            None if wish == Wish::Quit => {
                self.move_on(id, ExtractionState::Queued, None)?;
            }
            None => self.move_on(id, ExtractionState::Stopped, None)?,
        }
        if wish == Wish::Remove {
            self.store().remove_extraction(id)?;
            self.emit(AppEvent::ExtractionRemoved { id });
        }
        Ok(())
    }

    fn finish_unpacking(&self, id: ExtractionId, done: Done, parts: &[PathBuf], remove: bool) -> AppResult<()> {
        let mut removed = remove;
        for part in parts.iter().filter(|_| remove) {
            if let Err(error) = fs::remove_file(part) {
                tracing::warn!(%error, part = %part.display(), "an unpacked archive could not be deleted");
                removed = false;
            }
        }
        let signed = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
        self.store().finish_extraction(
            id,
            &Unpacked {
                place: done.place.to_string_lossy().into_owned(),
                results: done.results.iter().map(|path| path.to_string_lossy().into_owned()).collect(),
                files: signed(done.files),
                bytes: signed(done.bytes),
                skipped: signed(done.skipped),
                removed,
            },
        )?;
        self.move_on(id, ExtractionState::Done, None)
    }

    pub fn extraction_result(&self, id: ExtractionId) -> AppResult<PathBuf> {
        let record = self.store().extraction(id)?.shown;
        let place = record.results.first().map(PathBuf::from).filter(|place| place.exists());
        let archive = || Some(PathBuf::from(&record.path)).filter(|path| path.exists());
        place.or_else(archive).ok_or_else(|| {
            AppError::new(ErrorCode::NotFound, format!("The files of {} are no longer in their folder.", record.name))
        })
    }

    pub(crate) fn unpacked_result(&self, download: DownloadId) -> Option<PathBuf> {
        let all = self.store().extractions().ok()?;
        all.iter()
            .filter(|record| record.shown.download == Some(download))
            .flat_map(|record| record.shown.results.first())
            .map(PathBuf::from)
            .find(|path| path.exists())
    }

    fn archive_passwords(&self) -> Vec<String> {
        let mut all = self.archives.typed().clone();
        for saved in self.password_list() {
            if !all.contains(&saved) {
                all.push(saved);
            }
        }
        all
    }

    pub async fn saved_archive_passwords(self: &Arc<Self>) -> AppResult<Vec<String>> {
        let engine = Arc::clone(self);
        blocking(move || Ok(engine.password_list())).await
    }

    fn password_list(&self) -> Vec<String> {
        let pieces = (0..).map_while(|index| self.passwords.read(&piece_key(index)).filter(|text| !text.is_empty()));
        pieces.flat_map(|text| serde_json::from_str::<Vec<String>>(&text).unwrap_or_default()).collect()
    }

    pub async fn save_archive_passwords(self: &Arc<Self>, list: Vec<String>) -> AppResult<bool> {
        let engine = Arc::clone(self);
        blocking(move || engine.keep_password_list(list)).await
    }

    fn keep_password_list(self: &Arc<Self>, list: Vec<String>) -> AppResult<bool> {
        let kept = self.write_password_list(list)?;
        self.retry_locked()?;
        Ok(kept)
    }

    fn write_password_list(&self, list: Vec<String>) -> AppResult<bool> {
        let mut clean: Vec<String> = Vec::new();
        for password in list {
            let password = password.trim_matches(['\r', '\n']).to_owned();
            if password.len() > LONGEST_PASSWORD {
                return Err(AppError::new(ErrorCode::Input, "One of the passwords is too long."));
            }
            if !password.is_empty() && !clean.contains(&password) {
                clean.push(password);
            }
        }
        if clean.len() > MOST_PASSWORDS {
            return Err(AppError::new(ErrorCode::Input, format!("The list can hold {MOST_PASSWORDS} passwords.")));
        }
        let mut pieces: Vec<Vec<String>> = Vec::new();
        for password in clean {
            let size = |piece: &[String]| piece.iter().map(|one| one.len() + 6).sum::<usize>();
            match pieces.last_mut().filter(|piece| size(piece) + password.len() < VAULT_PIECE) {
                Some(piece) => piece.push(password),
                None => pieces.push(vec![password]),
            }
        }
        let before = (0..).take_while(|index| self.passwords.read(&piece_key(*index)).is_some()).count();
        let mut kept = true;
        for (index, piece) in pieces.iter().enumerate() {
            let text = serde_json::to_string(piece).unwrap_or_default();
            kept &= self.passwords.keep(&piece_key(index), &text);
        }
        for index in pieces.len()..before {
            self.passwords.forget(&piece_key(index));
        }
        Ok(kept)
    }

    pub async fn unlock_archive(
        self: &Arc<Self>,
        id: ExtractionId,
        password: String,
        remember: bool,
    ) -> AppResult<bool> {
        let engine = Arc::clone(self);
        blocking(move || engine.try_password(id, password, remember)).await
    }

    fn try_password(self: &Arc<Self>, id: ExtractionId, password: String, remember: bool) -> AppResult<bool> {
        self.store().extraction(id)?;
        {
            let mut typed = self.archives.typed();
            typed.retain(|known| *known != password);
            typed.insert(0, password.clone());
        }
        let mut list = if remember { self.password_list() } else { Vec::new() };
        let saved = remember && !list.contains(&password);
        self.archives.tries().insert(id, Try { password: password.clone(), saved });
        if remember {
            list.insert(0, password);
            return self.keep_password_list(list);
        }
        self.retry_locked()?;
        Ok(false)
    }

    fn forget_try(self: &Arc<Self>, tried: &Try) -> AppResult<()> {
        self.archives.typed().retain(|known| *known != tried.password);
        if tried.saved {
            let mut list = self.password_list();
            list.retain(|known| *known != tried.password);
            self.write_password_list(list)?;
        }
        Ok(())
    }

    fn retry_locked(self: &Arc<Self>) -> AppResult<()> {
        let failed = self.store().extractions_in(ExtractionState::Failed)?;
        for record in failed {
            if record.shown.problem.as_ref().is_some_and(|problem| problem.kind.is_about_password()) {
                self.restart(&record)?;
            }
        }
        Ok(())
    }
}

fn piece_key(index: usize) -> String {
    format!("archive passwords {index}")
}
