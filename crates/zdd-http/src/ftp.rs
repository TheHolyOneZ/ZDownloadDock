use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use url::Url;

use crate::dial::{BoxedStream, Dialer, Login, Session};
use crate::error::TransferError;
use crate::remote::{self, Remote, file_path, readable, server};

const OPEN_TIMEOUT: Duration = Duration::from_secs(60);
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
const LONGEST_LINE: u64 = 4096;
const MOST_LINES: usize = 500;
const BLOCK: usize = 128 * 1024;
const PLAIN_PORT: u16 = 21;
const SECURE_PORT: u16 = 990;

struct Reply {
    code: u16,
    text: String,
}

struct Control {
    stream: BufReader<BoxedStream>,
    peer: Option<SocketAddr>,
    session: Session,
}

pub(crate) struct Body {
    data: BoxedStream,
    control: Control,
    ended: bool,
}

impl Reply {
    fn problem(self) -> TransferError {
        let text = readable(&self.text);
        let lower = text.to_ascii_lowercase();
        match self.code {
            421 => TransferError::Busy { seconds: None, status: 421 },
            332 | 430 | 530 => TransferError::Login,
            550 if lower.contains("permission") || lower.contains("denied") => TransferError::Status(403),
            550 => TransferError::Status(404),
            400..=499 => TransferError::Network(format!("the server said: {text}")),
            _ => TransferError::Refused(text),
        }
    }

    fn expect(self, codes: &[u16]) -> Result<Self, TransferError> {
        if codes.contains(&self.code) { Ok(self) } else { Err(self.problem()) }
    }
}

impl Control {
    async fn line(&mut self) -> Result<String, TransferError> {
        let mut line = Vec::new();
        (&mut self.stream).take(LONGEST_LINE).read_until(b'\n', &mut line).await.map_err(TransferError::network)?;
        if line.last() != Some(&b'\n') {
            return Err(TransferError::Network("the server ended the conversation".into()));
        }
        Ok(String::from_utf8_lossy(&line).trim_end().to_owned())
    }

    async fn whole_reply(&mut self) -> Result<Reply, TransferError> {
        const ODD: TransferError = TransferError::Nonsense("this is not an FTP reply");
        let first = self.line().await?;
        let code: u16 = first.get(..3).and_then(|code| code.parse().ok()).ok_or(ODD)?;
        let text = first.get(4..).unwrap_or_default().to_owned();
        if first.as_bytes().get(3) == Some(&b'-') {
            let end = format!("{code} ");
            let bare = code.to_string();
            for _ in 0..MOST_LINES {
                let line = self.line().await?;
                if line.starts_with(&end) || line == bare {
                    return Ok(Reply { code, text });
                }
            }
            return Err(ODD);
        }
        Ok(Reply { code, text })
    }

    async fn reply(&mut self) -> Result<Reply, TransferError> {
        match tokio::time::timeout(REPLY_TIMEOUT, self.whole_reply()).await {
            Ok(reply) => reply,
            Err(_) => Err(TransferError::Silent(REPLY_TIMEOUT.as_secs())),
        }
    }

    async fn ask(&mut self, command: &str) -> Result<Reply, TransferError> {
        if command.bytes().any(|byte| matches!(byte, b'\r' | b'\n' | 0)) {
            return Err(TransferError::BadLink("the link or login contains characters FTP does not allow".into()));
        }
        self.stream.write_all(format!("{command}\r\n").as_bytes()).await.map_err(TransferError::network)?;
        self.stream.flush().await.map_err(TransferError::network)?;
        self.reply().await
    }

    async fn secured(self, host: &str) -> Result<Self, TransferError> {
        if !self.stream.buffer().is_empty() {
            return Err(TransferError::Nonsense("it sent data before the secure connection was ready"));
        }
        let stream = self.session.secure(host, self.stream.into_inner()).await?;
        Ok(Self { stream: BufReader::new(stream), ..self })
    }

    async fn data(&mut self, dialer: &Dialer, host: &str) -> Result<BoxedStream, TransferError> {
        let old_only = self.peer.is_some_and(|peer| peer.is_ipv4());
        let extended = self.ask("EPSV").await?;
        let port = if extended.code == 229 {
            extended_port(&extended.text)
        } else if old_only || self.peer.is_none() {
            let passive = self.ask("PASV").await?.expect(&[227])?;
            passive_port(&passive.text)
        } else {
            return Err(extended.problem());
        };
        let port = port.ok_or(TransferError::Nonsense("it did not say where the data is"))?;
        let target = self.peer.map_or_else(|| host.to_owned(), |peer| peer.ip().to_string());
        Ok(dialer.reach(&target, port).await?.stream)
    }
}

fn extended_port(text: &str) -> Option<u16> {
    let inside = text.split_once('(')?.1.split_once(')')?.0;
    let mark = inside.chars().next()?;
    inside.split(mark).nth(3)?.parse().ok()
}

fn passive_port(text: &str) -> Option<u16> {
    let start = text.find(|character: char| character.is_ascii_digit())?;
    let numbers: Vec<u8> = text[start..]
        .split(|character: char| !character.is_ascii_digit())
        .take(6)
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    match numbers[..] {
        [_, _, _, _, high, low] => Some(u16::from(high) * 256 + u16::from(low)),
        _ => None,
    }
}

