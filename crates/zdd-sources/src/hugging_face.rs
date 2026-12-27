use serde::Deserialize;
use zdd_core::{Found, FoundFile, FoundSite};

use crate::{Fetch, MOST_FILES, Sites, SourceError, SourceResult, check, joined};

const NAME: &str = "Hugging Face";
const MOST_PAGES: usize = 40;
const NOT_A_USER: [&str; 11] =
    ["api", "blog", "chat", "collections", "docs", "join", "login", "models", "papers", "pricing", "settings"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    kind: Kind,
    name: String,
    revision: String,
    inside: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Models,
    Datasets,
    Spaces,
}

impl Kind {
    fn api(self) -> &'static str {
        match self {
            Self::Models => "models",
            Self::Datasets => "datasets",
            Self::Spaces => "spaces",
        }
    }
}

impl Place {
    pub(crate) fn of(parts: &[String]) -> Option<Self> {
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        let (kind, rest) = match parts.as_slice() {
            ["datasets", rest @ ..] => (Kind::Datasets, rest),
            ["spaces", rest @ ..] => (Kind::Spaces, rest),
            rest => (Kind::Models, rest),
        };
        let [owner, name, rest @ ..] = rest else { return None };
        if NOT_A_USER.contains(owner) {
            return None;
        }
        let (revision, inside) = match rest {
            [] => ("main", String::new()),
            ["tree", revision, inside @ ..] => (*revision, inside.join("/")),
            _ => return None,
        };
        Some(Self { kind, name: format!("{owner}/{name}"), revision: revision.to_owned(), inside })
    }
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "type")]
    kind: String,
    path: String,
    size: Option<i64>,
    lfs: Option<Stored>,
}

#[derive(Deserialize)]
struct Stored {
    oid: String,
    size: Option<i64>,
}

pub(crate) async fn look(sites: &Sites, place: &Place, fetch: &impl Fetch) -> SourceResult<Found> {
    let mut parts = vec!["api", place.kind.api()];
    parts.extend(place.name.split('/'));
    parts.extend(["tree", &place.revision]);
    parts.extend(place.inside.split('/').filter(|part| !part.is_empty()));
    let mut link = joined(&sites.hugging_face, &parts)?;
    link.set_query(Some("recursive=true"));
    let mut files = Vec::new();
    for _ in 0..MOST_PAGES {
        let page = fetch.get(&link, "application/json").await.map_err(SourceError::Network)?;
        check(&page, NAME)?;
        let entries: Vec<Entry> = serde_json::from_slice(&page.body).map_err(|_| SourceError::Strange(NAME.into()))?;
        for entry in entries.into_iter().filter(|entry| entry.kind == "file") {
            files.push(place.file(sites, entry)?);
        }
        let Some(next) = page.next.and_then(|next| page.url.join(&next).ok()) else { break };
        if files.len() >= MOST_FILES || next.origin() != sites.hugging_face.origin() {
            break;
        }
        link = next;
    }
    let short = place.name.rsplit('/').next().unwrap_or(&place.name).to_owned();
    Ok(Found {
        site: FoundSite::HuggingFace,
        title: place.name.clone(),
        about: match place.kind {
            Kind::Models => "Model".into(),
            Kind::Datasets => "Dataset".into(),
            Kind::Spaces => "Space".into(),
        },
        folder: Some(short),
        version: (place.revision != "main").then(|| place.revision.clone()),
        versions: Vec::new(),
        files,
    })
}

impl Place {
    fn file(&self, sites: &Sites, entry: Entry) -> SourceResult<FoundFile> {
        let mut parts = match self.kind {
            Kind::Models => Vec::new(),
            other => vec![other.api()],
        };
        parts.extend(self.name.split('/'));
        parts.extend(["resolve", &self.revision]);
        parts.extend(entry.path.split('/'));
        let link = joined(&sites.hugging_face, &parts)?;
        let is_sum = |text: &str| text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
        let checksum =
            entry.lfs.as_ref().filter(|stored| is_sum(&stored.oid)).map(|stored| format!("sha256:{}", stored.oid));
        let size = entry.lfs.as_ref().and_then(|stored| stored.size).or(entry.size);
        Ok(FoundFile { suggested: true, size, link: link.into(), checksum, path: entry.path })
    }
}
