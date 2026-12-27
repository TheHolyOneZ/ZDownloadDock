use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONNECTION, CONTENT_TYPE, HOST, HeaderValue, ORIGIN, UPGRADE};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_util::sync::CancellationToken;
use zdd_app::{AppError, Engine, ErrorCode, Wishes};
use zdd_core::{ApiSettings, DownloadId};

use crate::answer::{Front, answer};
use crate::protocol::Call;

const LARGEST_BODY: usize = 1024 * 1024;
const WRONG_TOKEN_COSTS: Duration = Duration::from_millis(400);
const HEAD_WITHIN: Duration = Duration::from_secs(10);
const STAY_IN_TOUCH: Duration = Duration::from_secs(30);
const MOST_VISITORS: usize = 64;
const MOST_LISTENERS: usize = 16;

type Reply = Response<Full<Bytes>>;

struct Shop {
    engine: Arc<Engine>,
    front: Arc<dyn Front>,
    port: u16,
    closing: CancellationToken,
    seats: Arc<Semaphore>,
}

#[derive(Default)]
pub struct HttpApi {
    open: Option<(ApiSettings, JoinHandle<()>, CancellationToken)>,
}

impl Drop for HttpApi {
    fn drop(&mut self) {
        self.close();
    }
}

impl HttpApi {
    fn close(&mut self) {
        if let Some((_, task, closing)) = self.open.take() {
            closing.cancel();
            task.abort();
        }
    }

    pub async fn follow(
        &mut self,
        engine: &Arc<Engine>,
        front: &Arc<dyn Front>,
        settings: &ApiSettings,
    ) -> io::Result<()> {
        if !settings.enabled {
            self.close();
            return Ok(());
        }
        if self.open.as_ref().is_some_and(|(open, task, _)| open == settings && !task.is_finished()) {
            return Ok(());
        }
        self.close();
        engine.api_token(false).await.map_err(|error| io::Error::other(error.message))?;
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, settings.port))).await?;
        let port = listener.local_addr()?.port();
        let closing = CancellationToken::new();
        let shop = Arc::new(Shop {
            engine: Arc::clone(engine),
            front: Arc::clone(front),
            port,
            closing: closing.clone(),
            seats: Arc::new(Semaphore::new(MOST_LISTENERS)),
        });
        tracing::info!(port, "the local API is open");
        self.open = Some((settings.clone(), tokio::spawn(receive(listener, shop)), closing));
        Ok(())
    }
}

async fn receive(listener: TcpListener, shop: Arc<Shop>) {
    let places = Arc::new(Semaphore::new(MOST_VISITORS));
    let mut visitors = tokio::task::JoinSet::new();
    loop {
        let Ok(place) = Arc::clone(&places).acquire_owned().await else { return };
        while visitors.try_join_next().is_some() {}
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let shop = Arc::clone(&shop);
        visitors.spawn(async move {
            let serve = service_fn(move |request| {
                let shop = Arc::clone(&shop);
                async move { Ok::<_, Infallible>(serve(&shop, request).await) }
            });
            let connection = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(HEAD_WITHIN)
                .serve_connection(TokioIo::new(stream), serve)
                .with_upgrades();
            if let Err(error) = connection.await {
                tracing::debug!(%error, "a visitor of the local API left early");
            }
            drop(place);
        });
    }
}

fn reply(status: StatusCode, body: &Value) -> Reply {
    let mut response = Response::new(Full::new(Bytes::from(body.to_string())));
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
}

fn refuse(status: StatusCode, message: &str) -> Reply {
    reply(status, &json!({ "message": message }))
}

