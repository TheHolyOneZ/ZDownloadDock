use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::header::{
    ACCEPT, ACCEPT_ENCODING, AUTHORIZATION, CONTENT_LENGTH, CONTENT_RANGE, ETAG, HOST, HeaderMap, HeaderName,
    HeaderValue, IF_RANGE, LAST_MODIFIED, LOCATION, PROXY_AUTHORIZATION, RANGE, RETRY_AFTER, USER_AGENT,
};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use url::Url;

use crate::dial::{Dialer, Login};
use crate::error::TransferError;

const MOST_REDIRECTS: usize = 10;
const ANSWER_TIMEOUT: Duration = Duration::from_secs(45);
const SILENCE_TIMEOUT: Duration = Duration::from_secs(30);
const AGENT: &str = concat!("ZDownloadDock/", env!("CARGO_PKG_VERSION"));

pub(crate) struct Ask<'a> {
    pub(crate) url: &'a Url,
    pub(crate) home: &'a Url,
    pub(crate) headers: &'a [(HeaderName, HeaderValue)],
    pub(crate) login: Option<&'a Login>,
    pub(crate) range: Option<(u64, Option<u64>)>,
    pub(crate) validator: Option<&'a str>,
    pub(crate) message: Option<&'a Bytes>,
}

pub(crate) struct Answer {
    pub(crate) url: Url,
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    body: Incoming,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContentRange {
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) total: Option<u64>,
}

impl Answer {
    pub(crate) fn media(&self) -> Option<String> {
        let text = self.headers.get(hyper::header::CONTENT_TYPE)?.to_str().ok()?;
        Some(text.split(';').next().unwrap_or_default().trim().to_ascii_lowercase())
    }

    pub(crate) async fn chunk(&mut self) -> Result<Option<Bytes>, TransferError> {
        loop {
            match tokio::time::timeout(SILENCE_TIMEOUT, self.body.frame()).await {
                Err(_) => return Err(TransferError::Silent(SILENCE_TIMEOUT.as_secs())),
                Ok(None) => return Ok(None),
                Ok(Some(Err(error))) => return Err(TransferError::network(error)),
                Ok(Some(Ok(frame))) => {
                    if let Ok(data) = frame.into_data()
                        && !data.is_empty()
                    {
                        return Ok(Some(data));
                    }
                }
            }
        }
    }

    pub(crate) fn text(&self, name: HeaderName) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok()).map(str::trim)
    }

    pub(crate) fn length(&self) -> Option<u64> {
        self.text(CONTENT_LENGTH).and_then(|text| text.parse().ok())
    }

    pub(crate) fn content_range(&self) -> Option<ContentRange> {
        parse_content_range(self.text(CONTENT_RANGE)?)
    }

    pub(crate) fn etag(&self) -> Option<String> {
        self.text(ETAG).map(str::to_owned)
    }

    pub(crate) fn last_modified(&self) -> Option<String> {
        self.text(LAST_MODIFIED).map(str::to_owned)
    }

    pub(crate) fn problem(&self) -> TransferError {
        let status = self.status.as_u16();
        if matches!(status, 429 | 503) {
            let seconds = self.text(RETRY_AFTER).and_then(|text| text.parse().ok());
            return TransferError::Busy { seconds, status };
        }
        TransferError::Status(status)
    }
}

fn parse_content_range(text: &str) -> Option<ContentRange> {
    let (span, total) = text.strip_prefix("bytes")?.trim_start().split_once('/')?;
    let (first, last) = span.split_once('-')?;
    let start: u64 = first.trim().parse().ok()?;
    let end = last.trim().parse::<u64>().ok()?.checked_add(1)?;
    let total = match total.trim() {
        "*" => None,
        known => Some(known.parse().ok()?),
    };
    (start < end && total.is_none_or(|total| end <= total)).then_some(ContentRange { start, end, total })
}

pub(crate) async fn send(dialer: &Dialer, ask: &Ask<'_>) -> Result<Answer, TransferError> {
    let mut url = ask.url.clone();
    let follows = ask.message.is_none() && !dialer.is_guarded();
    for _ in 0..=MOST_REDIRECTS {
        let response = match tokio::time::timeout(ANSWER_TIMEOUT, send_once(dialer, ask, &url)).await {
            Ok(response) => response?,
            Err(_) => return Err(TransferError::Silent(ANSWER_TIMEOUT.as_secs())),
        };
        let moved = matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308);
        let next = response.headers().get(LOCATION).filter(|_| moved && follows);
        let Some(next) = next else {
            let (parts, body) = response.into_parts();
            return Ok(Answer { url, status: parts.status, headers: parts.headers, body });
        };
        let next = std::str::from_utf8(next.as_bytes())
            .ok()
            .and_then(|text| url.join(text).ok())
            .ok_or(TransferError::Nonsense("it redirects to something that is not a link"))?;
        if !matches!(next.scheme(), "http" | "https") {
            return Err(TransferError::Nonsense("it redirects to an unsupported kind of link"));
        }
        url = next;
    }
    Err(TransferError::Nonsense("it redirects in circles"))
}

async fn send_once(dialer: &Dialer, ask: &Ask<'_>, url: &Url) -> Result<Response<Incoming>, TransferError> {
    let line = dialer.open(url).await?;
    let target = if line.full_address {
        let mut full = url.clone();
        full.set_fragment(None);
        let _ = full.set_username("");
        let _ = full.set_password(None);
        full.to_string()
    } else {
        match url.query() {
            Some(query) => format!("{}?{query}", url.path()),
            None => url.path().to_owned(),
        }
    };
    let mut request = Request::builder()
        .method(if ask.message.is_some() { Method::POST } else { Method::GET })
        .uri(target)
        .body(Full::new(ask.message.cloned().unwrap_or_default()))
        .map_err(|error| TransferError::BadLink(format!("the link cannot be requested: {error}")))?;
    fill(request.headers_mut(), ask, url, line.proxy_login)?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(line.stream)).await.map_err(TransferError::network)?;
    tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!(%error, "a connection ended early");
        }
    });
    sender.send_request(request).await.map_err(TransferError::network)
}

fn fill(headers: &mut HeaderMap, ask: &Ask<'_>, url: &Url, proxy_login: Option<String>) -> Result<(), TransferError> {
    let value =
        |text: &str| HeaderValue::from_str(text).map_err(|_| TransferError::BadLink("a header is not valid".into()));
    headers.insert(USER_AGENT, HeaderValue::from_static(AGENT));
    headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
    let trusted = same_origin(url, ask.home) || (url.host_str() == ask.home.host_str() && url.scheme() == "https");
    for (name, content) in ask.headers {
        if trusted || matches!(*name, USER_AGENT | ACCEPT) {
            headers.insert(name.clone(), content.clone());
        }
    }
    if let Some(login) = ask.login.filter(|_| trusted) {
        headers.insert(AUTHORIZATION, value(&login.basic())?);
    }
    if let Some(login) = proxy_login {
        headers.insert(PROXY_AUTHORIZATION, value(&login)?);
    }
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    let host = url.host_str().unwrap_or_default();
    headers.insert(HOST, value(&url.port().map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")))?);
    if let Some((start, end)) = ask.range {
        let last = end.map(|end| (end - 1).to_string()).unwrap_or_default();
        headers.insert(RANGE, value(&format!("bytes={start}-{last}"))?);
        if let Some(validator) = ask.validator {
            headers.insert(IF_RANGE, value(validator)?);
        }
    }
    Ok(())
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme() && a.host_str() == b.host_str() && a.port_or_known_default() == b.port_or_known_default()
}
