mod github;
mod hugging_face;

use std::future::Future;

use url::Url;
use zdd_core::Found;

const MOST_FILES: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub url: Url,
    pub status: u16,
    pub body: Vec<u8>,
    pub next: Option<String>,
    pub used_up: bool,
}

pub trait Fetch: Sync {
    fn get(&self, url: &Url, accept: &str) -> impl Future<Output = Result<Page, String>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error("{0}")]
    Network(String),
    #[error("This page does not exist, or it is private.")]
    Missing,
    #[error("{0} wants to know who you are.")]
    NeedsToken(String),
    #[error("{0} allows only a few looks per hour without a token. Try again later.")]
    UsedUp(String),
    #[error("The answer of {0} was not understood.")]
    Strange(String),
    #[error("There are no files here.")]
    Empty,
}

pub type SourceResult<T> = Result<T, SourceError>;

#[derive(Debug, Clone)]
pub struct Sites {
    pub github: Url,
    pub github_api: Url,
    pub hugging_face: Url,
}

impl Default for Sites {
    fn default() -> Self {
        let link = |text: &str| Url::parse(text).unwrap_or_else(|_| unreachable!("the links of the sites are valid"));
        Self {
            github: link("https://github.com/"),
            github_api: link("https://api.github.com/"),
            hugging_face: link("https://huggingface.co/"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Github(github::Place),
    HuggingFace(hugging_face::Place),
}

fn is_at(link: &Url, site: &Url) -> bool {
    let plain = |url: &Url| url.host_str().map(|host| host.strip_prefix("www.").unwrap_or(host).to_lowercase());
    plain(link) == plain(site) && link.port_or_known_default() == site.port_or_known_default()
}

fn parts(link: &Url) -> Vec<String> {
    let parts = link.path_segments().into_iter().flatten().filter(|part| !part.is_empty());
    parts.map(|part| percent_encoding::percent_decode_str(part).decode_utf8_lossy().into_owned()).collect()
}

fn joined(base: &Url, parts: &[&str]) -> SourceResult<Url> {
    let mut link = base.clone();
    link.path_segments_mut()
        .map_err(|()| SourceError::Network("this address cannot be used".into()))?
        .pop_if_empty()
        .extend(parts);
    Ok(link)
}

fn check(page: &Page, site: &str) -> SourceResult<()> {
    match page.status {
        200..=299 => Ok(()),
        _ if page.used_up => Err(SourceError::UsedUp(site.into())),
        401 | 403 => Err(SourceError::NeedsToken(site.into())),
        404 | 451 => Err(SourceError::Missing),
        other => Err(SourceError::Network(format!("{site} answered {other}."))),
    }
}

impl Sites {
    pub fn recognise(&self, link: &Url) -> Option<Place> {
        if !matches!(link.scheme(), "http" | "https") {
            return None;
        }
        if is_at(link, &self.github) {
            return github::Place::of(&parts(link)).map(Place::Github);
        }
        if is_at(link, &self.hugging_face) {
            return hugging_face::Place::of(&parts(link)).map(Place::HuggingFace);
        }
        None
    }

    pub fn token_name(&self, link: &Url) -> Option<&'static str> {
        if is_at(link, &self.github_api) {
            Some("github.com")
        } else if is_at(link, &self.hugging_face) {
            Some("huggingface.co")
        } else {
            None
        }
    }

    pub async fn look(&self, place: &Place, fetch: &impl Fetch) -> SourceResult<Found> {
        let mut found = match place {
            Place::Github(place) => github::look(self, place, fetch).await?,
            Place::HuggingFace(place) => hugging_face::look(self, place, fetch).await?,
        };
        if found.files.is_empty() {
            return Err(SourceError::Empty);
        }
        found.files.truncate(MOST_FILES);
        Ok(found)
    }
}
