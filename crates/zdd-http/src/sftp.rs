use std::io::SeekFrom;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::AgentClient;
use russh::keys::known_hosts::known_host_keys_path;
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate, load_secret_key};
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::fs::File;
use russh_sftp::client::{Config as SftpConfig, SftpSession};
use russh_sftp::protocol::StatusCode;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use url::Url;

use crate::dial::{Dialer, Login};
use crate::error::TransferError;
use crate::remote::{self, Remote, SshSetup, file_path, readable, server};

const OPEN_TIMEOUT: Duration = Duration::from_secs(60);
const SILENCE_TIMEOUT: Duration = Duration::from_secs(30);
const BLOCK: usize = 256 * 1024;
const WINDOW: u32 = 8 * 1024 * 1024;
const PORT: u16 = 22;
const MOST_KEYS: usize = 5;
const MOST_PROMPTS: usize = 4;

type Verdict = Arc<Mutex<Option<TransferError>>>;

struct Gatekeeper {
    known: Vec<PublicKey>,
    trusted: Vec<String>,
    verdict: Verdict,
}

pub(crate) struct Body {
    file: File,
    _files: SftpSession,
    _session: Handle<Gatekeeper>,
}

impl Gatekeeper {
    fn judge(&self, key: &PublicKey) -> Result<(), TransferError> {
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        if self.trusted.contains(&fingerprint) || self.known.contains(key) {
            return Ok(());
        }
        let same_kind = |known: &PublicKey| kind(known) == kind(key);
        if !self.trusted.is_empty() || self.known.iter().any(same_kind) {
            return Err(TransferError::ServerChanged(fingerprint));
        }
        Err(TransferError::ServerUnknown(fingerprint))
    }
}

impl client::Handler for Gatekeeper {
    type Error = russh::Error;

    async fn check_server_key(&mut self, presented: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let judged = match presented {
            PublicKeyOrCertificate::PublicKey { key, .. } => self.judge(key),
            PublicKeyOrCertificate::Certificate(_) => {
                Err(TransferError::Nonsense("it sent a certificate nobody asked for"))
            }
        };
        let welcome = judged.is_ok();
        *self.verdict.lock().unwrap_or_else(PoisonError::into_inner) = judged.err();
        Ok(welcome)
    }
}

fn kind(key: &PublicKey) -> String {
    if key.algorithm().is_rsa() { "rsa".to_owned() } else { key.algorithm().as_str().to_owned() }
}

fn recorded(path: Option<&Path>, host: &str, port: u16) -> Vec<PublicKey> {
    let Some(path) = path else {
        return Vec::new();
    };
    match known_host_keys_path(host, port, path) {
        Ok(found) => found.into_iter().map(|(_, key)| key).collect(),
        Err(error) => {
            tracing::warn!(%error, "the list of known SSH servers could not be read");
            Vec::new()
        }
    }
}

async fn connect(dialer: &Dialer, host: &str, port: u16, ssh: &SshSetup) -> Result<Handle<Gatekeeper>, TransferError> {
    let known = recorded(ssh.known_hosts.as_deref(), host, port);
    let mut preferred = russh::Preferred::default();
    if !known.is_empty() {
        let kinds: Vec<_> = known.iter().map(kind).collect();
        preferred.key.to_mut().sort_by_key(|offered| {
            let name = if offered.clone().is_rsa() { "rsa" } else { offered.as_str() };
            !kinds.iter().any(|kind| kind == name)
        });
    }
    let mut config = client::Config::default();
    config.window_size = WINDOW;
    config.keepalive_interval = Some(Duration::from_secs(15));
    config.preferred = preferred;
    let verdict = Verdict::default();
    let gatekeeper = Gatekeeper { known, trusted: ssh.trusted.clone(), verdict: Arc::clone(&verdict) };
    let stream = dialer.reach(host, port).await?.stream;
    client::connect_stream(Arc::new(config), stream, gatekeeper).await.map_err(|error| {
        verdict.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_else(|| TransferError::network(error))
    })
}

async fn sign_in(session: &mut Handle<Gatekeeper>, login: Option<&Login>, ssh: &SshSetup) -> Result<(), TransferError> {
    let user = login.map(|login| login.user.as_str()).filter(|user| !user.is_empty()).or(ssh.user.as_deref());
    let user = user.ok_or(TransferError::Login)?;
    if let Some(password) = login.map(|login| login.password.as_str()).filter(|password| !password.is_empty()) {
        let answer = session.authenticate_password(user, password).await.map_err(turned_away)?;
        let accepted = answer.success() || prompts(session, user, password).await.map_err(|_| TransferError::Login)?;
        return if accepted { Ok(()) } else { Err(TransferError::Login) };
    }
    let mut left = MOST_KEYS;
    if ssh.agent && by_agent(session, user, &mut left).await? {
        return Ok(());
    }
    for path in &ssh.keys {
        let Ok(key) = load_secret_key(path, None) else { continue };
        if left == 0 {
            break;
        }
        left -= 1;
        let hash = if key.algorithm().is_rsa() { rsa_hash(session).await? } else { None };
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
        if session.authenticate_publickey(user, key).await.map_err(turned_away)?.success() {
            return Ok(());
        }
    }
    Err(TransferError::Login)
}

