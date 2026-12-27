use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rustls::pki_types::ServerName;
use rustls_platform_verifier::ConfigVerifierExt;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpStream, lookup_host};
use tokio::task::JoinSet;
use tokio_rustls::TlsConnector;
use url::Url;
use zdd_net::Route;

use crate::TransferError;
use crate::lanes::Lane;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const NEXT_ADDRESS_AFTER: Duration = Duration::from_millis(250);
const MOST_NAMES: usize = 256;
const TICKETS: usize = 8;
const LONGEST_PROXY_ANSWER: usize = 8 * 1024;

pub(crate) trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}
pub(crate) type BoxedStream = Pin<Box<dyn Stream>>;

#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub user: String,
    pub password: String,
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Login(hidden)")
    }
}

impl Login {
    pub(crate) fn basic(&self) -> String {
        format!("Basic {}", STANDARD.encode(format!("{}:{}", self.user, self.password)))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Proxy {
    #[default]
    None,
    Http {
        host: String,
        port: u16,
        login: Option<Login>,
    },
    Socks5 {
        host: String,
        port: u16,
        login: Option<Login>,
    },
}

type Names = Arc<Mutex<HashMap<(String, u16), Vec<SocketAddr>>>>;

#[derive(Clone)]
pub struct Dialer {
    web: TlsConnector,
    files: Arc<rustls::ClientConfig>,
    proxy: Proxy,
    lane: Option<Arc<Lane>>,
    names: Names,
    guarded: bool,
}

pub(crate) struct Session(TlsConnector);

pub(crate) struct Reached {
    pub(crate) stream: BoxedStream,
    pub(crate) peer: Option<SocketAddr>,
}

pub(crate) struct Line {
    pub(crate) stream: BoxedStream,
    pub(crate) full_address: bool,
    pub(crate) proxy_login: Option<String>,
}

impl Dialer {
    pub fn new(proxy: Proxy) -> Result<Self, TransferError> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let config = rustls::ClientConfig::with_platform_verifier().map_err(TransferError::network)?;
        Ok(Self::with_tls(config, proxy))
    }

    pub fn with_tls(config: rustls::ClientConfig, proxy: Proxy) -> Self {
        let mut web = config.clone();
        web.alpn_protocols = vec![b"http/1.1".to_vec()];
        Self {
            web: TlsConnector::from(Arc::new(web)),
            files: Arc::new(config),
            proxy,
            lane: None,
            names: Names::default(),
            guarded: false,
        }
    }

    pub fn through(&self, proxy: Proxy) -> Self {
        Self { proxy, ..self.clone() }
    }

    pub fn guarded(&self) -> Self {
        Self { guarded: true, ..self.clone() }
    }

    pub(crate) fn is_guarded(&self) -> bool {
        self.guarded
    }

    pub(crate) fn via(&self, lane: &Arc<Lane>) -> Self {
        Self { lane: Some(Arc::clone(lane)), ..self.clone() }
    }

    pub fn proxy(&self) -> &Proxy {
        &self.proxy
    }

    pub(crate) async fn reach(&self, host: &str, port: u16) -> Result<Reached, TransferError> {
        match tokio::time::timeout(CONNECT_TIMEOUT, self.reach_now(host, port)).await {
            Ok(reached) => reached,
            Err(_) => Err(TransferError::Silent(CONNECT_TIMEOUT.as_secs())),
        }
    }

    async fn reach_now(&self, host: &str, port: u16) -> Result<Reached, TransferError> {
        let stream = match &self.proxy {
            Proxy::None => {
                let stream = self.tcp(host, port).await?;
                let peer = stream.peer_addr().ok();
                return Ok(Reached { stream: Box::pin(stream), peer });
            }
            Proxy::Http { host: proxy, port: proxy_port, login } => {
                let mut stream = self.tcp(proxy, *proxy_port).await?;
                let shown = if host.contains(':') { format!("[{host}]") } else { host.to_owned() };
                http_tunnel(&mut stream, &shown, port, login.as_ref()).await?;
                stream
            }
            Proxy::Socks5 { host: proxy, port: proxy_port, login } => {
                let mut stream = self.tcp(proxy, *proxy_port).await?;
                socks_tunnel(&mut stream, host, port, login.as_ref()).await?;
                stream
            }
        };
        Ok(Reached { stream: Box::pin(stream), peer: None })
    }

    async fn tcp(&self, host: &str, port: u16) -> Result<TcpStream, TransferError> {
        let route = self.lane.as_ref().and_then(|lane| lane.route.clone());
        let mut addresses = self.addresses(host, port).await?;
        let is_proxy = !matches!(self.proxy, Proxy::None);
        if self.guarded && !is_proxy && host.parse::<IpAddr>().is_err() {
            addresses.retain(|address| is_public(address.ip()));
            if addresses.is_empty() {
                return Err(TransferError::BadLink(format!("{host} leads into the own network")));
            }
        }
        let (stream, took) = tcp(host, addresses, route).await?;
        if let Some(lane) = &self.lane {
            lane.gauge.connected(took);
        }
        Ok(stream)
    }

    async fn addresses(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, TransferError> {
        let known = || self.names.lock().unwrap_or_else(PoisonError::into_inner);
        match lookup_host((host, port)).await {
            Ok(found) => {
                let found: Vec<_> = found.collect();
                let mut known = known();
                if known.len() >= MOST_NAMES {
                    known.clear();
                }
                known.insert((host.to_owned(), port), found.clone());
                Ok(found)
            }
            Err(error) => known().get(&(host.to_owned(), port)).cloned().ok_or_else(|| TransferError::network(error)),
        }
    }

    pub(crate) fn own_session(&self) -> Session {
        let mut config = (*self.files).clone();
        config.resumption = rustls::client::Resumption::in_memory_sessions(TICKETS);
        Session(TlsConnector::from(Arc::new(config)))
    }

    pub(crate) async fn open(&self, url: &Url) -> Result<Line, TransferError> {
        match tokio::time::timeout(CONNECT_TIMEOUT, self.open_line(url)).await {
            Ok(line) => line,
            Err(_) => Err(TransferError::Silent(CONNECT_TIMEOUT.as_secs())),
        }
    }

    async fn open_line(&self, url: &Url) -> Result<Line, TransferError> {
        let host = url.host_str().ok_or_else(|| TransferError::BadLink("the link has no server name".into()))?;
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        let port = url
            .port_or_known_default()
            .ok_or_else(|| TransferError::BadLink(format!("{} links are not supported", url.scheme())))?;
        let secure = url.scheme() == "https";
        if let (Proxy::Http { host: proxy, port: proxy_port, login }, false) = (&self.proxy, secure) {
            let stream = Box::pin(self.tcp(proxy, *proxy_port).await?);
            return Ok(Line { stream, full_address: true, proxy_login: login.as_ref().map(Login::basic) });
        }
        let mut stream = self.reach_now(bare, port).await?.stream;
        if secure {
            stream = wrap(&self.web, bare, stream).await?;
        }
        Ok(Line { stream, full_address: false, proxy_login: None })
    }
}

impl Session {
    pub(crate) async fn secure(&self, host: &str, stream: BoxedStream) -> Result<BoxedStream, TransferError> {
        match tokio::time::timeout(CONNECT_TIMEOUT, wrap(&self.0, host, stream)).await {
            Ok(stream) => stream,
            Err(_) => Err(TransferError::Silent(CONNECT_TIMEOUT.as_secs())),
        }
    }
}

async fn wrap(tls: &TlsConnector, host: &str, stream: BoxedStream) -> Result<BoxedStream, TransferError> {
    let name = ServerName::try_from(host.to_owned())
        .map_err(|_| TransferError::BadLink(format!("{host} is not a valid server name")))?;
    match tls.connect(name, stream).await {
        Ok(stream) => Ok(Box::pin(stream)),
        Err(error) => Err(match error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()) {
            Some(rustls::Error::InvalidCertificate(reason)) => TransferError::Certificate(reason.to_string()),
            _ => TransferError::network(error),
        }),
    }
}

async fn tcp(
    host: &str,
    mut found: Vec<SocketAddr>,
    route: Option<Route>,
) -> Result<(TcpStream, Duration), TransferError> {
    if let Some(route) = &route {
        found.retain(|address| route.can_reach(address));
    }
    let (six, four): (Vec<_>, Vec<_>) = found.into_iter().partition(SocketAddr::is_ipv6);
    let longest = six.len().max(four.len());
    let mut waiting =
        (0..longest).flat_map(|index| [six.get(index).copied(), four.get(index).copied()]).flatten().peekable();
    let mut tries = JoinSet::new();
    let mut last =
        io::Error::new(io::ErrorKind::NotFound, format!("{host} has no address that this network can reach"));
    loop {
        if let Some(address) = waiting.next() {
            let route = route.clone();
            tries.spawn(async move {
                let begun = Instant::now();
                let stream = zdd_net::connect(route.as_ref(), address).await?;
                stream.set_nodelay(true)?;
                Ok::<_, io::Error>((stream, begun.elapsed()))
            });
        } else if tries.is_empty() {
            return Err(TransferError::network(last));
        }
        tokio::select! {
            Some(result) = tries.join_next() => match result {
                Ok(Ok(reached)) => return Ok(reached),
                Ok(Err(error)) => last = error,
                Err(_) => {}
            },
            () = tokio::time::sleep(NEXT_ADDRESS_AFTER), if waiting.peek().is_some() => {}
        }
    }
}

async fn http_tunnel(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    login: Option<&Login>,
) -> Result<(), TransferError> {
    let login = login.map(|login| format!("Proxy-Authorization: {}\r\n", login.basic())).unwrap_or_default();
    let request = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n{login}\r\n");
    stream.write_all(request.as_bytes()).await.map_err(TransferError::network)?;
    let mut answer = Vec::with_capacity(256);
    while !answer.ends_with(b"\r\n\r\n") {
        if answer.len() > LONGEST_PROXY_ANSWER {
            return Err(TransferError::Nonsense("the proxy's answer is too long"));
        }
        answer.push(stream.read_u8().await.map_err(TransferError::network)?);
    }
    let status = std::str::from_utf8(&answer)
        .ok()
        .and_then(|text| text.split_ascii_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or(TransferError::Nonsense("the proxy did not answer in HTTP"))?;
    if status == 200 { Ok(()) } else { Err(TransferError::Status(status)) }
}

async fn socks_tunnel(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    login: Option<&Login>,
) -> Result<(), TransferError> {
    let short =
        |text: &str| u8::try_from(text.len()).map_err(|_| TransferError::BadLink("a proxy field is too long".into()));
    let method = if login.is_some() { 2 } else { 0 };
    stream.write_all(&[5, 1, method]).await.map_err(TransferError::network)?;
    let mut choice = [0; 2];
    stream.read_exact(&mut choice).await.map_err(TransferError::network)?;
    if choice != [5, method] {
        return Err(TransferError::Status(407));
    }
    if let Some(login) = login {
        let mut message = vec![1, short(&login.user)?];
        message.extend(login.user.as_bytes());
        message.push(short(&login.password)?);
        message.extend(login.password.as_bytes());
        stream.write_all(&message).await.map_err(TransferError::network)?;
        stream.read_exact(&mut choice).await.map_err(TransferError::network)?;
        if choice[1] != 0 {
            return Err(TransferError::Status(407));
        }
    }
    let mut message = vec![5, 1, 0, 3, short(host)?];
    message.extend(host.as_bytes());
    message.extend(port.to_be_bytes());
    stream.write_all(&message).await.map_err(TransferError::network)?;
    let mut head = [0; 4];
    stream.read_exact(&mut head).await.map_err(TransferError::network)?;
    if head[1] != 0 {
        return Err(TransferError::Network(format!("the proxy refused the connection (code {})", head[1])));
    }
    let address = match head[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(stream.read_u8().await.map_err(TransferError::network)?),
        _ => return Err(TransferError::Nonsense("the proxy sent an unknown address type")),
    };
    let mut rest = vec![0; address + 2];
    stream.read_exact(&mut rest).await.map_err(TransferError::network)?;
    Ok(())
}

pub(crate) fn is_public(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(address) => {
            let [a, b, c, _] = address.octets();
            let shared = a == 100 && (64..128).contains(&b);
            let special = a == 0 || a >= 240 || (a == 192 && b == 0 && c == 0) || (a == 198 && matches!(b, 18 | 19));
            !(address.is_private()
                || address.is_loopback()
                || address.is_link_local()
                || address.is_multicast()
                || address.is_broadcast()
                || address.is_documentation()
                || shared
                || special)
        }
        IpAddr::V6(address) => {
            let first = address.segments()[0];
            let global = (0x2000..0x4000).contains(&first);
            let hides_v4 = first == 0x2002 || (first == 0x2001 && address.segments()[1] == 0);
            let nat64 = address.segments()[..6] == [0x64, 0xff9b, 0, 0, 0, 0];
            nat64 || (global && !hides_v4)
        }
    }
}