fn failed(error: &AppError) -> Reply {
    let status = match error.code {
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::Input => StatusCode::BAD_REQUEST,
        ErrorCode::NotPossibleNow => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    reply(status, &json!({ "code": error.code, "message": error.message }))
}

impl Shop {
    fn is_for_us(&self, request: &Request<Incoming>) -> bool {
        let host = request.headers().get(HOST).and_then(|host| host.to_str().ok()).unwrap_or_default();
        let names = ["127.0.0.1", "localhost", "[::1]"];
        names.iter().any(|name| host == format!("{name}:{}", self.port) || host == *name)
    }

    fn knows(&self, request: &Request<Incoming>) -> bool {
        self.engine.is_api_token(token_of(request))
    }
}

fn token_of(request: &Request<Incoming>) -> &[u8] {
    let given = request.headers().get(AUTHORIZATION).map(HeaderValue::as_bytes).unwrap_or_default();
    given.strip_prefix(b"Bearer ").unwrap_or_default()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct New {
    links: Links,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    category: Option<zdd_core::CategoryId>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    paused: bool,
    #[serde(default)]
    headers: Vec<zdd_core::Header>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Links {
    One(String),
    Many(Vec<String>),
}

async fn body<T: DeserializeOwned>(request: Request<Incoming>) -> Result<T, Reply> {
    let read = Limited::new(request.into_body(), LARGEST_BODY).collect().await;
    let bytes = read.map_err(|_| refuse(StatusCode::PAYLOAD_TOO_LARGE, "The request is too large."))?.to_bytes();
    serde_json::from_slice(&bytes)
        .map_err(|error| refuse(StatusCode::BAD_REQUEST, &format!("The request was not understood: {error}")))
}

async fn serve(shop: &Arc<Shop>, request: Request<Incoming>) -> Reply {
    if !shop.is_for_us(&request) || request.headers().contains_key(ORIGIN) {
        return refuse(StatusCode::FORBIDDEN, "Websites may not use this API.");
    }
    if !shop.knows(&request) {
        tokio::time::sleep(WRONG_TOKEN_COSTS).await;
        return refuse(StatusCode::UNAUTHORIZED, "The token is missing or wrong.");
    }
    let path = request.uri().path().trim_end_matches('/').to_owned();
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let ["v1", rest @ ..] = parts.as_slice() else {
        return refuse(StatusCode::NOT_FOUND, "Addresses begin with /v1.");
    };
    let method = request.method().clone();
    let call = match (&method, rest) {
        (&Method::GET, ["status"]) => Call::Hello { browser: false },
        (&Method::GET, ["events"]) => return events(shop, request),
        (&Method::GET, ["downloads"]) => Call::List,
        (&Method::GET, ["categories"]) => Call::Categories,
        (&Method::POST, ["window"]) => Call::Show,
        (&Method::POST, ["downloads"]) => match body::<New>(request).await {
            Ok(new) => Call::Add {
                links: match new.links {
                    Links::One(one) => one,
                    Links::Many(many) => many.join("\n"),
                },
                wishes: Wishes {
                    folder: new.folder,
                    category: new.category,
                    tags: new.tags,
                    paused: new.paused,
                    headers: new.headers,
                    ..Wishes::default()
                },
            },
            Err(refused) => return refused,
        },
        (_, ["downloads", id, more @ ..]) => {
            let Ok(id) = id.parse().map(DownloadId) else {
                return refuse(StatusCode::NOT_FOUND, "A download has a number.");
            };
            match (&method, more) {
                (&Method::GET, []) => Call::Get { id },
                (&Method::POST, ["pause"]) => Call::Pause { ids: vec![id] },
                (&Method::POST, ["resume"]) => Call::Resume { ids: vec![id] },
                (&Method::DELETE, []) => {
                    let with_files =
                        request.uri().query().is_some_and(|query| query.split('&').any(|one| one == "files=true"));
                    Call::Remove { ids: vec![id], with_files }
                }
                _ => return refuse(StatusCode::METHOD_NOT_ALLOWED, "This does not work here."),
            }
        }
        _ => return refuse(StatusCode::NOT_FOUND, "There is nothing at this address."),
    };
    match answer(&shop.engine, shop.front.as_ref(), call).await {
        Ok(value) => reply(StatusCode::OK, &value),
        Err(error) => failed(&error),
    }
}

fn events(shop: &Arc<Shop>, mut request: Request<Incoming>) -> Reply {
    let key = request.headers().get("sec-websocket-key").map(|key| derive_accept_key(key.as_bytes()));
    let Some(accept) = key.and_then(|key| HeaderValue::from_str(&key).ok()) else {
        return refuse(StatusCode::UPGRADE_REQUIRED, "Events are sent over a WebSocket.");
    };
    let Ok(seat) = Arc::clone(&shop.seats).try_acquire_owned() else {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, "Too many programs are listening already.");
    };
    let token = token_of(&request).to_owned();
    let mut news = shop.engine.subscribe();
    let shop = Arc::clone(shop);
    tokio::spawn(async move {
        let _seat = seat;
        let Ok(upgraded) = hyper::upgrade::on(&mut request).await else { return };
        let socket = WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, None).await;
        let (mut sender, mut receiver) = socket.split();
        let mut beat = tokio::time::interval(STAY_IN_TOUCH);
        loop {
            let message = tokio::select! {
                () = shop.closing.cancelled() => return,
                event = news.recv() => match event {
                    Ok(event) => serde_json::to_string(&event).ok().map(Message::text),
                    Err(RecvError::Lagged(events)) => Some(Message::text(json!({ "type": "missed", "events": events }).to_string())),
                    Err(RecvError::Closed) => return,
                },
                _ = beat.tick() => Some(Message::Ping(Bytes::new())),
                heard = receiver.next() => match heard {
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                    Some(Ok(_)) => None,
                },
            };
            if !shop.engine.is_api_token(&token) {
                return;
            }
            if let Some(message) = message
                && sender.send(message).await.is_err()
            {
                return;
            }
        }
    });
    let mut response = Response::new(Full::new(Bytes::new()));
    *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let headers = response.headers_mut();
    headers.insert(CONNECTION, HeaderValue::from_static("Upgrade"));
    headers.insert(UPGRADE, HeaderValue::from_static("websocket"));
    headers.insert("sec-websocket-accept", accept);
    response
}
