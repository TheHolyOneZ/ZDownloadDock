use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use zdd_core::{NetworkRole, NetworkSettings};
use zdd_http::{Gauge, Lane, Lanes, Limiter, SYSTEM_LANE, Tier};
use zdd_net::{Adapter, AdapterKind, Route};

const NOTES: usize = 30;
const SMOOTHING_SECONDS: f64 = 1.6;

pub type AdapterSource = Arc<dyn Fn() -> Vec<(Adapter, Route)> + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum NetworkKind {
    Ethernet,
    Wifi,
    Mobile,
    Phone,
    Vpn,
    Virtual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum NetworkState {
    Ready,
    Resting,
    NoInternet,
    Disconnected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RoleReason {
    BesideVpn,
    SideVpn,
    Virtual,
    SameRouter,
    Metered,
    RepliesBlocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub key: String,
    pub name: String,
    pub kind: NetworkKind,
    pub address: Option<String>,
    pub link_speed: Option<i64>,
    pub metered: bool,
    pub is_default: bool,
    pub state: NetworkState,
    pub chosen: Option<NetworkRole>,
    pub role: NetworkRole,
    pub reason: Option<RoleReason>,
    pub speed_limit: Option<i64>,
    pub latency: Option<u32>,
    pub best_speed: i64,
    pub failures: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum NetworkChange {
    Lost,
    Back,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct NetworkNote {
    pub at: i64,
    pub key: String,
    pub change: NetworkChange,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct NetworkReport {
    pub networks: Vec<Network>,
    pub notes: Vec<NetworkNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LaneFlow {
    pub key: String,
    pub speed: i64,
    pub connections: u32,
    pub received: i64,
}

struct Known {
    last: (Adapter, Route),
    gauge: Arc<Gauge>,
    limiter: Arc<Limiter>,
    ready: bool,
    received: u64,
    speed: f64,
    best: f64,
}

struct State {
    system: Arc<Lane>,
    adapters: Vec<(Adapter, Route)>,
    known: HashMap<String, Known>,
    notes: VecDeque<NetworkNote>,
    settings: NetworkSettings,
    measured: Instant,
    told: NetworkReport,
}

pub(crate) struct Networks {
    pub(crate) lanes: Arc<Lanes>,
    system: Arc<Gauge>,
    source: AdapterSource,
    state: Mutex<State>,
}

pub fn system_adapters() -> AdapterSource {
    Arc::new(|| {
        zdd_net::adapters()
            .into_iter()
            .map(|adapter| {
                let route = adapter.route();
                (adapter, route)
            })
            .collect()
    })
}

fn unanswered(adapter: &Adapter) -> bool {
    adapter.replies_blocked && adapter.v6.is_none()
}

fn automatic(adapter: &Adapter, all: &[(Adapter, Route)]) -> (NetworkRole, Option<RoleReason>) {
    let vpn_carries_all = all.iter().any(|(other, _)| other.kind == AdapterKind::Vpn && other.is_default);
    let off = |reason| (NetworkRole::Off, Some(reason));
    if adapter.kind == AdapterKind::Vpn {
        return if adapter.is_default { (NetworkRole::Normal, None) } else { off(RoleReason::SideVpn) };
    }
    if vpn_carries_all {
        return off(RoleReason::BesideVpn);
    }
    if unanswered(adapter) && adapter.kind != AdapterKind::Virtual {
        return off(RoleReason::RepliesBlocked);
    }
    if adapter.kind == AdapterKind::Virtual {
        return off(RoleReason::Virtual);
    }
    let rank = |adapter: &Adapter| (!adapter.is_default, adapter.kind != AdapterKind::Ethernet, adapter.key.clone());
    let shares_router = all.iter().any(|(other, _)| {
        other.reaches_out
            && other.key != adapter.key
            && other.router.is_some()
            && other.router == adapter.router
            && rank(other) < rank(adapter)
    });
    if shares_router {
        return off(RoleReason::SameRouter);
    }
    if adapter.metered { (NetworkRole::Backup, Some(RoleReason::Metered)) } else { (NetworkRole::Normal, None) }
}

fn role_of(
    adapter: &Adapter,
    all: &[(Adapter, Route)],
    settings: &NetworkSettings,
) -> (NetworkRole, Option<RoleReason>) {
    match settings.rule(&adapter.key).and_then(|rule| rule.role) {
        Some(role) => (role, (unanswered(adapter) && role != NetworkRole::Off).then_some(RoleReason::RepliesBlocked)),
        None => automatic(adapter, all),
    }
}

fn tier_of(role: NetworkRole) -> Tier {
    match role {
        NetworkRole::Preferred => Tier::Preferred,
        NetworkRole::Normal => Tier::Normal,
        NetworkRole::Backup => Tier::Backup,
        NetworkRole::Off => Tier::Never,
    }
}

impl Networks {
    pub(crate) fn new(source: AdapterSource, settings: NetworkSettings) -> Self {
        let lanes = Arc::new(Lanes::default());
        let system = Arc::<Gauge>::default();
        let lane = Arc::new(Lane::system(Tier::Normal, Arc::clone(&system)));
        lanes.set(vec![Arc::clone(&lane)]);
        Self {
            lanes,
            system,
            source,
            state: Mutex::new(State {
                system: lane,
                adapters: Vec::new(),
                known: HashMap::new(),
                notes: VecDeque::new(),
                settings,
                measured: Instant::now(),
                told: NetworkReport::default(),
            }),
        }
    }

    pub(crate) fn follow(&self, settings: NetworkSettings) {
        let mut state = self.state();
        state.settings = settings;
        self.lay(&mut state);
    }

    pub(crate) fn look(&self, now: i64) -> Option<NetworkReport> {
        let mut adapters = (self.source)();
        let mut state = self.state();
        let first = state.known.is_empty();
        for found in &adapters {
            let known = state.known.entry(found.0.key.clone()).or_insert_with(|| Known {
                last: found.clone(),
                gauge: Arc::default(),
                limiter: Arc::default(),
                ready: false,
                received: 0,
                speed: 0.0,
                best: 0.0,
            });
            known.last = found.clone();
        }
        for (key, known) in &state.known {
            if !adapters.iter().any(|(adapter, _)| adapter.key == *key) {
                let (adapter, route) = known.last.clone();
                let left =
                    Adapter { v4: None, v6: None, router: None, reaches_out: false, is_default: false, ..adapter };
                adapters.push((left, route));
            }
        }
        state.adapters = adapters;
        let changes: Vec<NetworkNote> = {
            let State { adapters, known, .. } = &mut *state;
            known
                .iter_mut()
                .filter_map(|(key, known)| {
                    let ready = adapters.iter().any(|(adapter, _)| adapter.key == *key && adapter.reaches_out);
                    let changed = std::mem::replace(&mut known.ready, ready) != ready;
                    let change = if ready { NetworkChange::Back } else { NetworkChange::Lost };
                    (changed && !first).then(|| NetworkNote { at: now, key: key.clone(), change })
                })
                .collect()
        };
        for note in changes {
            tracing::info!(network = note.key, change = ?note.change, "a network changed");
            state.notes.push_front(note);
        }
        state.notes.truncate(NOTES);
        self.lay(&mut state);
        self.news(&mut state)
    }

    pub(crate) fn torrent_interfaces(&self) -> Option<Vec<String>> {
        let state = self.state();
        if !state.settings.several {
            return None;
        }
        let used = self.lanes.all().into_iter().filter(|lane| !matches!(lane.tier(), Tier::Never | Tier::Backup));
        let names: Vec<String> = used
            .filter_map(|lane| {
                let route = lane.route.as_ref()?;
                Some(route.source.filter(|_| cfg!(windows)).map_or_else(|| route.device.clone(), |ip| ip.to_string()))
            })
            .collect();
        (!names.is_empty()).then_some(names)
    }

    pub(crate) fn is_ready(&self, key: &str) -> bool {
        self.state().known.get(key).is_some_and(|known| known.ready)
    }

    fn news(&self, state: &mut State) -> Option<NetworkReport> {
        let report = self.describe(state);
        if report == state.told {
            return None;
        }
        state.told = report.clone();
        Some(report)
    }

    pub(crate) fn report(&self) -> NetworkReport {
        self.describe(&self.state())
    }

    fn lay(&self, state: &mut State) {
        let several = state.settings.several;
        let before = self.lanes.all();
        let tier = if several { Tier::Never } else { Tier::Normal };
        if state.system.tier() != tier {
            state.system = Arc::new(Lane::system(tier, Arc::clone(&self.system)));
        }
        let mut next = vec![Arc::clone(&state.system)];
        for (adapter, route) in state.adapters.iter().filter(|(adapter, _)| adapter.reaches_out) {
            let Some(known) = state.known.get(&adapter.key) else { continue };
            let role = if several { role_of(adapter, &state.adapters, &state.settings).0 } else { NetworkRole::Off };
            let tier = tier_of(role);
            let limit = state.settings.rule(&adapter.key).and_then(|rule| rule.speed_limit);
            known.limiter.set(limit.map(i64::unsigned_abs));
            let same = before.iter().find(|lane| {
                lane.key == adapter.key
                    && lane.route.as_ref() == Some(route)
                    && (lane.tier() == Tier::Never) == (tier == Tier::Never)
            });
            next.push(match same {
                Some(lane) => {
                    lane.set_tier(tier);
                    Arc::clone(lane)
                }
                None => Arc::new(Lane::new(
                    adapter.key.clone(),
                    tier,
                    route.clone(),
                    Arc::clone(&known.limiter),
                    Arc::clone(&known.gauge),
                )),
            });
        }
        self.lanes.set(next);
    }

    fn default_key(state: &State) -> Option<String> {
        state.adapters.iter().find(|(adapter, _)| adapter.is_default).map(|(adapter, _)| adapter.key.clone())
    }

    pub(crate) fn place(&self, shares: Vec<(String, i64)>) -> Vec<(String, i64)> {
        let default = Self::default_key(&self.state()).unwrap_or_default();
        let mut placed = BTreeMap::new();
        for (lane, bytes) in shares {
            *placed.entry(if lane == SYSTEM_LANE { default.clone() } else { lane }).or_insert(0) += bytes;
        }
        placed.into_iter().collect()
    }

    pub(crate) fn measure(&self, running: bool) -> Vec<LaneFlow> {
        let mut state = self.state();
        let seconds = state.measured.elapsed().as_secs_f64();
        let default = Self::default_key(&state);
        let system = &self.system;
        let mut flows = Vec::new();
        for (key, known) in &mut state.known {
            let mut received = known.gauge.received.load(Ordering::Relaxed);
            let mut connections = known.gauge.connections.load(Ordering::Relaxed);
            if Some(key) == default.as_ref() {
                received += system.received.load(Ordering::Relaxed);
                connections += system.connections.load(Ordering::Relaxed);
            }
            if seconds > 0.05 {
                let now = received.saturating_sub(known.received) as f64 / seconds;
                known.speed += (now - known.speed) * (1.0 - (-seconds / SMOOTHING_SECONDS).exp());
                if !running {
                    known.speed = 0.0;
                }
                known.best = known.best.max(known.speed);
                known.received = received;
            }
            if known.ready || connections > 0 || received > 0 {
                flows.push(LaneFlow {
                    key: key.clone(),
                    speed: known.speed.round() as i64,
                    connections,
                    received: i64::try_from(received).unwrap_or(i64::MAX),
                });
            }
        }
        if seconds > 0.05 {
            state.measured = Instant::now();
        }
        flows.sort_by(|a, b| a.key.cmp(&b.key));
        flows
    }

    fn describe(&self, state: &State) -> NetworkReport {
        let networks = state
            .adapters
            .iter()
            .map(|(adapter, _)| {
                let (role, reason) = role_of(adapter, &state.adapters, &state.settings);
                let rule = state.settings.rule(&adapter.key);
                let known = state.known.get(&adapter.key);
                let latency = known
                    .and_then(|known| known.gauge.latency())
                    .or_else(|| if adapter.is_default { self.system.latency() } else { None });
                let resting = known.is_some_and(|known| known.gauge.is_resting());
                let addressed = adapter.v4.is_some() || adapter.v6.is_some();
                Network {
                    key: adapter.key.clone(),
                    name: adapter.name.clone(),
                    kind: match adapter.kind {
                        AdapterKind::Ethernet => NetworkKind::Ethernet,
                        AdapterKind::Wifi => NetworkKind::Wifi,
                        AdapterKind::Mobile => NetworkKind::Mobile,
                        AdapterKind::Phone => NetworkKind::Phone,
                        AdapterKind::Vpn => NetworkKind::Vpn,
                        AdapterKind::Virtual => NetworkKind::Virtual,
                    },
                    address: adapter
                        .v4
                        .map(|address| address.to_string())
                        .or_else(|| adapter.v6.map(|address| address.to_string())),
                    link_speed: adapter.link_speed.and_then(|speed| i64::try_from(speed).ok()),
                    metered: adapter.metered,
                    is_default: adapter.is_default,
                    state: match (adapter.reaches_out, addressed) {
                        (true, _) if resting => NetworkState::Resting,
                        (true, _) => NetworkState::Ready,
                        (false, true) => NetworkState::NoInternet,
                        (false, false) => NetworkState::Disconnected,
                    },
                    chosen: rule.and_then(|rule| rule.role),
                    role,
                    reason,
                    speed_limit: rule.and_then(|rule| rule.speed_limit),
                    latency: latency.map(|latency| u32::try_from(latency.as_millis()).unwrap_or(u32::MAX).max(1)),
                    best_speed: known.map_or(0, |known| (known.best / 10_000.0).round() as i64 * 10_000),
                    failures: known.map_or(0, |known| known.gauge.failures.load(Ordering::Relaxed)),
                }
            })
            .collect();
        NetworkReport { networks, notes: state.notes.iter().cloned().collect() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
