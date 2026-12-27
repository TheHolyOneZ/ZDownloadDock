use std::sync::{Arc, PoisonError};

use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use url::Url;
use zdd_core::{Download, DownloadId, FailureKind, ProxyKind, ProxySettings, Status};
use zdd_http::{Login, Proxy};

use crate::engine::{Engine, Wish};
use crate::{AppError, AppResult, ErrorCode};

const PROXY_KEY: &str = "proxy";
const API_KEY: &str = "local api";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SavedLogin {
    pub id: i64,
    pub server: String,
    pub user: String,
}

pub(crate) fn server_of(url: &Url) -> String {
    let port = url.port_or_known_default().unwrap_or(match url.scheme() {
        "sftp" => 22,
        "ftps" => 990,
        _ => 21,
    });
    format!("{}://{}:{port}", url.scheme(), url.host_str().unwrap_or_default())
}

fn key_of(server: &str, user: &str) -> String {
    format!("{server} {user}")
}

fn user_in(url: &Url) -> Option<String> {
    let user = percent_decode_str(url.username()).decode_utf8_lossy().into_owned();
    (!user.is_empty()).then_some(user)
}

pub(crate) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(AppError::new(ErrorCode::NotPossibleNow, error.to_string())))
}

impl Engine {
    pub fn is_api_token(&self, given: &[u8]) -> bool {
        let known = self.api_token.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted = known.as_bytes();
        !wanted.is_empty()
            && given.len() == wanted.len()
            && given.iter().zip(wanted).fold(0, |sum, (a, b)| sum | (a ^ b)) == 0
    }

    pub async fn api_token(self: &Arc<Self>, renew: bool) -> AppResult<String> {
        let engine = Arc::clone(self);
        blocking(move || {
            let kept = engine.passwords.read(API_KEY).filter(|token| !renew && !token.is_empty());
            let token = match kept {
                Some(token) => token,
                None => {
                    let mut random = [0u8; 24];
                    getrandom::fill(&mut random).map_err(|error| {
                        AppError::new(ErrorCode::NotPossibleNow, format!("No random numbers: {error}"))
                    })?;
                    let token: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
                    engine.passwords.keep(API_KEY, &token);
                    token
                }
            };
            engine.api_token.lock().unwrap_or_else(PoisonError::into_inner).clone_from(&token);
            Ok(token)
        })
        .await
    }

    pub(crate) fn login_for(&self, url: &Url) -> AppResult<Option<Login>> {
        let server = server_of(url);
        let held = self.session_users().get(&server).cloned();
        let user = match user_in(url).or(held) {
            Some(user) => user,
            None => match self.store().login_for(&server)? {
                Some(saved) => saved.user,
                None => return Ok(None),
            },
        };
        let password = self.passwords.read(&key_of(&server, &user)).unwrap_or_default();
        Ok(Some(Login { user, password }))
    }

    pub(crate) fn take_link_password(self: &Arc<Self>, url: &Url, password: String) -> AppResult<()> {
        let (server, user) = (server_of(url), user_in(url).unwrap_or_default());
        self.store().save_login(&server, &user, self.clock.now())?;
        let key = key_of(&server, &user);
        self.passwords.hold(&key, &password);
        let engine = Arc::clone(self);
        std::thread::spawn(move || engine.passwords.keep(&key, &password));
        Ok(())
    }

    pub async fn log_in(
        self: &Arc<Self>,
        id: DownloadId,
        user: String,
        password: String,
        remember: bool,
    ) -> AppResult<bool> {
        let engine = Arc::clone(self);
        blocking(move || {
            let download = engine.store().get(id)?;
            let mut url = parse(&download.url)?;
            let server = server_of(&url);
            if user_in(&url).is_some_and(|old| old != user) && url.set_username(&user).is_ok() {
                engine.store().set_url(id, url.as_str())?;
            }
            let key = key_of(&server, &user);
            let kept = if remember {
                engine.store().save_login(&server, &user, engine.clock.now())?;
                engine.passwords.keep(&key, &password)
            } else {
                engine.passwords.hold(&key, &password);
                false
            };
            engine.session_users().insert(server.clone(), user);
            engine.retry_all(&server, FailureKind::LoginNeeded)?;
            Ok(kept)
        })
        .await
    }

