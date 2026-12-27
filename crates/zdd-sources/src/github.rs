use serde::Deserialize;
use zdd_core::{Found, FoundFile, FoundSite, FoundVersion};

use crate::{Fetch, Page, Sites, SourceError, SourceResult, check, joined};

const NAME: &str = "GitHub";
const ACCEPT: &str = "application/vnd.github+json";
const EXTRAS: [&str; 9] =
    [".sig", ".asc", ".sha256", ".sha256sum", ".sha512", ".minisig", ".sbom", ".json", ".blockmap"];
const NOT_A_USER: [&str; 12] = [
    "about",
    "apps",
    "collections",
    "features",
    "login",
    "marketplace",
    "orgs",
    "search",
    "settings",
    "sponsors",
    "topics",
    "trending",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    owner: String,
    repository: String,
    what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum What {
    Front,
    Releases,
    Release(String),
    Branch(String),
}

impl Place {
    pub(crate) fn of(parts: &[String]) -> Option<Self> {
        let [owner, repository, rest @ ..] = parts else { return None };
        if NOT_A_USER.contains(&owner.as_str()) {
            return None;
        }
        let repository = repository.strip_suffix(".git").unwrap_or(repository);
        let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
        let what = match rest.as_slice() {
            [] => What::Front,
            ["releases"] | ["releases", "latest"] | ["tags"] => What::Releases,
            ["releases", "tag", tag @ ..] if !tag.is_empty() => What::Release(tag.join("/")),
            ["tree", branch @ ..] if !branch.is_empty() => What::Branch(branch.join("/")),
            _ => return None,
        };
        Some(Self { owner: owner.clone(), repository: repository.to_owned(), what })
    }
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
    default_branch: String,
    description: Option<String>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    name: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: Option<i64>,
    browser_download_url: String,
    digest: Option<String>,
}

fn read<T: for<'a> Deserialize<'a>>(page: &Page) -> SourceResult<T> {
    check(page, NAME)?;
    serde_json::from_slice(&page.body).map_err(|_| SourceError::Strange(NAME.into()))
}

pub(crate) fn fits_this_computer(name: &str) -> bool {
    let name = name.to_lowercase();
    if EXTRAS.iter().any(|ending| name.ends_with(ending)) {
        return false;
    }
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let (own, others): (&[&str], &[&str]) = if cfg!(windows) {
        (
            &[".exe", ".msi", "windows", "win64", "win32", "-win"],
            &["linux", "darwin", "macos", "android", ".deb", ".rpm"],
        )
    } else {
        (
            &["linux", ".appimage", ".deb", ".rpm", ".flatpak"],
            &["windows", "win64", "darwin", "macos", "android", ".exe"],
        )
    };
    let (arch, foreign): (&[&str], &[&str]) = if cfg!(target_arch = "aarch64") {
        (&["arm64", "aarch64"], &["x86_64", "x64", "amd64", "i686", "x86", "armv7", "riscv"])
    } else {
        (
            &["x86_64", "x64", "amd64"],
            &["arm64", "aarch64", "armv7", "armhf", "i686", "i386", "riscv", "ppc64", "s390x"],
        )
    };
    has(own) && !has(others) && (has(arch) || !has(foreign))
}

fn of_release(release: &Release) -> Vec<FoundFile> {
    let files = release.assets.iter().map(|asset| FoundFile {
        path: asset.name.clone(),
        size: asset.size,
        link: asset.browser_download_url.clone(),
        checksum: asset.digest.clone().filter(|digest| digest.starts_with("sha256:")),
        suggested: fits_this_computer(&asset.name),
    });
    files.collect()
}

impl Place {
    fn source(&self, sites: &Sites, kind: &str, name: &str) -> SourceResult<Vec<FoundFile>> {
        let mut files = Vec::new();
        for ending in ["zip", "tar.gz"] {
            let file = format!("{name}.{ending}");
            let mut parts = vec![self.owner.as_str(), &self.repository, "archive", "refs", kind];
            parts.extend(file.split('/'));
            files.push(FoundFile {
                path: format!("{}-{}.{ending}", self.repository, name.trim_start_matches('v').replace('/', "-")),
                size: None,
                link: joined(&sites.github, &parts)?.into(),
                checksum: None,
                suggested: false,
            });
        }
        Ok(files)
    }

    fn version(&self, sites: &Sites, tag: &str) -> SourceResult<FoundVersion> {
        let mut parts = vec![self.owner.as_str(), &self.repository, "releases", "tag"];
        parts.extend(tag.split('/'));
        Ok(FoundVersion { name: tag.to_owned(), link: joined(&sites.github, &parts)?.into() })
    }
}

pub(crate) async fn look(sites: &Sites, place: &Place, fetch: &impl Fetch) -> SourceResult<Found> {
    let base = joined(&sites.github_api, &["repos", &place.owner, &place.repository])?;
    let ask = async |link: &url::Url| fetch.get(link, ACCEPT).await.map_err(SourceError::Network);
    let repository: Repository = read(&ask(&base).await?)?;
    let title = repository.full_name.clone();
    let name = title.rsplit('/').next().unwrap_or(&title).to_owned();
    let mut found = Found {
        site: FoundSite::Github,
        title,
        about: repository.description.clone().unwrap_or_default(),
        folder: None,
        version: None,
        versions: Vec::new(),
        files: Vec::new(),
    };
    if let What::Branch(branch) = &place.what {
        found.files = place.source(sites, "heads", branch)?;
        found.about = format!("Source code of the branch {branch}");
        return Ok(found);
    }
    let mut list = joined(&base, &["releases"])?;
    list.set_query(Some("per_page=50"));
    let mut releases: Vec<Release> = read(&ask(&list).await?)?;
    releases.retain(|release| !release.draft);
    let mut chosen = None;
    if let What::Release(tag) = &place.what {
        chosen = releases.iter().position(|release| release.tag_name == *tag);
        if chosen.is_none() {
            let mut parts = vec!["releases", "tags"];
            parts.extend(tag.split('/'));
            releases.insert(0, read(&ask(&joined(&base, &parts)?).await?)?);
            chosen = Some(0);
        }
    }
    let with_files = |release: &Release| !release.assets.is_empty();
    let chosen = chosen
        .or_else(|| releases.iter().position(|release| with_files(release) && !release.prerelease))
        .or_else(|| releases.iter().position(with_files))
        .or_else(|| (!releases.is_empty()).then_some(0));
    for release in &releases {
        found.versions.push(place.version(sites, &release.tag_name)?);
    }
    if let Some(release) = chosen.and_then(|at| releases.get(at)) {
        found.files = of_release(release);
        found.files.extend(place.source(sites, "tags", &release.tag_name)?);
        found.version = Some(release.tag_name.clone());
        let shown = release.name.as_deref().map(str::trim).filter(|name| !name.is_empty());
        found.about = format!("Release {}", shown.unwrap_or(&release.tag_name));
        found.folder = Some(format!("{name} {}", release.tag_name.replace('/', "-")));
    } else {
        found.files = place.source(sites, "heads", &repository.default_branch)?;
    }
    Ok(found)
}
