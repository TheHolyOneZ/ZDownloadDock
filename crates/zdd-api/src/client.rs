use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use zdd_app::{AppError, AppEvent};

use crate::place::{read_note, start_app};
use crate::protocol::{Call, LONGEST_LINE, Request, Response};

const START_WITHIN: Duration = Duration::from_secs(20);
const LOOK_AGAIN: Duration = Duration::from_millis(120);

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("ZDownloadDock is not running")]
    NotRunning,
    #[error("ZDownloadDock could not be started: {0}")]
    NotStarted(io::Error),
    #[error("ZDownloadDock was started but does not answer")]
    Silent,
    #[error("the connection to ZDownloadDock ended: {0}")]
    Lost(io::Error),
    #[error("{0}")]
    Refused(AppError),
    #[error("the answer was not understood: {0}")]
    Strange(#[from] serde_json::Error),
}

type Incoming = Box<dyn AsyncRead + Send + Unpin>;
type Outgoing = Box<dyn AsyncWrite + Send + Unpin>;

pub struct Client {
    reader: BufReader<Incoming>,
    writer: Outgoing,
    next: u64,
    events: std::collections::VecDeque<AppEvent>,
}

#[cfg(unix)]
async fn open(address: &str) -> io::Result<(Incoming, Outgoing)> {
    let (reader, writer) = tokio::net::UnixStream::connect(address).await?.into_split();
    Ok((Box::new(reader), Box::new(writer)))
}

#[cfg(windows)]
async fn open(address: &str) -> io::Result<(Incoming, Outgoing)> {
    use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;
    for _ in 0..40 {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(address) {
            Ok(pipe) => {
                let (reader, writer) = tokio::io::split(pipe);
                return Ok((Box::new(reader), Box::new(writer)));
            }
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}

impl Client {
    pub async fn connect(data: &Path) -> Result<Self, ClientError> {
        let note = read_note(data).map_err(|_| ClientError::NotRunning)?;
        let (reader, writer) = open(&note.address).await.map_err(|_| ClientError::NotRunning)?;
        Ok(Self { reader: BufReader::new(reader), writer, next: 1, events: std::collections::VecDeque::new() })
    }

    pub async fn connect_or_start(data: &Path) -> Result<Self, ClientError> {
        if let Ok(client) = Self::connect(data).await {
            return Ok(client);
        }
        start_app(data).map_err(ClientError::NotStarted)?;
        let started = Instant::now();
        while started.elapsed() < START_WITHIN {
            tokio::time::sleep(LOOK_AGAIN).await;
            if let Ok(client) = Self::connect(data).await {
                return Ok(client);
            }
        }
        Err(ClientError::Silent)
    }

    async fn read(&mut self) -> Result<Response, ClientError> {
        let mut line = Vec::new();
        let read = (&mut self.reader).take(LONGEST_LINE).read_until(b'\n', &mut line).await;
        match read {
            Ok(0) => Err(ClientError::Lost(io::ErrorKind::UnexpectedEof.into())),
            Ok(_) => Ok(serde_json::from_slice(&line)?),
            Err(error) => Err(ClientError::Lost(error)),
        }
    }

    pub async fn ask<T: DeserializeOwned>(&mut self, call: Call) -> Result<T, ClientError> {
        let id = self.next;
        self.next += 1;
        let mut text = serde_json::to_vec(&Request { id, call })?;
        text.push(b'\n');
        self.writer.write_all(&text).await.map_err(ClientError::Lost)?;
        self.writer.flush().await.map_err(ClientError::Lost)?;
        loop {
            match self.read().await? {
                Response::Answer { id: of, value } if of == id => return Ok(serde_json::from_value(value)?),
                Response::Problem { id: of, error } if of == id || of == 0 => return Err(ClientError::Refused(error)),
                Response::Event { event } => self.events.push_back(*event),
                _ => {}
            }
        }
    }

    pub async fn event(&mut self) -> Result<Option<AppEvent>, ClientError> {
        if let Some(event) = self.events.pop_front() {
            return Ok(Some(event));
        }
        loop {
            match self.read().await? {
                Response::Event { event } => return Ok(Some(*event)),
                Response::Missed { .. } => return Ok(None),
                _ => {}
            }
        }
    }
}
