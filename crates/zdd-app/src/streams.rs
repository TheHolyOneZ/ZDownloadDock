use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::time::Instant;
use url::Url;
use zdd_core::{ServerFacts, StreamWish};
use zdd_http::{Finished, Job, Outcome, TransferError, Want, fetch, part_path, publish};
use zdd_stream::{Choice, Fetch, Menu, Opened, Part, Plan, Shape, StreamError, Track};

use crate::engine::{AppEvent, Engine};
use crate::{AppError, AppResult, ErrorCode};

const LARGEST_LIST: usize = 32 * 1024 * 1024;
const LARGEST_PART: usize = 96 * 1024 * 1024;
const SLICE: u64 = 8 * 1024 * 1024;
const TELL_EVERY: Duration = Duration::from_secs(2);
const HOPELESS_TRIES: u32 = 3;
const VIDEO_ENDINGS: [&str; 4] = ["mp4", "m4a", "ts", "aac"];
const DULL_NAMES: [&str; 11] =
    ["master", "index", "playlist", "manifest", "main", "video", "stream", "chunklist", "prog_index", "hls", "dash"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StreamQuality {
    pub id: String,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub bandwidth: Option<i64>,
    pub bytes: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StreamSound {
    pub id: String,
    pub name: String,
    pub language: Option<String>,
    pub usual: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StreamMenu {
    pub name: String,
    pub seconds: Option<f64>,
    pub qualities: Vec<StreamQuality>,
    pub sounds: Vec<StreamSound>,
}

pub(crate) fn name_of_stream(link: &Url) -> String {
    let parts: Vec<&str> = link.path_segments().into_iter().flatten().filter(|part| !part.is_empty()).collect();
    let decoded = |part: &str| percent_encoding::percent_decode_str(part).decode_utf8_lossy().into_owned();
    let plain = |part: &str| {
        let text = decoded(part);
        let stem = [".m3u8", ".mpd", ".mp4", ".ism"].iter().fold(text.as_str(), |text, end| text.trim_end_matches(end));
        stem.to_owned()
    };
    let speaks = |text: &String| text.len() > 2 && !DULL_NAMES.contains(&text.to_lowercase().as_str());
    let found = parts.iter().rev().map(|part| plain(part)).find(speaks);
    zdd_core::file_name::component(&found.unwrap_or_else(|| link.host_str().unwrap_or("Video").to_owned()))
}

pub(crate) fn named_video(name: String) -> String {
    let ending = Path::new(&name).extension().map(|ending| ending.to_string_lossy().to_lowercase());
    let known = ending.is_some_and(|ending| VIDEO_ENDINGS.contains(&ending.as_str()));
    if known { name } else { format!("{name}.mp4") }
}

fn wrong(error: &StreamError) -> TransferError {
    match error {
        StreamError::Network(text) => TransferError::Network(text.clone()),
        StreamError::Disk(text) => TransferError::Disk(std::io::Error::other(text.clone()).into()),
        other => TransferError::Stream(other.to_string()),
    }
}

struct Reader<'a>(&'a Job);

impl Fetch for Reader<'_> {
    async fn get(&self, url: &Url) -> Result<(Url, Vec<u8>), String> {
        let want = Want { range: None, most: LARGEST_LIST, turn: 0, counts: false };
        let answer = fetch(self.0, url, want).await.map_err(|error| error.failure().detail)?;
        if answer.status >= 400 {
            return Err(format!("the server answered {}", answer.status));
        }
        Ok((answer.url, answer.body))
    }
}

async fn open(job: &Job) -> Result<Opened, TransferError> {
    let want = Want { range: None, most: LARGEST_LIST, turn: 0, counts: false };
    let answer = fetch(job, &job.url, want).await?;
    if answer.status >= 400 {
        return Err(TransferError::Status(answer.status));
    }
    zdd_stream::open(&answer.url, &answer.body).map_err(|error| wrong(&error))
}

async fn sliced(job: &Job, track: Track) -> Result<(Track, Option<u64>), TransferError> {
    let [whole] = track.parts.as_slice() else { return Ok((track, None)) };
    if !track.whole_file {
        return Ok((track, None));
    }
    let want = Want { range: Some((0, 1)), most: 16, turn: 0, counts: false };
    let answer = fetch(job, &whole.link, want).await?;
    let size = answer.header("content-range").and_then(|text| text.rsplit('/').next()?.parse::<u64>().ok());
    let size = size.filter(|size| *size > 0).ok_or(TransferError::Nonsense("a file without a size"))?;
    let count = size.div_ceil(SLICE);
    let part = |at: u64| Part {
        range: Some((at * SLICE, ((at + 1) * SLICE).min(size))),
        seconds: whole.seconds / count as f64,
        ..whole.clone()
    };
    Ok((Track { parts: (0..count).map(part).collect(), ..track.clone() }, Some(size)))
}

fn fingerprint(plan: &Plan, wish: &StreamWish) -> String {
    let mut sum = Sha256::new();
    for part in plan.tracks.iter().flat_map(|track| &track.parts) {
        sum.update(format!("{} {:?}\n", part.link.path(), part.range));
    }
    let tracks: Vec<usize> = plan.tracks.iter().map(|track| track.parts.len()).collect();
    format!("{:?} {:?} {tracks:?} {:?}", wish.quality, wish.sound, sum.finalize())
}

struct Work {
    job: Job,
    plan: Plan,
    folder: PathBuf,
    waiting: Mutex<VecDeque<(usize, usize)>>,
    keys: tokio::sync::Mutex<Vec<(Url, Vec<u8>)>>,
    done: AtomicU64,
    done_millis: AtomicU64,
}

impl Work {
    fn file(&self, track: usize, part: usize) -> PathBuf {
        self.folder.join(format!("{track}-{part:06}"))
    }

    fn next(&self) -> Option<(usize, usize)> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner).pop_front()
    }

    fn finished(&self, part: &Part, bytes: u64) {
        let done = self.done.fetch_add(bytes, Ordering::Relaxed) + bytes;
        self.done_millis.fetch_add((part.seconds * 1000.0) as u64, Ordering::Relaxed);
        self.job.live.done.store(done, Ordering::Relaxed);
    }

    async fn key(&self, link: &Url) -> Result<Vec<u8>, TransferError> {
        let mut keys = self.keys.lock().await;
        if let Some((_, key)) = keys.iter().find(|(known, _)| known == link) {
            return Ok(key.clone());
        }
        let want = Want { range: None, most: 64, turn: 0, counts: false };
        let answer = fetch(&self.job, link, want).await?;
        if answer.status >= 400 {
            return Err(TransferError::Stream("The key of this stream is not given out.".into()));
        }
        keys.push((link.clone(), answer.body.clone()));
        Ok(answer.body)
    }

    async fn load(&self, track: usize, number: usize, turn: usize) -> Result<u64, TransferError> {
        let part = &self.plan.tracks[track].parts[number];
        let want = Want { range: part.range, most: LARGEST_PART, turn, counts: true };
        let mut data = fetch(&self.job, &part.link, want).await?.body;
        let bytes = data.len() as u64;
        if let Some(key) = &part.key {
            let secret = self.key(&key.link).await?;
            zdd_stream::unlock(&mut data, &secret, &key.iv).map_err(|error| wrong(&error))?;
        }
        let target = self.file(track, number);
        let fresh = target.with_extension("new");
        let written = tokio::task::spawn_blocking(move || {
            fs::write(&fresh, data)?;
            fs::rename(fresh, target)
        });
        written.await.map_err(|error| TransferError::Ledger(error.to_string()))?.map_err(zdd_http::DiskError)?;
        Ok(bytes)
    }

    async fn work(&self, worker: usize) -> Result<(), TransferError> {
        while let Some((track, number)) = self.next() {
            let mut tries = 0;
            loop {
                let error = match self.load(track, number, worker + tries as usize).await {
                    Ok(bytes) => {
                        self.finished(&self.plan.tracks[track].parts[number], bytes);
                        break;
                    }
                    Err(error) => error,
                };
                tries += 1;
                let most = if error.is_temporary() { self.job.retries.max(1) } else { HOPELESS_TRIES };
                let is_final = matches!(error, TransferError::Disk(_) | TransferError::Stream(_));
                if is_final || tries >= most {
                    return Err(error);
                }
                let pause = Duration::from_millis(400) * 2u32.saturating_pow(tries.min(8));
                tokio::time::sleep(pause.min(self.job.longest_pause)).await;
            }
        }
        Ok(())
    }

    fn estimate(&self, exact: Option<u64>) -> Option<u64> {
        if exact.is_some() {
            return exact;
        }
        let (done, millis) = (self.done.load(Ordering::Relaxed), self.done_millis.load(Ordering::Relaxed));
        let whole: f64 = self.plan.tracks.iter().map(Track::seconds).sum();
        if done > 0 && millis > 2000 {
            return Some((done as f64 * whole * 1000.0 / millis as f64) as u64).map(|total| total.max(done));
        }
        let seconds = self.plan.tracks.first().map(Track::seconds)?;
        self.plan.bandwidth.map(|bits| (bits as f64 / 8.0 * seconds) as u64)
    }
}

