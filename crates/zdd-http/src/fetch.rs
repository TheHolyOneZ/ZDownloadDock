use std::sync::atomic::Ordering;

use hyper::header::HeaderMap;
use url::Url;

use crate::error::TransferError;
use crate::remote::is_web;
use crate::request::{Ask, send};
use crate::transfer::Job;

#[derive(Debug, Clone, Copy)]
pub struct Want {
    pub range: Option<(u64, u64)>,
    pub most: usize,
    pub turn: usize,
    pub counts: bool,
}

#[derive(Debug)]
pub struct Fetched {
    pub url: Url,
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Fetched {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok()).map(str::trim)
    }
}

pub async fn fetch(job: &Job, link: &Url, want: Want) -> Result<Fetched, TransferError> {
    if !is_web(link) {
        return Err(TransferError::BadLink("only web links can be read here".into()));
    }
    let lanes = job.lanes.usable(job.network.as_deref());
    let lane = match lanes.len() {
        0 => job.lanes.first(job.network.as_deref())?,
        count => lanes[want.turn % count].clone(),
    };
    let work = async {
        let dialer = job.dialer.via(&lane);
        let ask = Ask {
            url: link,
            home: &job.url,
            headers: &job.headers,
            login: job.login.as_ref(),
            range: want.range.map(|(start, end)| (start, Some(end))),
            validator: None,
            message: None,
        };
        let mut answer = send(&dialer, &ask).await?;
        if want.counts && !answer.status.is_success() {
            return Err(answer.problem());
        }
        if want.range.is_some() && answer.status.as_u16() != 206 {
            return Err(TransferError::Nonsense("the whole file instead of a part"));
        }
        let mut body = Vec::with_capacity(answer.length().map_or(0, |length| (length as usize).min(want.most)));
        while let Some(data) = answer.chunk().await? {
            if body.len() + data.len() > want.most {
                return Err(TransferError::Nonsense("much more than expected"));
            }
            if want.counts {
                for limit in &job.limits {
                    limit.take(data.len()).await;
                }
                lane.limiter.take(data.len()).await;
                let bytes = data.len() as u64;
                job.live.received.fetch_add(bytes, Ordering::Relaxed);
                lane.gauge.received.fetch_add(bytes, Ordering::Relaxed);
                job.live.share(&lane.key).fetch_add(bytes, Ordering::Relaxed);
            }
            body.extend_from_slice(&data);
        }
        if answer.length().is_some_and(|length| length != body.len() as u64) {
            return Err(TransferError::Network("the server closed the connection too early".into()));
        }
        Ok(Fetched { url: answer.url.clone(), status: answer.status.as_u16(), headers: answer.headers.clone(), body })
    };
    let result = tokio::select! {
        biased;
        () = lane.gone.cancelled() => Err(TransferError::Network("the network went away".into())),
        result = work => result,
    };
    match &result {
        Ok(_) => lane.gauge.worked(),
        Err(error) if error.is_lost_connection() => lane.gauge.failed(),
        Err(_) => {}
    }
    result
}

pub async fn post(job: &Job, message: Vec<u8>, most: usize) -> Result<Fetched, TransferError> {
    if !is_web(&job.url) {
        return Err(TransferError::BadLink("only web addresses can be told something".into()));
    }
    let lane = job.lanes.first(job.network.as_deref())?;
    let message = bytes::Bytes::from(message);
    let ask = Ask {
        url: &job.url,
        home: &job.url,
        headers: &job.headers,
        login: job.login.as_ref(),
        range: None,
        validator: None,
        message: Some(&message),
    };
    let mut answer = send(&job.dialer.via(&lane), &ask).await?;
    let mut body = Vec::new();
    while body.len() < most
        && let Some(data) = answer.chunk().await?
    {
        body.extend_from_slice(&data[..data.len().min(most - body.len())]);
    }
    Ok(Fetched { url: answer.url.clone(), status: answer.status.as_u16(), headers: answer.headers.clone(), body })
}