async fn greet(dialer: &Dialer, host: &str, port: u16, at_once: bool) -> Result<Control, TransferError> {
    let reached = dialer.reach(host, port).await?;
    let session = dialer.own_session();
    let stream = if at_once { session.secure(host, reached.stream).await? } else { reached.stream };
    let mut control = Control { stream: BufReader::new(stream), peer: reached.peer, session };
    let mut hello = control.reply().await?;
    if hello.code == 120 {
        hello = control.reply().await?;
    }
    hello.expect(&[220])?;
    Ok(control)
}

async fn upgrade(mut control: Control, host: &str) -> Result<Control, TransferError> {
    control.ask("AUTH TLS").await?.expect(&[234])?;
    control.secured(host).await
}

async fn connect(dialer: &Dialer, url: &Url, host: &str) -> Result<Control, TransferError> {
    match (url.scheme(), url.port()) {
        ("ftps", None) => match greet(dialer, host, SECURE_PORT, true).await {
            Err(TransferError::Network(_)) => upgrade(greet(dialer, host, PLAIN_PORT, false).await?, host).await,
            other => other,
        },
        ("ftps", Some(port)) if port != PLAIN_PORT => greet(dialer, host, port, true).await,
        ("ftp", port) => greet(dialer, host, port.unwrap_or(PLAIN_PORT), false).await,
        (_, port) => upgrade(greet(dialer, host, port.unwrap_or(PLAIN_PORT), false).await?, host).await,
    }
}

async fn sign_in(control: &mut Control, login: Option<&Login>) -> Result<(), TransferError> {
    let (user, password) =
        login.map_or(("anonymous", "anonymous@"), |login| (login.user.as_str(), login.password.as_str()));
    let answer = control.ask(&format!("USER {user}")).await?;
    if answer.code == 331 {
        control.ask(&format!("PASS {password}")).await?.expect(&[230, 202])?;
    } else {
        answer.expect(&[230, 232])?;
    }
    Ok(())
}

async fn size(control: &mut Control, path: &str) -> Result<Option<u64>, TransferError> {
    let reply = control.ask(&format!("SIZE {path}")).await?;
    Ok(if reply.code == 213 { reply.text.trim().parse().ok() } else { None })
}

pub(crate) async fn open(
    dialer: &Dialer,
    url: &Url,
    login: Option<&Login>,
    start: u64,
) -> Result<Remote, TransferError> {
    match tokio::time::timeout(OPEN_TIMEOUT, open_file(dialer, url, login, start)).await {
        Ok(opened) => opened,
        Err(_) => Err(TransferError::Silent(OPEN_TIMEOUT.as_secs())),
    }
}

async fn open_file(dialer: &Dialer, url: &Url, login: Option<&Login>, start: u64) -> Result<Remote, TransferError> {
    let host = server(url)?;
    let full = file_path(url)?;
    let full = full.split_once(";type=").map_or(full.as_str(), |(path, _)| path);
    let secure = url.scheme() != "ftp";
    let mut control = connect(dialer, url, host).await?;
    sign_in(&mut control, login).await?;
    if secure {
        control.ask("PBSZ 0").await?.expect(&[200])?;
        control.ask("PROT P").await?.expect(&[200])?;
    }
    control.ask("TYPE I").await?.expect(&[200])?;
    let _ = control.ask("OPTS UTF8 ON").await?;

    let mut path = full.trim_start_matches('/');
    if full.starts_with("//") {
        path = &full[1..];
    }
    let mut total = size(&mut control, path).await?;
    if total.is_none() && !path.starts_with('/') {
        total = size(&mut control, full).await?;
        if total.is_some() {
            path = full;
        }
    }
    let changed = control.ask(&format!("MDTM {path}")).await?;
    let modified = (changed.code == 213).then(|| readable(&changed.text));

    let plain = control.data(dialer, host).await?;
    let restarts = if start > 0 {
        control.ask(&format!("REST {start}")).await?.code == 350
    } else {
        control.ask("REST 1").await?.code == 350 && control.ask("REST 0").await?.code == 350
    };
    if start > 0 && !restarts {
        return Err(TransferError::Changed);
    }
    let mut begun = control.ask(&format!("RETR {path}")).await?;
    let mut data = plain;
    if begun.code == 550 && start == 0 && !path.starts_with('/') && total.is_none() {
        data = control.data(dialer, host).await?;
        begun = control.ask(&format!("RETR {full}")).await?;
    }
    begun.expect(&[125, 150])?;
    if secure {
        data = control.session.secure(host, data).await?;
    }
    let body = Body { data, control, ended: false };
    Ok(Remote { total, modified, ranged: restarts && total.is_some(), body: remote::Body::Ftp(Box::new(body)) })
}

impl Body {
    pub(crate) async fn chunk(&mut self) -> Result<Option<Bytes>, TransferError> {
        if self.ended {
            return Ok(None);
        }
        let mut block = BytesMut::with_capacity(BLOCK);
        let read = tokio::time::timeout(REPLY_TIMEOUT, self.data.read_buf(&mut block)).await;
        match read {
            Err(_) => Err(TransferError::Silent(REPLY_TIMEOUT.as_secs())),
            Ok(Ok(0)) => self.finish().await,
            Ok(Err(error)) if error.kind() == io::ErrorKind::UnexpectedEof => self.finish().await,
            Ok(Err(error)) => Err(TransferError::network(error)),
            Ok(Ok(_)) => Ok(Some(block.freeze())),
        }
    }

    async fn finish(&mut self) -> Result<Option<Bytes>, TransferError> {
        self.ended = true;
        self.control.reply().await?.expect(&[226, 250])?;
        Ok(None)
    }
}