fn ffmpeg() -> Option<PathBuf> {
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    std::env::split_paths(&std::env::var_os("PATH")?).map(|folder| folder.join(name)).find(|path| path.is_file())
}

async fn remux(program: &Path, tracks: &[(Shape, PathBuf)], target: &Path) -> bool {
    let mut command = tokio::process::Command::new(program);
    command.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"]);
    for (shape, track) in tracks {
        let format = match shape {
            Shape::Ts => "mpegts",
            Shape::Aac => "aac",
            Shape::Mp4 | Shape::Unknown => "mov",
        };
        command.args(["-protocol_whitelist", "file", "-f", format]).arg("-i").arg(track);
    }
    command.args(["-map", "0:v?", "-map"]).arg(if tracks.len() > 1 { "1:a" } else { "0:a?" });
    command.args(["-c", "copy", "-movflags", "+faststart", "-f", "mp4"]).arg(target);
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let ended = command.status().await;
    ended.is_ok_and(|status| status.success()) && fs::metadata(target).is_ok_and(|found| found.len() > 0)
}

struct Built {
    files: Vec<(PathBuf, String)>,
    apart: bool,
}

async fn build(work: &Work) -> Result<Built, TransferError> {
    let sizes: Vec<usize> = work.plan.tracks.iter().map(|track| track.parts.len()).collect();
    let folder = work.folder.clone();
    let joined = tokio::task::spawn_blocking(move || {
        let mut tracks = Vec::new();
        for (track, count) in sizes.into_iter().enumerate() {
            let parts: Vec<PathBuf> = (0..count).map(|part| folder.join(format!("{track}-{part:06}"))).collect();
            let whole = folder.join(format!("track{track}"));
            zdd_stream::join(&parts.iter().map(PathBuf::as_path).collect::<Vec<_>>(), &whole)?;
            tracks.push((zdd_stream::shape_of(&whole)?, whole));
        }
        Ok::<_, StreamError>(tracks)
    });
    let failed = |error: tokio::task::JoinError| TransferError::Ledger(error.to_string());
    let tracks = joined.await.map_err(failed)?.map_err(|error| wrong(&error))?;
    if tracks.iter().any(|(shape, _)| *shape == Shape::Unknown) {
        return Err(TransferError::Stream("The server sent something that is not a video.".into()));
    }
    let paths: Vec<PathBuf> = tracks.iter().map(|(_, path)| path.clone()).collect();
    let whole = work.folder.join("whole");
    if tracks.iter().any(|(shape, _)| *shape != Shape::Aac)
        && let Some(program) = ffmpeg()
        && remux(&program, &tracks, &whole).await
    {
        return Ok(Built { files: vec![(whole, "mp4".into())], apart: false });
    }
    if let [(shape, only)] = tracks.as_slice() {
        return Ok(Built { files: vec![(only.clone(), shape.ending().into())], apart: false });
    }
    let (inputs, target) = (paths.clone(), whole.clone());
    let merged = tokio::task::spawn_blocking(move || {
        zdd_stream::merge(&inputs.iter().map(PathBuf::as_path).collect::<Vec<_>>(), &target)
    });
    match merged.await.map_err(failed)? {
        Ok(()) => Ok(Built { files: vec![(whole, "mp4".into())], apart: false }),
        Err(StreamError::Unmergeable) => {
            let named = |(at, (shape, path)): (usize, &(Shape, PathBuf))| {
                (path.clone(), if at == 0 { shape.ending().to_owned() } else { format!("sound.{}", shape.ending()) })
            };
            Ok(Built { files: tracks.iter().enumerate().map(named).collect(), apart: true })
        }
        Err(error) => Err(wrong(&error)),
    }
}

