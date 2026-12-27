use std::net::IpAddr;

use bytes::Bytes;
use hyper::header::{HeaderName, HeaderValue, LOCATION};
use url::Url;

use crate::dial::{Dialer, is_public};
use crate::error::TransferError;
use crate::names::file_name;
use crate::request::{Answer, Ask, send};

const MOST_REDIRECTS: usize = 10;

pub struct Origin {
    answer: Answer,
    pub start: u64,
    pub total: Option<u64>,
    pub ranged: bool,
}

pub struct Visit<'a> {
    pub link: &'a Url,
    pub headers: &'a [(HeaderName, HeaderValue)],
    pub start: u64,
    pub validator: Option<&'a str>,
    pub only_public: bool,
}

fn leads_home(link: &Url) -> bool {
    let host = link.host_str().unwrap_or_default().trim_start_matches('[').trim_end_matches(']');
    host.parse::<IpAddr>().is_ok_and(|address| !is_public(address))
}

impl Origin {
    pub async fn open(dialer: &Dialer, visit: &Visit<'_>) -> Result<Self, TransferError> {
        let dialer = if visit.only_public { dialer.guarded() } else { dialer.clone() };
        let mut link = visit.link.clone();
        for _ in 0..=MOST_REDIRECTS {
            if !matches!(link.scheme(), "http" | "https") {
                return Err(TransferError::BadLink("only web links can go through a relay".into()));
            }
            if visit.only_public && leads_home(&link) {
                return Err(TransferError::BadLink("the link leads into the network of the relay".into()));
            }
            let ask = Ask {
                url: &link,
                home: visit.link,
                headers: visit.headers,
                login: None,
                range: Some((visit.start, None)),
                validator: visit.validator,
                message: None,
            };
            let mut answer = send(&dialer, &ask).await?;
            if answer.status.is_redirection()
                && let Some(next) = answer.text(LOCATION)
            {
                link = answer.url.join(next).map_err(|_| TransferError::Nonsense("it redirects to no link"))?;
                continue;
            }
            if answer.status.as_u16() == 416 && visit.start == 0 {
                answer = send(&dialer, &Ask { range: None, ..ask }).await?;
            }
            let (start, total, ranged) = match answer.status.as_u16() {
                206 => {
                    let range = answer.content_range().ok_or(TransferError::Nonsense("a part without its position"))?;
                    (range.start, range.total, range.total.is_some())
                }
                200 => (0, answer.length(), false),
                _ => return Err(answer.problem()),
            };
            return Ok(Self { answer, start, total, ranged });
        }
        Err(TransferError::Nonsense("it redirects in circles"))
    }

    pub fn link(&self) -> &Url {
        &self.answer.url
    }

    pub fn name(&self) -> String {
        file_name(&self.answer.url, Some(&self.answer.headers))
    }

    pub fn etag(&self) -> Option<String> {
        self.answer.etag()
    }

    pub fn modified(&self) -> Option<String> {
        self.answer.last_modified()
    }

    pub async fn chunk(&mut self) -> Result<Option<Bytes>, TransferError> {
        self.answer.chunk().await
    }
}
