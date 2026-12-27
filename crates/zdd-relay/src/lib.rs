mod identity;
mod session;

use std::collections::HashMap;
use std::convert::Infallible;
use std::fmt::Write;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Channel, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_RANGE, HeaderMap, RANGE};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;
use zdd_http::{Dialer, Proxy, RELAY_KEEP, RelayLine, RelayOpened, RelayWish, print_of};

use crate::identity::Identity;
use crate::session::{Piece, Session};

const LARGEST_WISH: usize = 256 * 1024;
const WRONG_TOKEN_COSTS: Duration = Duration::from_millis(800);
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);
const HEAD_WITHIN: Duration = Duration::from_secs(15);
const MOST_VISITORS: usize = 256;
const LOOK_EVERY: Duration = Duration::from_secs(5);
const STALLED_AFTER: Duration = Duration::from_secs(60);
const WAITING_BLOCKS: usize = 4;
const HELLO: &str = concat!("ZDownloadDock relay ", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone)]
pub struct RelaySetup {
    pub folder: PathBuf,
    pub listen: SocketAddr,
    pub window: u64,
    pub sessions: usize,
    pub idle: Duration,
    pub only_public: bool,
    pub renew: bool,
}

impl RelaySetup {
    pub fn new(folder: PathBuf, listen: SocketAddr) -> Self {
        Self {
            folder,
            listen,
            window: 128 * 1024 * 1024,
            sessions: 4,
            idle: Duration::from_secs(90),
            only_public: true,
            renew: false,
        }
    }
}

struct House {
    token: String,
    dialer: Dialer,
    setup: RelaySetup,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    seats: Arc<Semaphore>,
    closing: CancellationToken,
}

pub struct RelayServer {
    pub address: SocketAddr,
    token: String,
    print: String,
    house: Arc<House>,
}

impl Drop for RelayServer {
    fn drop(&mut self) {
        self.house.closing.cancel();
    }
}

type Reply = Response<BoxBody<Bytes, io::Error>>;

fn plain(status: StatusCode, body: impl Into<Bytes>) -> Reply {
    let mut reply = Response::new(Full::new(body.into()).map_err(|never| match never {}).boxed());
    *reply.status_mut() = status;
    reply
}

fn is_same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |sum, (a, b)| sum | (a ^ b)) == 0
}

fn range_of(headers: &HeaderMap) -> Option<(u64, u64)> {
    let (first, last) = headers.get(RANGE)?.to_str().ok()?.strip_prefix("bytes=")?.split_once('-')?;
    let (first, end) = (first.parse::<u64>().ok()?, last.parse::<u64>().ok()?.checked_add(1)?);
    (first < end).then_some((first, end))
}

impl House {
    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sweep(&self) {
        self.sessions().retain(|_, session| {
            let stays = session.visitors.load(Ordering::Relaxed) > 0 || session.idle_for() < self.setup.idle;
            if !stays {
                session.stop.cancel();
            }
            stays
        });
    }

