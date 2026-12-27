use serde::{Deserialize, Serialize};
use url::Url;
use zdd_core::DownloadKind;
use zdd_http::is_supported;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Rejected {
    pub text: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub url: Url,
    pub password: Option<String>,
}

impl Link {
    pub(crate) fn kind(&self) -> DownloadKind {
        match self.url.scheme() {
            _ if zdd_stream::looks_like_stream(&self.url) => DownloadKind::Stream,
            "http" | "https" => DownloadKind::Http,
            "sftp" => DownloadKind::Sftp,
            "magnet" => DownloadKind::Torrent,
            _ => DownloadKind::Ftp,
        }
    }
}

pub fn read_links(text: &str) -> (Vec<Link>, Vec<Rejected>) {
    let mut links = Vec::new();
    let mut rejected = Vec::new();
    for word in text.split_whitespace() {
        let word = word.trim_matches(['<', '>', '"', '\'', '`', ',', ';']);
        if word.is_empty() {
            continue;
        }
        match read_link(word) {
            Ok(link) if links.contains(&link) => {}
            Ok(link) => links.push(link),
            Err(reason) => rejected.push(Rejected { text: without_password(word), reason: reason.to_owned() }),
        }
    }
    (links, rejected)
}

fn read_link(word: &str) -> Result<Link, &'static str> {
    let mut url = match Url::parse(word) {
        Ok(url) if url.scheme().contains('.') || url.scheme() == "localhost" => with_https(word)?,
        Ok(url) => url,
        Err(url::ParseError::RelativeUrlWithoutBase) => with_https(word)?,
        Err(_) => return Err("This is not a valid link."),
    };
    if url.scheme() == "magnet" {
        return Ok(Link { url, password: None });
    }
    if url.scheme() == "ed2k" {
        return Err("eD2k links need a program of their own, for example aMule.");
    }
    if !is_supported(&url) {
        return Err("Only web, FTP, SFTP and magnet links work so far.");
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err("This link has no server name.");
    }
    let password =
        url.password().map(|text| percent_encoding::percent_decode_str(text).decode_utf8_lossy().into_owned());
    let _ = url.set_password(None);
    url.set_fragment(None);
    Ok(Link { url, password })
}

pub(crate) fn without_password(word: &str) -> String {
    match Url::parse(word) {
        Ok(mut url) if url.password().is_some() => {
            let _ = url.set_password(None);
            url.into()
        }
        _ => word.to_owned(),
    }
}

fn with_https(word: &str) -> Result<Url, &'static str> {
    let host = word.split(['/', '?', '#', ':']).next().unwrap_or_default();
    let named = host.rsplit_once('.').is_some_and(|(name, ending)| !name.is_empty() && ending.len() >= 2);
    if !named {
        return Err("This is not a link.");
    }
    Url::parse(&format!("https://{word}")).map_err(|_| "This is not a valid link.")
}