impl Engine {
    pub(crate) async fn stream_menu(self: &Arc<Self>, link: &Url) -> AppResult<StreamMenu> {
        let engine = Arc::clone(self);
        let target = link.to_string();
        let job = tokio::task::spawn_blocking(move || engine.peek_job(&target, zdd_core::Options::default()));
        let told = |error: &TransferError| {
            let text = error.to_string();
            let mut letters = text.chars();
            let first = letters.next().map(|letter| letter.to_uppercase().to_string()).unwrap_or_default();
            AppError::new(ErrorCode::Network, format!("{first}{}", letters.as_str()))
        };
        let job = job.await.map_err(|error| AppError::new(ErrorCode::NotPossibleNow, error.to_string()))?;
        let Menu { mut qualities, sounds, seconds } =
            open(&job.map_err(|error| told(&error))?).await.map_err(|error| told(&error))?.menu;
        qualities.sort_by_key(|one| std::cmp::Reverse((one.height, one.bandwidth)));
        let signed = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
        let mut heard: Vec<StreamSound> = Vec::new();
        for sound in sounds {
            if !heard.iter().any(|known| known.name == sound.name && known.language == sound.language) {
                let (id, name, language, usual) = (sound.id, sound.name, sound.language, sound.usual);
                heard.push(StreamSound { id, name, language, usual });
            }
        }
        Ok(StreamMenu {
            name: name_of_stream(link),
            seconds,
            qualities: qualities
                .into_iter()
                .map(|one| StreamQuality {
                    bytes: one.bandwidth.zip(seconds).map(|(bits, seconds)| (bits as f64 / 8.0 * seconds) as i64),
                    bandwidth: one.bandwidth.map(signed),
                    id: one.id,
                    height: one.height,
                    fps: one.fps,
                })
                .collect(),
            sounds: heard,
        })
    }