    pub fn logins(&self) -> AppResult<Vec<SavedLogin>> {
        let saved = self.store().logins()?;
        Ok(saved.into_iter().map(|login| SavedLogin { id: login.id, server: login.server, user: login.user }).collect())
    }

    pub async fn forget_login(self: &Arc<Self>, id: i64) -> AppResult<()> {
        let engine = Arc::clone(self);
        blocking(move || {
            let removed = engine.store().remove_login(id)?;
            if let Some(login) = removed {
                engine.session_users().remove(&login.server);
                engine.passwords.forget(&key_of(&login.server, &login.user));
            }
            Ok(())
        })
        .await
    }

    pub fn trust_server(&self, id: DownloadId, fingerprint: &str) -> AppResult<()> {
        let download = self.store().get(id)?;
        let shown = download.failure.filter(|failure| {
            matches!(failure.kind, FailureKind::ServerUnknown | FailureKind::ServerChanged)
                && failure.detail == fingerprint
        });
        let Some(failure) = shown else {
            return Err(AppError::new(ErrorCode::NotPossibleNow, "This server no longer needs a decision."));
        };
        let server = server_of(&parse(&download.url)?);
        self.store().trust(&server, fingerprint)?;
        self.retry_all(&server, failure.kind)
    }

    fn retry_all(&self, server: &str, kind: FailureKind) -> AppResult<()> {
        self.retry_failed(|download| {
            failed_with(download, kind) && Url::parse(&download.url).is_ok_and(|url| server_of(&url) == server)
        })
    }

    fn retry_failed(&self, wanted: impl Fn(&Download) -> bool) -> AppResult<()> {
        let all = self.store().list()?;
        let waiting: Vec<_> = all.iter().filter(|download| wanted(download)).map(|download| download.id).collect();
        self.resume(&waiting)
    }

    pub(crate) fn proxy(&self, settings: &ProxySettings) -> Proxy {
        let (host, port) = (settings.host.clone(), settings.port);
        let login = (!settings.user.is_empty()).then(|| Login {
            user: settings.user.clone(),
            password: self.passwords.read(PROXY_KEY).unwrap_or_default(),
        });
        match settings.kind {
            ProxyKind::None => Proxy::None,
            ProxyKind::Http => Proxy::Http { host, port, login },
            ProxyKind::Socks5 => Proxy::Socks5 { host, port, login },
        }
    }

    pub async fn proxy_link(self: &Arc<Self>) -> AppResult<Option<Url>> {
        let engine = Arc::clone(self);
        blocking(move || {
            let settings = engine.store().settings()?.proxy;
            if settings.is_incomplete() {
                return Err(AppError::new(ErrorCode::NotPossibleNow, "The proxy in the settings is not filled in."));
            }
            link_to(&engine.proxy(&settings))
        })
        .await
    }

    pub async fn save_proxy_password(self: &Arc<Self>, password: String) -> AppResult<bool> {
        let engine = Arc::clone(self);
        blocking(move || {
            let kept = engine.passwords.keep(PROXY_KEY, &password);
            engine.stop_all(Wish::Wait);
            engine.retry_failed(|download| failed_with(download, FailureKind::ProxyLogin))?;
            Ok(kept)
        })
        .await
    }
}

fn link_to(proxy: &Proxy) -> AppResult<Option<Url>> {
    let (scheme, host, port, login) = match proxy {
        Proxy::None => return Ok(None),
        Proxy::Http { host, port, login } => ("http", host, port, login),
        Proxy::Socks5 { host, port, login } => ("socks5h", host, port, login),
    };
    let wrong = || AppError::new(ErrorCode::Input, "The address of the proxy is not valid.");
    let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.clone() };
    let mut link = Url::parse(&format!("{scheme}://{host}:{port}")).map_err(|_| wrong())?;
    if let Some(login) = login {
        link.set_username(&login.user).map_err(|()| wrong())?;
        link.set_password(Some(&login.password)).map_err(|()| wrong())?;
    }
    Ok(Some(link))
}

fn failed_with(download: &Download, kind: FailureKind) -> bool {
    download.status == Status::Failed && download.failure.as_ref().is_some_and(|failure| failure.kind == kind)
}

fn parse(url: &str) -> AppResult<Url> {
    Url::parse(url).map_err(|error| AppError::new(ErrorCode::NotPossibleNow, format!("The link is damaged: {error}")))
}
