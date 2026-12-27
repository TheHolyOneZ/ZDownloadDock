use serde::{Deserialize, Serialize};
use url::Url;

use crate::{PluginError, PluginResult};

pub const API: u32 = 1;
const MOST_HOSTS: usize = 20;
const MOST_LINKS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PluginAbout {
    pub api: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub links: Vec<String>,
    #[serde(default)]
    pub hosts: Vec<String>,
    #[serde(default)]
    pub finished: bool,
}

fn is_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn is_host(host: &str) -> bool {
    let (name, port) = host.split_once(':').map_or((host, None), |(name, port)| (name, Some(port)));
    if port.is_some_and(|port| port.parse::<u16>().is_err()) {
        return false;
    }
    let plain = name.strip_prefix("*.").unwrap_or(name);
    plain.len() <= 253 && plain.contains('.') && plain.split('.').all(is_label)
}

fn fits_host(pattern: &str, link: &Url) -> bool {
    let (name, port) = pattern.split_once(':').map_or((pattern, None), |(name, port)| (name, port.parse().ok()));
    let Some(host) = link.host_str() else { return false };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let same = match name.strip_prefix("*.") {
        Some(rest) => host == rest || host.strip_suffix(rest).is_some_and(|before| before.ends_with('.')),
        None => host == name,
    };
    same && port.map_or(link.port().is_none(), |port| link.port_or_known_default() == Some(port))
}

fn fits_path(pattern: &str, path: &str) -> bool {
    let mut pieces = pattern.split('*');
    let Some(mut rest) = pieces.next().and_then(|first| path.strip_prefix(first)) else { return false };
    let mut open = false;
    let mut last = "";
    for piece in pieces {
        open = true;
        last = piece;
        match rest.find(piece) {
            Some(at) => rest = &rest[at + piece.len()..],
            None => return false,
        }
    }
    if open { last.is_empty() || rest.is_empty() || path.ends_with(last) } else { rest.is_empty() }
}

impl PluginAbout {
    pub(crate) fn checked(mut self) -> PluginResult<Self> {
        let wrong = |why: &str| Err(PluginError::Description(why.to_owned()));
        if self.api != API {
            return wrong("it was made for another version of ZDownloadDock");
        }
        let id_fits = (3..=80).contains(&self.id.len()) && self.id.split('.').all(is_label);
        if !id_fits {
            return wrong("its identifier may only have small letters, digits, dots and hyphens");
        }
        for (text, most) in [(&mut self.name, 60), (&mut self.version, 20), (&mut self.about, 300)] {
            *text = text.chars().filter(|letter| !letter.is_control()).take(most).collect::<String>().trim().to_owned();
        }
        if self.name.is_empty() || self.version.is_empty() {
            return wrong("it has no name or no version");
        }
        if self.hosts.len() > MOST_HOSTS || !self.hosts.iter().all(|host| is_host(host)) {
            return wrong("a server it wants to reach is not written correctly");
        }
        let link_fits = |link: &String| {
            let (host, path) = link.split_once('/').unwrap_or((link, ""));
            is_host(host) && path.len() <= 200 && path.matches('*').count() <= 6
        };
        if self.links.len() > MOST_LINKS || !self.links.iter().all(link_fits) {
            return wrong("a link it wants to handle is not written correctly");
        }
        if self.links.is_empty() && !self.finished {
            return wrong("it has nothing to do");
        }
        Ok(self)
    }

    pub fn handles(&self, link: &Url) -> bool {
        let query = link.query().map(|query| format!("?{query}")).unwrap_or_default();
        let path = format!("{}{query}", link.path().trim_start_matches('/'));
        matches!(link.scheme(), "http" | "https")
            && self.links.iter().any(|pattern| {
                let (host, wanted) = pattern.split_once('/').unwrap_or((pattern, "*"));
                fits_host(host, link) && fits_path(wanted, &path)
            })
    }

    pub fn may_reach(&self, link: &Url) -> bool {
        let is_address = !matches!(link.host(), Some(url::Host::Domain(_)));
        let secure = link.scheme() == "https" || (link.scheme() == "http" && is_address);
        secure && link.username().is_empty() && self.hosts.iter().any(|pattern| fits_host(pattern, link))
    }
}