    async fn open(&self, request: Request<Incoming>) -> Reply {
        let Ok(body) = Limited::new(request.into_body(), LARGEST_WISH).collect().await else {
            return plain(StatusCode::BAD_REQUEST, "");
        };
        let Ok(wish) = serde_json::from_slice::<RelayWish>(&body.to_bytes()) else {
            return plain(StatusCode::BAD_REQUEST, "");
        };
        if self.sessions().len() >= self.setup.sessions {
            return plain(StatusCode::SERVICE_UNAVAILABLE, "");
        }
        let mut random = [0; 16];
        if getrandom::fill(&mut random).is_err() {
            return plain(StatusCode::INTERNAL_SERVER_ERROR, "");
        }
        let id = random.iter().fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        });
        let stop = self.closing.child_token();
        let (window, only_public) = (self.setup.window, self.setup.only_public);
        let (opened, session) = session::open(self.dialer.clone(), wish, window, only_public, stop).await;
        if let Some(session) = session {
            let mut sessions = self.sessions();
            if sessions.len() >= self.setup.sessions {
                session.stop.cancel();
                return plain(StatusCode::SERVICE_UNAVAILABLE, "");
            }
            tracing::info!(bytes = opened.total, "a download begins");
            sessions.insert(id.clone(), session);
        }
        let opened = RelayOpened { id, ..opened };
        plain(StatusCode::OK, serde_json::to_vec(&opened).unwrap_or_default())
    }

    fn data(&self, id: &str, headers: &HeaderMap) -> Reply {
        let Some(session) = self.sessions().get(id).cloned() else { return plain(StatusCode::NOT_FOUND, "") };
        let Some((start, end)) = range_of(headers).filter(|(_, end)| *end <= session.total) else {
            return plain(StatusCode::RANGE_NOT_SATISFIABLE, "");
        };
        let keep = headers.get(RELAY_KEEP).and_then(|keep| keep.to_str().ok()?.parse().ok());
        if let Some(keep) = keep {
            session.keep_from(keep);
        }
        let (mut send, body) = Channel::<Bytes, io::Error>::new(WAITING_BLOCKS);
        let reply = Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(CONTENT_LENGTH, end - start)
            .header(CONTENT_RANGE, format!("bytes {start}-{}/{}", end - 1, session.total));
        session.visitors.fetch_add(1, Ordering::Relaxed);
        tokio::spawn(async move {
            let mut at = start;
            while at < end {
                session.touch();
                let piece = tokio::select! {
                    () = session.stop.cancelled() => Piece::Gone,
                    piece = session.read(at, end) => piece,
                };
                match piece {
                    Piece::Data(data) => {
                        at += data.len() as u64;
                        let sent = tokio::time::timeout(STALLED_AFTER, send.send_data(data)).await;
                        if !matches!(sent, Ok(Ok(()))) {
                            break;
                        }
                    }
                    Piece::Gone => {
                        send.abort(io::Error::other("this part is gone"));
                        break;
                    }
                    Piece::Broken(why) => {
                        send.abort(io::Error::other(why));
                        break;
                    }
                }
            }
            session.touch();
            session.visitors.fetch_sub(1, Ordering::Relaxed);
        });
        reply.body(body.boxed()).unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR, ""))
    }

    async fn answer(&self, request: Request<Incoming>) -> Reply {
        let given = request.headers().get(AUTHORIZATION).and_then(|value| value.as_bytes().strip_prefix(b"Bearer "));
        if !given.is_some_and(|given| is_same(given, self.token.as_bytes())) {
            tokio::time::sleep(WRONG_TOKEN_COSTS).await;
            return plain(StatusCode::UNAUTHORIZED, "");
        }
        let path = request.uri().path().to_owned();
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        match (request.method(), parts.as_slice()) {
            (&Method::GET, ["v1", "hello"]) => plain(StatusCode::OK, HELLO),
            (&Method::POST, ["v1", "open"]) => self.open(request).await,
            (&Method::GET, ["v1", "data", id]) => self.data(id, request.headers()),
            (&Method::POST, ["v1", "data", id, "done"]) => {
                if let Some(session) = self.sessions().remove(*id) {
                    session.stop.cancel();
                }
                plain(StatusCode::OK, "")
            }
            _ => plain(StatusCode::NOT_FOUND, ""),
        }
    }
}

async fn welcome(house: Arc<House>, listener: TcpListener, tls: TlsAcceptor) {
    let mut tick = tokio::time::interval(LOOK_EVERY.min(house.setup.idle));
    loop {
        let stream = tokio::select! {
            () = house.closing.cancelled() => return,
            _ = tick.tick() => {
                house.sweep();
                continue;
            }
            stream = listener.accept() => stream,
        };
        let Ok((stream, _)) = stream else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Ok(seat) = Arc::clone(&house.seats).try_acquire_owned() else { continue };
        let _ = stream.set_nodelay(true);
        let (house, tls) = (Arc::clone(&house), tls.clone());
        tokio::spawn(async move {
            let _seat = seat;
            let Ok(Ok(stream)) = tokio::time::timeout(HANDSHAKE_WITHIN, tls.accept(stream)).await else { return };
            let closing = house.closing.clone();
            let service = service_fn(move |request| {
                let house = Arc::clone(&house);
                async move { Ok::<_, Infallible>(house.answer(request).await) }
            });
            let mut server = hyper::server::conn::http1::Builder::new();
            server.timer(TokioTimer::new()).header_read_timeout(HEAD_WITHIN).keep_alive(false).max_headers(40);
            tokio::select! {
                () = closing.cancelled() => {}
                _ = server.serve_connection(TokioIo::new(stream), service) => {}
            }
        });
    }
}

impl RelayServer {
    pub async fn start(setup: RelaySetup) -> io::Result<Self> {
        let identity = Identity::load(&setup.folder, setup.renew)?;
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let print = print_of(&identity.certificate);
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(vec![identity.certificate], identity.key)
            .map_err(io::Error::other)?;
        let listener = TcpListener::bind(setup.listen).await?;
        let address = listener.local_addr()?;
        let dialer = Dialer::new(Proxy::None).map_err(|error| io::Error::other(error.to_string()))?;
        let token = identity.token;
        let house = Arc::new(House {
            token: token.clone(),
            dialer,
            setup,
            sessions: Mutex::default(),
            seats: Arc::new(Semaphore::new(MOST_VISITORS)),
            closing: CancellationToken::new(),
        });
        tokio::spawn(welcome(Arc::clone(&house), listener, TlsAcceptor::from(Arc::new(config))));
        Ok(Self { address, token, print, house })
    }

    pub fn line(&self, host: &str) -> RelayLine {
        let (token, print) = (self.token.clone(), self.print.clone());
        RelayLine { host: host.to_owned(), port: self.address.port(), token, print }
    }

    pub fn downloads(&self) -> usize {
        self.house.sessions().len()
    }

    pub fn held(&self) -> u64 {
        self.house.sessions().values().map(|session| session.held()).sum()
    }
}
