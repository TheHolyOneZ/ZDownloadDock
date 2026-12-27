use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use zdd_core::DownloadId;
use zdd_http::Live;

use crate::networks::LaneFlow;
use crate::torrents::Swarm;

const SMOOTHING_SECONDS: f64 = 1.6;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Flow {
    pub id: DownloadId,
    pub done_bytes: i64,
    pub speed: i64,
    pub connections: u32,
    pub pieces: Vec<(u32, u32)>,
    pub shares: Vec<(String, i64)>,
    pub swarm: Option<Swarm>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Traffic {
    pub speed: i64,
    pub up: i64,
    pub flows: Vec<Flow>,
    pub lanes: Vec<LaneFlow>,
}

pub(crate) struct Meter {
    live: Arc<Live>,
    received: u64,
    at: Instant,
    speed: f64,
    measured: bool,
}

impl Meter {
    pub(crate) fn new(live: Arc<Live>) -> Self {
        Self { live, received: 0, at: Instant::now(), speed: 0.0, measured: false }
    }

    pub(crate) fn shares(&self) -> Vec<(String, i64)> {
        let shares = self.live.shares.lock().unwrap_or_else(PoisonError::into_inner);
        shares
            .iter()
            .map(|(lane, bytes)| (lane.clone(), i64::try_from(bytes.load(Ordering::Relaxed)).unwrap_or(i64::MAX)))
            .collect()
    }

    pub(crate) fn read(&mut self) -> (i64, i64, u32) {
        let received = self.live.received.load(Ordering::Relaxed);
        let seconds = self.at.elapsed().as_secs_f64();
        if seconds > 0.05 {
            let now = received.saturating_sub(self.received) as f64 / seconds;
            let weight = if self.measured { 1.0 - (-seconds / SMOOTHING_SECONDS).exp() } else { 1.0 };
            self.speed += (now - self.speed) * weight;
            self.measured |= received > 0;
            self.received = received;
            self.at = Instant::now();
        }
        let done = i64::try_from(self.live.done.load(Ordering::Relaxed)).unwrap_or(i64::MAX);
        (done, self.speed.round() as i64, self.live.connections.load(Ordering::Relaxed))
    }
}