fn turned_away(error: russh::Error) -> TransferError {
    match error {
        russh::Error::Disconnect | russh::Error::HUP | russh::Error::SendError | russh::Error::RecvError => {
            TransferError::Login
        }
        other => TransferError::network(other),
    }
}

async fn rsa_hash(session: &Handle<Gatekeeper>) -> Result<Option<HashAlg>, TransferError> {
    Ok(session.best_supported_rsa_hash().await.map_err(TransferError::network)?.flatten())
}

async fn prompts(session: &mut Handle<Gatekeeper>, user: &str, password: &str) -> Result<bool, TransferError> {
    if session.is_closed() {
        return Ok(false);
    }
    let mut answer =
        session.authenticate_keyboard_interactive_start(user, None).await.map_err(TransferError::network)?;
    for _ in 0..MOST_PROMPTS {
        let responses = match answer {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } if prompts.len() > 1 => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                prompts.iter().map(|_| password.to_owned()).collect()
            }
        };
        answer = session.authenticate_keyboard_interactive_respond(responses).await.map_err(TransferError::network)?;
    }
    Ok(false)
}

async fn by_agent(session: &mut Handle<Gatekeeper>, user: &str, left: &mut usize) -> Result<bool, TransferError> {
    #[cfg(unix)]
    let connected = AgentClient::connect_env().await.map(AgentClient::dynamic);
    #[cfg(windows)]
    let connected = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await.map(AgentClient::dynamic);
    let Ok(mut agent) = connected else {
        return Ok(false);
    };
    let Ok(identities) = agent.request_identities().await else {
        return Ok(false);
    };
    for identity in identities {
        let AgentIdentity::PublicKey { key, .. } = identity else { continue };
        if *left == 0 {
            break;
        }
        *left -= 1;
        let hash = if key.algorithm().is_rsa() { rsa_hash(session).await? } else { None };
        match session.authenticate_publickey_with(user, key, hash, &mut agent).await {
            Ok(AuthResult::Success) => return Ok(true),
            Ok(AuthResult::Failure { .. }) => {}
            Err(error) => tracing::debug!(%error, "the SSH agent could not sign"),
        }
    }
    Ok(false)
}

fn refused(error: SftpError) -> TransferError {
    match error {
        SftpError::Status(status) => match status.status_code {
            StatusCode::NoSuchFile => TransferError::Status(404),
            StatusCode::PermissionDenied => TransferError::Status(403),
            StatusCode::NoConnection | StatusCode::ConnectionLost => {
                TransferError::Network(readable(&status.error_message))
            }
            _ => TransferError::Refused(readable(&status.error_message)),
        },
        SftpError::Timeout => TransferError::Silent(SILENCE_TIMEOUT.as_secs()),
        other => TransferError::network(other),
    }
}

pub(crate) async fn open(
    dialer: &Dialer,
    url: &Url,
    login: Option<&Login>,
    ssh: &SshSetup,
    start: u64,
) -> Result<Remote, TransferError> {
    match tokio::time::timeout(OPEN_TIMEOUT, open_file(dialer, url, login, ssh, start)).await {
        Ok(opened) => opened,
        Err(_) => Err(TransferError::Silent(OPEN_TIMEOUT.as_secs())),
    }
}

async fn open_file(
    dialer: &Dialer,
    url: &Url,
    login: Option<&Login>,
    ssh: &SshSetup,
    start: u64,
) -> Result<Remote, TransferError> {
    let path = file_path(url)?;
    let path = path.strip_prefix("/~/").unwrap_or(&path);
    let mut session = connect(dialer, server(url)?, url.port().unwrap_or(PORT), ssh).await?;
    sign_in(&mut session, login, ssh).await?;
    let channel = session.channel_open_session().await.map_err(TransferError::network)?;
    channel.request_subsystem(true, "sftp").await.map_err(TransferError::network)?;
    let config = SftpConfig { request_timeout_secs: SILENCE_TIMEOUT.as_secs(), ..SftpConfig::default() };
    let files = SftpSession::new_with_config(channel.into_stream(), config).await.map_err(refused)?;
    let mut file = files.open(path).await.map_err(refused)?;
    let facts = file.metadata().await.map_err(refused)?;
    if facts.is_dir() {
        return Err(TransferError::BadLink("the link points to a folder, not to a file".into()));
    }
    if start > 0 {
        file.seek(SeekFrom::Start(start)).await.map_err(TransferError::network)?;
    }
    Ok(Remote {
        total: facts.size,
        modified: facts.mtime.map(|seconds| seconds.to_string()),
        ranged: facts.size.is_some(),
        body: remote::Body::Sftp(Box::new(Body { file, _files: files, _session: session })),
    })
}

impl Body {
    pub(crate) async fn chunk(&mut self) -> Result<Option<Bytes>, TransferError> {
        let mut block = BytesMut::with_capacity(BLOCK);
        match tokio::time::timeout(SILENCE_TIMEOUT, self.file.read_buf(&mut block)).await {
            Err(_) => Err(TransferError::Silent(SILENCE_TIMEOUT.as_secs())),
            Ok(Err(error)) => Err(TransferError::network(error)),
            Ok(Ok(0)) => Ok(None),
            Ok(Ok(_)) => Ok(Some(block.freeze())),
        }
    }
}
