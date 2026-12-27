use std::path::PathBuf;

use bytes::Bytes;
use percent_encoding::percent_decode_str;
use url::Url;

use crate::dial::{Dialer, Login};
use crate::error::TransferError;
use crate::request::Answer;
use crate::{ftp, sftp};

#[derive(Debug, Clone, Default)]
pub struct SshSetup {
    pub known_hosts: Option<PathBuf>,
    pub keys: Vec<PathBuf>,
    pub agent: bool,
    pub user: Option<String>,
    pub trusted: Vec<String>,
}

pub(crate) enum Body {
    Http(Answer),
    Ftp(Box<ftp::Body>),
    Sftp(Box<sftp::Body>),
}

pub(crate) struct Remote {
    pub(crate) total: Option<u64>,
    pub(crate) modified: Option<String>,
    pub(crate) ranged: bool,
    pub(crate) body: Body,
}

impl Body {
    pub(crate) async fn chunk(&mut self) -> Result<Option<Bytes>, TransferError> {
        match self {
            Self::Http(answer) => answer.chunk().await,
            Self::Ftp(body) => body.chunk().await,
            Self::Sftp(body) => body.chunk().await,
        }
    }
}

pub(crate) fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

pub fn is_supported(url: &Url) -> bool {
    is_web(url) || matches!(url.scheme(), "ftp" | "ftps" | "ftpes" | "sftp")
}

pub(crate) async fn open(
    dialer: &Dialer,
    url: &Url,
    login: Option<&Login>,
    ssh: &SshSetup,
    start: u64,
) -> Result<Remote, TransferError> {
    match url.scheme() {
        "ftp" | "ftps" | "ftpes" => ftp::open(dialer, url, login, start).await,
        "sftp" => sftp::open(dialer, url, login, ssh, start).await,
        other => Err(TransferError::BadLink(format!("{other} links are not supported"))),
    }
}

pub(crate) fn server(url: &Url) -> Result<&str, TransferError> {
    let host = url.host_str().filter(|host| !host.is_empty());
    host.map(|host| host.trim_start_matches('[').trim_end_matches(']'))
        .ok_or_else(|| TransferError::BadLink("the link has no server name".into()))
}

pub(crate) fn file_path(url: &Url) -> Result<String, TransferError> {
    let path = percent_decode_str(url.path())
        .decode_utf8()
        .map_err(|_| TransferError::BadLink("the path in the link is not valid text".into()))?;
    if path.chars().any(char::is_control) {
        return Err(TransferError::BadLink("the path in the link contains control characters".into()));
    }
    if path.is_empty() || path.ends_with('/') {
        return Err(TransferError::BadLink("the link points to a folder, not to a file".into()));
    }
    Ok(path.into_owned())
}

pub(crate) fn readable(text: &str) -> String {
    text.chars().filter(|character| !character.is_control()).take(200).collect::<String>().trim().to_owned()
}
