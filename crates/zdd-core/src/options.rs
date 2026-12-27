use std::fmt;

use serde::{Deserialize, Serialize};

const MOST_HEADERS: usize = 40;
const LONGEST_HEADER: usize = 8 * 1024;
const OWN_HEADERS: [&str; 10] = [
    "host",
    "range",
    "if-range",
    "connection",
    "content-length",
    "transfer-encoding",
    "accept-encoding",
    "upgrade",
    "te",
    "proxy-authorization",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub headers: Vec<Header>,
    pub speed_limit: Option<i64>,
    pub connections: Option<u32>,
    pub checksum: Option<String>,
    pub network: Option<String>,
    pub upload_limit: Option<i64>,
    pub ratio_percent: Option<u32>,
    pub in_order: Option<bool>,
    pub files: Option<Vec<u8>>,
    pub extract: Option<bool>,
    pub extract_to: Option<String>,
    pub remove_archive: Option<bool>,
    pub again: Option<bool>,
    pub ask_place: Option<bool>,
    pub stream: Option<StreamWish>,
    pub relay: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", default)]
pub struct StreamWish {
    pub quality: Option<String>,
    pub sound: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OptionsProblem {
    #[error("“{0}” is not a valid header name.")]
    HeaderName(String),
    #[error("ZDownloadDock sets the header “{0}” itself.")]
    OwnHeader(String),
    #[error("The value of the header “{0}” contains characters that are not allowed.")]
    HeaderValue(String),
    #[error("These are too many headers.")]
    TooManyHeaders,
    #[error("This is not an MD5, SHA-1, SHA-256 or SHA-512 checksum.")]
    Checksum,
}

impl Options {
    pub fn checked(mut self) -> Result<Self, OptionsProblem> {
        if self.headers.len() > MOST_HEADERS {
            return Err(OptionsProblem::TooManyHeaders);
        }
        for header in &mut self.headers {
            header.name = header.name.trim().to_owned();
            header.value = header.value.trim().to_owned();
            let token = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte);
            if header.name.is_empty() || !header.name.bytes().all(token) {
                return Err(OptionsProblem::HeaderName(header.name.clone()));
            }
            if OWN_HEADERS.contains(&header.name.to_ascii_lowercase().as_str()) {
                return Err(OptionsProblem::OwnHeader(header.name.clone()));
            }
            if header.value.len() > LONGEST_HEADER || header.value.bytes().any(|byte| byte < 32 || byte == 127) {
                return Err(OptionsProblem::HeaderValue(header.name.clone()));
            }
        }
        self.speed_limit = self.speed_limit.filter(|limit| *limit > 0);
        self.connections = self.connections.map(|most| most.clamp(1, 32));
        self.checksum = match self.checksum.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
            Some(text) => Some(Checksum::parse(text).ok_or(OptionsProblem::Checksum)?.to_string()),
            None => None,
        };
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumKind {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checksum {
    pub kind: ChecksumKind,
    pub hex: String,
}

impl ChecksumKind {
    const ALL: [(Self, &'static str, usize); 4] =
        [(Self::Md5, "md5", 32), (Self::Sha1, "sha1", 40), (Self::Sha256, "sha256", 64), (Self::Sha512, "sha512", 128)];
}

impl Checksum {
    pub fn parse(text: &str) -> Option<Self> {
        let (named, hex) = match text.split_once([':', '=']) {
            Some((name, hex)) => (Some(name.trim().to_ascii_lowercase().replace('-', "")), hex.trim()),
            None => (None, text.trim()),
        };
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        ChecksumKind::ALL
            .into_iter()
            .find(|(_, name, length)| hex.len() == *length && named.as_deref().is_none_or(|named| named == *name))
            .map(|(kind, _, _)| Self { kind, hex: hex.to_ascii_lowercase() })
    }
}

impl fmt::Display for Checksum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = ChecksumKind::ALL.iter().find(|(kind, _, _)| *kind == self.kind).map_or("", |(_, name, _)| name);
        write!(f, "{name}:{}", self.hex)
    }
}
