use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use url::Url;
use zdd_core::file_name::component;
use zdd_core::{DownloadKind, Field, Found, FoundFile, Header, Options, Status};
use zdd_http::{Want, fetch};
use zdd_sources::{Fetch, Page, SourceError};
use zdd_stream::looks_like_stream;

use crate::access::blocking;
use crate::engine::{Added, Engine};
use crate::links::read_links;
use crate::order::{Subject, Wishes};
use crate::streams::StreamMenu;
use crate::{AppError, AppResult, ErrorCode};

const LARGEST_PAGE: usize = 32 * 1024 * 1024;
const LONGEST_TOKEN: usize = 500;
const SITES: [&str; 2] = ["github.com", "huggingface.co"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "is", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Look {
    Nothing,
    Found { found: Box<Found> },
    Stream { stream: Box<StreamMenu> },
    NeedsToken { site: String, had_one: bool },
}

fn key_of(site: &str) -> String {
    format!("token {site}")
}

fn next_page(link: &str) -> Option<String> {
    link.split(',').find_map(|one| {
        let (address, rest) = one.trim().strip_prefix('<')?.split_once('>')?;
        rest.contains("rel=\"next\"").then(|| address.to_owned())
    })
}

struct Looker {
    engine: Arc<Engine>,
}

impl Fetch for Looker {
    async fn get(&self, url: &Url, accept: &str) -> Result<Page, String> {
        let (engine, link) = (Arc::clone(&self.engine), url.to_string());
        let headers = vec![Header { name: "Accept".into(), value: accept.to_owned() }];
        let job =
            tokio::task::spawn_blocking(move || engine.peek_job(&link, Options { headers, ..Options::default() }));
        let job = job.await.map_err(|error| error.to_string())?.map_err(|error| error.failure().detail)?;
        let want = Want { range: None, most: LARGEST_PAGE, turn: 0, counts: false };
        let answer = fetch(&job, url, want).await.map_err(|error| error.failure().detail)?;
        Ok(Page {
            next: answer.header("link").and_then(next_page),
            used_up: answer.header("x-ratelimit-remaining") == Some("0"),
            status: answer.status,
            url: answer.url,
            body: answer.body,
        })
    }
}

impl Engine {
    pub fn recognises(&self, text: &str) -> bool {
        let (links, rejected) = read_links(text);
        rejected.is_empty()
            && matches!(links.as_slice(), [only] if self.sites.recognise(&only.url).is_some() || looks_like_stream(&only.url) || self.plugin_knows(&only.url))
    }

    pub async fn look_into(self: &Arc<Self>, text: &str) -> AppResult<Look> {
        let (links, _) = read_links(text);
        let [only] = links.as_slice() else { return Ok(Look::Nothing) };
        if looks_like_stream(&only.url) {
            return Ok(Look::Stream { stream: Box::new(self.stream_menu(&only.url).await?) });
        }
        let Some(place) = self.sites.recognise(&only.url) else {
            let found = self.ask_plugin_about(&only.url).await?;
            return Ok(found.map_or(Look::Nothing, |found| Look::Found { found: Box::new(found) }));
        };
        let looker = Looker { engine: Arc::clone(self) };
        match self.sites.look(&place, &looker).await {
            Ok(found) => Ok(Look::Found { found: Box::new(found) }),
            Err(SourceError::NeedsToken(_) | SourceError::UsedUp(_)) => {
                let site = if matches!(place, zdd_sources::Place::Github(_)) { SITES[0] } else { SITES[1] };
                let had_one = self.source_tokens().await?.iter().any(|known| known == site);
                Ok(Look::NeedsToken { site: site.into(), had_one })
            }
            Err(error) => {
                let code = match error {
                    SourceError::Missing | SourceError::Empty => ErrorCode::NotFound,
                    _ => ErrorCode::Network,
                };
                Err(AppError::new(code, error.to_string()))
            }
        }
    }

    pub(crate) fn token_for(&self, link: &Url) -> Option<String> {
        let site = self.sites.token_name(link)?;
        self.passwords.read(&key_of(site)).filter(|token| !token.is_empty())
    }

    pub async fn source_tokens(self: &Arc<Self>) -> AppResult<Vec<String>> {
        let engine = Arc::clone(self);
        blocking(move || {
            let has = |site: &&str| engine.passwords.read(&key_of(site)).is_some_and(|token| !token.is_empty());
            Ok(SITES.iter().filter(|site| has(site)).map(|site| (*site).to_owned()).collect())
        })
        .await
    }

    pub async fn save_source_token(self: &Arc<Self>, site: String, token: String) -> AppResult<bool> {
        let token = token.trim().to_owned();
        let plain = token.len() <= LONGEST_TOKEN && token.bytes().all(|byte| byte.is_ascii_graphic());
        if !SITES.contains(&site.as_str()) || !plain {
            return Err(AppError::new(ErrorCode::Input, "This is not a token."));
        }
        let engine = Arc::clone(self);
        blocking(move || Ok(engine.passwords.keep(&key_of(&site), &token))).await
    }

    pub fn add_found(self: &Arc<Self>, files: &[FoundFile], folder: Option<&str>, wishes: &Wishes) -> AppResult<Added> {
        let wishes = self.check_wishes(wishes)?;
        let folder = folder.map(component).filter(|folder| !folder.is_empty());
        let mut added = Added::default();
        {
            let mut store = self.store();
            let sorting = self.sorting(&store)?;
            let now = self.clock.now();
            let mut new = Vec::new();
            let mut sizes = HashMap::new();
            for file in files {
                let link = Url::parse(&file.link).ok().filter(|link| matches!(link.scheme(), "http" | "https"));
                let link = link.ok_or_else(|| AppError::new(ErrorCode::Input, "A file has no usable link."))?;
                let same = store.find_by_url(link.as_str())?;
                if let Some(open) = same.iter().find(|download| download.status != Status::Completed) {
                    added.already_there.push(open.id);
                    continue;
                }
                let mut parts: Vec<String> =
                    file.path.split('/').filter(|part| !matches!(*part, "" | "." | "..")).map(component).collect();
                let name = parts.pop().unwrap_or_else(|| "file".into());
                let subject = Subject {
                    name: &name,
                    link: link.as_str(),
                    source: DownloadKind::Http,
                    size: file.size,
                    certain: true,
                };
                let mut plan = sorting.plan_new(&subject, &wishes, now);
                if folder.is_some() || !parts.is_empty() {
                    let mut place = Path::new(&plan.directory).to_path_buf();
                    place.extend(folder.iter());
                    place.extend(&parts);
                    plan.directory = place.to_string_lossy().into_owned();
                    if !plan.by_hand.contains(&Field::Folder) {
                        plan.by_hand.push(Field::Folder);
                    }
                }
                plan.by_hand.push(Field::Name);
                plan.options.checksum = file.checksum.clone();
                plan.options =
                    plan.options.checked().map_err(|problem| AppError::new(ErrorCode::Input, problem.to_string()))?;
                if let Some(size) = file.size {
                    sizes.insert(plan.url.clone(), size);
                }
                new.push(plan);
            }
            let others = store.add_many(&new)?;
            for download in &others {
                if let Some(total) = sizes.get(&download.url) {
                    let facts = zdd_core::ServerFacts { total_bytes: Some(*total), ..Default::default() };
                    store.set_server_facts(download.id, &facts)?;
                }
            }
            added.downloads = others.iter().map(|download| store.get(download.id)).collect::<Result<Vec<_>, _>>()?;
        }
        self.changed(added.downloads.clone());
        self.wake.notify_one();
        Ok(added)
    }
}
