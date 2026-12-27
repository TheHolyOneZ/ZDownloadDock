use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::runtime::Handle;
use tokio::sync::Semaphore;
use tokio::time::Instant;
use url::Url;
use zdd_core::{Checksum, Download, Found, FoundFile, FoundSite, FoundVersion, Header, Options};
use zdd_http::{Want, fetch};
use zdd_plugin::{Limits, PluginAbout, Web};

use crate::access::blocking;
use crate::engine::{AppEvent, Engine, create_private};
use crate::{AppError, AppResult, ErrorCode};

const LIST: &str = "plugins.json";
const LARGEST_FILE: u64 = 8 * 1024 * 1024;
const LARGEST_PAGE: usize = 8 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(40);
const MOST_FILES: usize = 20_000;
const MOST_TAGS: usize = 10;
const AT_ONCE: usize = 2;

pub(crate) struct Plugins {
    folder: PathBuf,
    list: Mutex<Vec<Kept>>,
    offered: Mutex<Option<Offered>>,
    turns: Arc<Semaphore>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    about: PluginAbout,
    sha256: String,
    enabled: bool,
}

struct Offered {
    about: PluginAbout,
    sha256: String,
    wasm: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Plugin {
    pub about: PluginAbout,
    pub enabled: bool,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PluginOffer {
    pub about: PluginAbout,
    pub sha256: String,
    pub replaces: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Listed {
    title: String,
    about: String,
    folder: Option<String>,
    version: Option<String>,
    versions: Vec<FoundVersion>,
    files: Vec<ListedFile>,
}

#[derive(Deserialize)]
struct ListedFile {
    path: String,
    link: String,
    #[serde(default)]
    size: Option<i64>,
    #[serde(default)]
    checksum: Option<String>,
    #[serde(default)]
    suggested: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Reply {
    error: Option<String>,
    found: Option<Listed>,
    tags: Vec<String>,
    rename: Option<String>,
    notice: Option<String>,
}

struct Browser {
    engine: Arc<Engine>,
    runtime: Handle,
    id: String,
    until: Instant,
}

impl Web for Browser {
    fn get(&mut self, link: &Url, accept: Option<&str>) -> Result<(u16, Option<String>, Vec<u8>), String> {
        let headers = accept.map(|value| Header { name: "Accept".into(), value: value.to_owned() });
        let options = Options { headers: headers.into_iter().collect(), ..Options::default() };
        let options = options.checked().map_err(|problem| problem.to_string())?;
        let job = self.engine.peek_job(link.as_str(), options).map_err(|error| error.failure().detail)?;
        let mut job = zdd_http::Job { login: None, dialer: job.dialer.guarded(), ..job };
        job.headers.retain(|(name, _)| matches!(name.as_str(), "accept" | "user-agent"));
        let want = Want { range: None, most: LARGEST_PAGE, turn: 0, counts: false };
        let answer =
            self.runtime.block_on(async { tokio::time::timeout_at(self.until, fetch(&job, link, want)).await });
        let answer = answer.map_err(|_| "it took too long")?.map_err(|error| error.failure().detail)?;
        Ok((answer.status, answer.header("location").map(str::to_owned), answer.body))
    }

    fn note(&mut self, words: &str) {
        tracing::info!(plugin = self.id, words, "a plugin says");
    }
}

fn hash_of(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn refuse(error: &zdd_plugin::PluginError) -> AppError {
    AppError::new(ErrorCode::Input, error.to_string())
}

fn short(text: &str, most: usize) -> String {
    text.chars().filter(|letter| !letter.is_control()).take(most).collect::<String>().trim().to_owned()
}

fn is_web(link: &str) -> bool {
    Url::parse(link).is_ok_and(|link| matches!(link.scheme(), "http" | "https") && link.has_host())
}

fn sort(listed: Listed, plugin: &PluginAbout) -> Found {
    let fits = |file: &ListedFile| is_web(&file.link) && !file.path.trim().is_empty() && file.path.len() < 1000;
    let files = listed.files.into_iter().filter(fits).take(MOST_FILES).map(|file| FoundFile {
        path: file.path,
        link: file.link,
        size: file.size.filter(|size| *size >= 0),
        checksum: file.checksum.filter(|text| Checksum::parse(text).is_some()),
        suggested: file.suggested,
    });
    let title = short(&listed.title, 200);
    let about = short(&listed.about, 300);
    Found {
        site: FoundSite::Plugin,
        title: if title.is_empty() { plugin.name.clone() } else { title },
        about: if about.is_empty() { format!("Found by {}", plugin.name) } else { about },
        folder: listed.folder,
        version: listed.version,
        versions: listed.versions.into_iter().filter(|one| is_web(&one.link)).take(300).collect(),
        files: files.collect(),
    }
}

impl Plugins {
    pub(crate) fn open(data: &std::path::Path) -> Self {
        let folder = data.join("plugins");
        let list = fs::read(folder.join(LIST)).ok().and_then(|text| serde_json::from_slice(&text).ok());
        Self {
            folder,
            list: Mutex::new(list.unwrap_or_default()),
            offered: Mutex::default(),
            turns: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }

    fn list(&self) -> MutexGuard<'_, Vec<Kept>> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn file(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.wasm"))
    }

    fn read(&self, kept: &Kept) -> Result<Vec<u8>, String> {
        let path = self.file(&kept.about.id);
        let size = fs::metadata(&path).map_err(|_| "Its file is missing. Add it again.")?.len();
        let data = if size <= LARGEST_FILE { fs::read(&path).ok() } else { None };
        data.filter(|data| hash_of(data) == kept.sha256)
            .ok_or_else(|| "Its file was changed outside of ZDownloadDock. Add it again.".into())
    }

    fn save(&self, list: &[Kept]) -> AppResult<()> {
        let failed = |error: std::io::Error| AppError::new(ErrorCode::Folder, error.to_string());
        create_private(&self.folder).map_err(failed)?;
        let (target, fresh) = (self.folder.join(LIST), self.folder.join("plugins.new"));
        fs::write(&fresh, serde_json::to_vec_pretty(list).unwrap_or_default()).map_err(failed)?;
        fs::rename(fresh, target).map_err(failed)
    }

    fn shown(&self) -> Vec<Plugin> {
        let list = self.list().clone();
        let show = |kept: Kept| Plugin { problem: self.read(&kept).err(), enabled: kept.enabled, about: kept.about };
        list.into_iter().map(show).collect()
    }

    fn for_link(&self, link: &Url) -> Option<Kept> {
        self.list().iter().find(|kept| kept.enabled && kept.about.handles(link)).cloned()
    }
}

impl Engine {
    pub async fn plugins(self: &Arc<Self>) -> AppResult<Vec<Plugin>> {
        let engine = Arc::clone(self);
        blocking(move || Ok(engine.plugins.shown())).await
    }

    pub async fn offer_plugin(self: &Arc<Self>, wasm: Vec<u8>) -> AppResult<PluginOffer> {
        let engine = Arc::clone(self);
        blocking(move || {
            let about = zdd_plugin::about(&wasm).map_err(|error| refuse(&error))?;
            let sha256 = hash_of(&wasm);
            let known = engine.plugins.list().iter().find(|kept| kept.about.id == about.id).cloned();
            let offer = PluginOffer {
                about: about.clone(),
                sha256: sha256.clone(),
                replaces: known.map(|kept| kept.about.version),
            };
            *engine.plugins.offered.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(Offered { about, sha256, wasm });
            Ok(offer)
        })
        .await
    }

    pub async fn accept_plugin(self: &Arc<Self>, sha256: String) -> AppResult<Vec<Plugin>> {
        let engine = Arc::clone(self);
        blocking(move || {
            let offered = engine.plugins.offered.lock().unwrap_or_else(PoisonError::into_inner).take();
            let Offered { about, sha256, wasm } = offered
                .filter(|offered| offered.sha256 == sha256)
                .ok_or_else(|| AppError::new(ErrorCode::NotPossibleNow, "Choose the plugin again."))?;
            let failed = |error: std::io::Error| AppError::new(ErrorCode::Folder, error.to_string());
            create_private(&engine.plugins.folder).map_err(failed)?;
            let (target, fresh) = (engine.plugins.file(&about.id), engine.plugins.folder.join("file.new"));
            fs::write(&fresh, wasm).and_then(|()| fs::rename(&fresh, target)).map_err(failed)?;
            {
                let mut list = engine.plugins.list();
                list.retain(|kept| kept.about.id != about.id);
                list.push(Kept { about, sha256, enabled: true });
                list.sort_by_key(|kept| kept.about.name.to_lowercase());
                engine.plugins.save(&list)?;
            }
            Ok(engine.plugins.shown())
        })
        .await
    }

    pub async fn switch_plugin(self: &Arc<Self>, id: String, enabled: bool) -> AppResult<Vec<Plugin>> {
        let engine = Arc::clone(self);
        blocking(move || {
            {
                let mut list = engine.plugins.list();
                for kept in list.iter_mut().filter(|kept| kept.about.id == id) {
                    kept.enabled = enabled;
                }
                engine.plugins.save(&list)?;
            }
            Ok(engine.plugins.shown())
        })
        .await
    }

    pub async fn remove_plugin(self: &Arc<Self>, id: String) -> AppResult<Vec<Plugin>> {
        let engine = Arc::clone(self);
        blocking(move || {
            {
                let mut list = engine.plugins.list();
                if list.iter().any(|kept| kept.about.id == id) {
                    let _ = fs::remove_file(engine.plugins.file(&id));
                }
                list.retain(|kept| kept.about.id != id);
                engine.plugins.save(&list)?;
            }
            Ok(engine.plugins.shown())
        })
        .await
    }

    pub(crate) fn plugin_knows(&self, link: &Url) -> bool {
        self.plugins.for_link(link).is_some()
    }

    pub(crate) async fn ask_plugin_about(self: &Arc<Self>, link: &Url) -> AppResult<Option<Found>> {
        let Some(kept) = self.plugins.for_link(link) else { return Ok(None) };
        let about = kept.about.clone();
        let question = serde_json::json!({ "ask": "look", "link": link.as_str() });
        let reply = self
            .run_plugin(kept, question)
            .await
            .map_err(|why| AppError::new(ErrorCode::NotPossibleNow, format!("{}: {why}", about.name)))?;
        if let Some(error) = reply.error {
            return Err(AppError::new(ErrorCode::NotFound, format!("{}: {}", about.name, short(&error, 300))));
        }
        let found = sort(reply.found.unwrap_or_default(), &about);
        if found.files.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "There are no files here."));
        }
        Ok(Some(found))
    }

    pub(crate) fn tell_plugins(self: &Arc<Self>, download: &Download) {
        let wanting: Vec<Kept> =
            self.plugins.list().iter().filter(|kept| kept.enabled && kept.about.finished).cloned().collect();
        for kept in wanting {
            let (engine, download) = (Arc::clone(self), download.clone());
            tokio::spawn(async move {
                let site = Url::parse(&download.url).ok().and_then(|link| link.host_str().map(str::to_owned));
                let question = serde_json::json!({ "ask": "finished", "download": {
                    "name": download.name,
                    "site": site,
                    "kind": download.kind,
                    "bytes": download.total_bytes,
                    "tags": download.tags,
                }});
                let name = kept.about.name.clone();
                match engine.run_plugin(kept, question).await {
                    Ok(reply) => engine.follow_plugin(&name, &download, reply).await,
                    Err(why) => tracing::warn!(plugin = name, why, "a plugin could not look at a finished download"),
                }
            });
        }
    }

    async fn follow_plugin(self: &Arc<Self>, name: &str, download: &Download, reply: Reply) {
        let tags: Vec<String> = reply.tags.into_iter().take(MOST_TAGS).collect();
        let warn = |error: AppError| tracing::warn!(plugin = name, %error, "a wish of a plugin could not be fulfilled");
        if !tags.is_empty()
            && let Err(error) = self.change_tags(&[download.id], tags, &[])
        {
            warn(error);
        }
        if let Some(wanted) = reply.rename.filter(|wanted| *wanted != download.name)
            && let Err(error) = self.rename_file(download.id, wanted).await
        {
            warn(error);
        }
        if let Some(words) = reply.notice.map(|words| short(&words, 300)).filter(|words| !words.is_empty()) {
            self.emit(AppEvent::Notice { title: name.to_owned(), detail: words });
        }
    }

    async fn run_plugin(self: &Arc<Self>, kept: Kept, question: serde_json::Value) -> Result<Reply, String> {
        let _turn = self.plugins.turns.acquire().await;
        let (engine, runtime) = (Arc::clone(self), Handle::current());
        let work = tokio::task::spawn_blocking(move || {
            let wasm = engine.plugins.read(&kept)?;
            let id = kept.about.id.clone();
            let mut web = Browser { engine, runtime, id, until: Instant::now() + PATIENCE };
            let answer = zdd_plugin::ask(&wasm, &kept.about, &question, Limits::default(), &mut web);
            let answer = answer.map_err(|error| error.to_string())?;
            serde_json::from_value(answer).map_err(|_| "The plugin gave an answer that could not be read.".to_owned())
        });
        work.await.map_err(|error| error.to_string())?
    }
}