    pub(crate) async fn run_stream(
        self: &Arc<Self>,
        mut job: Job,
        name: String,
        wish: StreamWish,
    ) -> Result<Outcome, TransferError> {
        let stop = job.stop.clone();
        let prepared = tokio::select! {
            () = stop.cancelled() => return Ok(Outcome::Stopped),
            prepared = async {
                let opened = open(&job).await?;
                let choice = Choice { quality: wish.quality.clone(), sound: wish.sound.clone() };
                let mut plan =
                    zdd_stream::plan(&opened, &choice, &Reader(&job)).await.map_err(|error| wrong(&error))?;
                let mut exact = Some(0);
                for track in &mut plan.tracks {
                    let (next, size) = sliced(&job, track.clone()).await?;
                    *track = next;
                    exact = exact.zip(size).map(|(sum, size)| sum + size);
                }
                Ok::<_, TransferError>((plan, exact))
            } => prepared,
        };
        let (plan, exact) = prepared?;
        let facts = |total: Option<u64>| ServerFacts {
            total_bytes: total.and_then(|total| i64::try_from(total).ok()),
            accepts_ranges: Some(true),
            ..ServerFacts::default()
        };
        let mut name = name;
        if let Some(place) = job.ledger.place(&facts(None), &name)? {
            job.directory = place.directory;
            name = place.name;
            job.connections = place.connections.unwrap_or(job.connections);
        }
        let folder = part_path(&job.directory, &name, &job.tag);
        let mark = fingerprint(&plan, &wish);
        let known = {
            let (folder, mark) = (folder.clone(), mark.clone());
            tokio::task::spawn_blocking(move || {
                let list = folder.join("plan");
                if fs::read_to_string(&list).ok().as_deref() != Some(&mark) {
                    let _ = fs::remove_dir_all(&folder);
                    fs::create_dir_all(&folder)?;
                    fs::write(&list, mark)?;
                }
                let sizes = fs::read_dir(&folder)?.flatten().filter_map(|entry| {
                    let name = entry.file_name().into_string().ok()?;
                    Some((name, entry.metadata().ok()?.len()))
                });
                Ok::<_, std::io::Error>(sizes.collect::<std::collections::HashMap<_, _>>())
            })
        };
        let known = known.await.map_err(|error| TransferError::Ledger(error.to_string()))?;
        let known = known.map_err(zdd_http::DiskError)?;
        let work = Arc::new(Work {
            job,
            plan,
            folder,
            waiting: Mutex::default(),
            keys: tokio::sync::Mutex::default(),
            done: AtomicU64::new(0),
            done_millis: AtomicU64::new(0),
        });
        let longest = work.plan.tracks.iter().map(|track| track.parts.len()).max().unwrap_or(0);
        for number in 0..longest {
            for (at, track) in work.plan.tracks.iter().enumerate().filter(|(_, track)| number < track.parts.len()) {
                match known.get(&format!("{at}-{number:06}")) {
                    Some(size) => work.finished(&track.parts[number], *size),
                    None => {
                        work.waiting.lock().unwrap_or_else(PoisonError::into_inner).push_back((at, number));
                    }
                }
            }
        }
        let tell = |total: Option<u64>| work.job.ledger.facts(&facts(total), &name).map_err(TransferError::Ledger);
        let mut shown = work.estimate(exact);
        tell(shown)?;
        let mut workers = tokio::task::JoinSet::new();
        for worker in 0..work.job.connections.max(1) {
            let work = Arc::clone(&work);
            workers.spawn(async move { work.work(worker).await });
        }
        let mut told = Instant::now();
        loop {
            work.job.live.connections.store(workers.len() as u32, Ordering::Relaxed);
            tokio::select! {
                () = stop.cancelled() => {
                    workers.shutdown().await;
                    work.job.live.connections.store(0, Ordering::Relaxed);
                    return Ok(Outcome::Stopped);
                }
                ended = workers.join_next() => match ended {
                    None => break,
                    Some(Ok(Ok(()))) => {}
                    Some(Ok(Err(error))) => return Err(error),
                    Some(Err(error)) => return Err(TransferError::Ledger(error.to_string())),
                },
                () = tokio::time::sleep(TELL_EVERY) => {}
            }
            let now = work.estimate(exact);
            let moved = match (shown, now) {
                (Some(before), Some(now)) => before.abs_diff(now) > before / 40,
                (before, now) => before != now,
            };
            if moved && told.elapsed() >= TELL_EVERY {
                told = Instant::now();
                shown = now;
                tell(shown)?;
            }
        }
        work.job.live.connections.store(0, Ordering::Relaxed);
        work.job.ledger.checking().map_err(TransferError::Ledger)?;
        let built = tokio::select! {
            () = stop.cancelled() => return Ok(Outcome::Stopped),
            built = build(&work) => built?,
        };
        let (folder, directory) = (work.folder.clone(), work.job.directory.clone());
        let stem = VIDEO_ENDINGS
            .iter()
            .find_map(|ending| name.strip_suffix(ending)?.strip_suffix('.'))
            .unwrap_or(&name)
            .to_owned();
        let apart = built.apart;
        let finished = tokio::task::spawn_blocking(move || {
            let mut first = None;
            let mut bytes = 0;
            for (file, ending) in built.files {
                let name = format!("{stem}.{ending}");
                bytes += fs::metadata(&file).map_err(zdd_http::DiskError)?.len();
                let path = publish(&file, &directory, &name)?;
                first.get_or_insert(path);
            }
            let _ = fs::remove_dir_all(&folder);
            let path = first.ok_or(TransferError::Nonsense("nothing at all"))?;
            Ok::<_, TransferError>(Finished { path, bytes })
        });
        let finished = finished.await.map_err(|error| TransferError::Ledger(error.to_string()))??;
        if apart {
            self.emit(AppEvent::Notice {
                title: "Picture and sound are in two files".into(),
                detail: "Install ffmpeg and download it again to get one file.".into(),
            });
        }
        Ok(Outcome::Finished(finished))
    }
}
