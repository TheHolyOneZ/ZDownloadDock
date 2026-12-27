use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use zdd_net::Route;

use crate::TransferError;
use crate::limit::Limiter;

const FAILURES_UNTIL_REST: u32 = 3;
const SHORTEST_REST: Duration = Duration::from_secs(4);
const LONGEST_REST: Duration = Duration::from_secs(60);
pub const SYSTEM_LANE: &str = "";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Preferred,
    Normal,
    Backup,
    Never,
}

#[derive(Debug, Default)]
pub struct Gauge {
    pub received: AtomicU64,
    pub connections: AtomicU32,
    pub failures: AtomicU32,
    latency: AtomicU64,
    streak: AtomicU32,
    resting: Mutex<Option<Instant>>,
}

impl Gauge {
    pub fn latency(&self) -> Option<Duration> {
        match self.latency.load(Ordering::Relaxed) {
            0 => None,
            micros => Some(Duration::from_micros(micros)),
        }
    }

    pub(crate) fn connected(&self, took: Duration) {
        let now = u64::try_from(took.as_micros()).unwrap_or(u64::MAX).max(1);
        let before = self.latency.load(Ordering::Relaxed);
        self.latency.store(if before == 0 { now } else { (before * 3 + now) / 4 }, Ordering::Relaxed);
    }

    pub(crate) fn worked(&self) {
        self.streak.store(0, Ordering::Relaxed);
        *self.resting.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    pub(crate) fn failed(&self) {
        self.failures.fetch_add(1, Ordering::Relaxed);
        let streak = self.streak.fetch_add(1, Ordering::Relaxed) + 1;
        if streak >= FAILURES_UNTIL_REST {
            let steps = (streak - FAILURES_UNTIL_REST).min(5);
            let rest = SHORTEST_REST.saturating_mul(2u32.pow(steps)).min(LONGEST_REST);
            *self.resting.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + rest);
        }
    }

    pub fn is_resting(&self) -> bool {
        self.rest_ends().is_some_and(|end| end > Instant::now())
    }

    fn rest_ends(&self) -> Option<Instant> {
        *self.resting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_shaky(&self) -> bool {
        self.streak.load(Ordering::Relaxed) > 0
    }
}

#[derive(Debug)]
pub struct Lane {
    pub key: String,
    tier: AtomicU8,
    pub route: Option<Route>,
    pub limiter: Arc<Limiter>,
    pub gauge: Arc<Gauge>,
    pub gone: CancellationToken,
}

impl Lane {
    pub fn new(key: String, tier: Tier, route: Route, limiter: Arc<Limiter>, gauge: Arc<Gauge>) -> Self {
        Self {
            key,
            tier: AtomicU8::new(tier as u8),
            route: Some(route),
            limiter,
            gauge,
            gone: CancellationToken::new(),
        }
    }

    pub fn system(tier: Tier, gauge: Arc<Gauge>) -> Self {
        Self {
            key: SYSTEM_LANE.into(),
            tier: AtomicU8::new(tier as u8),
            route: None,
            limiter: Arc::default(),
            gauge,
            gone: CancellationToken::new(),
        }
    }

    pub fn tier(&self) -> Tier {
        match self.tier.load(Ordering::Relaxed) {
            0 => Tier::Preferred,
            1 => Tier::Normal,
            2 => Tier::Backup,
            _ => Tier::Never,
        }
    }

    pub fn set_tier(&self, tier: Tier) {
        self.tier.store(tier as u8, Ordering::Relaxed);
    }
}

#[derive(Debug)]
pub struct Lanes(RwLock<Vec<Arc<Lane>>>);

impl Default for Lanes {
    fn default() -> Self {
        Self(RwLock::new(vec![Arc::new(Lane::system(Tier::Normal, Arc::default()))]))
    }
}

impl Lanes {
    pub fn all(&self) -> Vec<Arc<Lane>> {
        self.0.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn set(&self, next: Vec<Arc<Lane>>) {
        let before = std::mem::replace(&mut *self.0.write().unwrap_or_else(PoisonError::into_inner), next.clone());
        for lane in before {
            if !next.iter().any(|kept| Arc::ptr_eq(kept, &lane)) {
                lane.gone.cancel();
            }
        }
    }

    pub fn usable(&self, only: Option<&str>) -> Vec<Arc<Lane>> {
        let mut lanes = self.all();
        lanes.retain(|lane| {
            !lane.gone.is_cancelled() && only.map_or(lane.tier() != Tier::Never, |only| lane.key == only)
        });
        let awake = |lane: &Arc<Lane>| !lane.gauge.is_resting();
        if lanes.iter().any(awake) {
            lanes.retain(awake);
        } else {
            lanes.sort_by_key(|lane| lane.gauge.rest_ends());
            lanes.truncate(1);
        }
        if lanes.iter().any(|lane| lane.tier() != Tier::Backup) {
            lanes.retain(|lane| lane.tier() != Tier::Backup);
        }
        lanes.sort_by_key(|lane| (lane.gauge.is_shaky(), lane.tier()));
        lanes
    }

    pub(crate) fn first(&self, only: Option<&str>) -> Result<Arc<Lane>, TransferError> {
        self.usable(only).into_iter().next().ok_or_else(|| {
            TransferError::Network(match only {
                Some(name) => format!("the chosen network {name} is not connected"),
                None => "no network is connected".into(),
            })
        })
    }
}
