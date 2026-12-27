use std::io;
use std::path::Path;
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use zdd_app::{AppError, Engine, ErrorCode};

use crate::answer::{Front, answer};
use crate::place::{Note, own_program, write_note};
use crate::protocol::{Call, LONGEST_LINE, Request, Response};

const WAITING_LINES: usize = 256;
const MOST_VISITORS: usize = 32;

pub struct Served {
    task: JoinHandle<()>,
    #[cfg(unix)]
    address: String,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.task.abort();
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&self.address);
        }
    }
}

fn secret() -> io::Result<String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(unix)]
fn address_for(data: &Path) -> io::Result<String> {
    let shared = |folder: std::path::PathBuf| match std::env::var_os("FLATPAK_ID") {
        Some(id) => folder.join("app").join(id),
        None => folder,
    };
    let folder = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .map(shared)
        .filter(|folder| folder.is_dir())
        .unwrap_or_else(|| data.to_owned());
    Ok(folder.join(format!("zdownloaddock-{}.sock", secret()?)).to_string_lossy().into_owned())
}

#[cfg(windows)]
fn address_for(_: &Path) -> io::Result<String> {
    Ok(format!(r"\\.\pipe\zdownloaddock-{}", secret()?))
}

#[cfg(unix)]
pub fn serve(engine: Arc<Engine>, front: Arc<dyn Front>, data: &Path) -> io::Result<Served> {
    use std::os::unix::fs::PermissionsExt;

    if let Ok(old) = crate::place::read_note(data)
        && old.address.ends_with(".sock")
    {
        let _ = std::fs::remove_file(old.address);
    }
    let address = address_for(data)?;
    let listener = std::os::unix::net::UnixListener::bind(&address)?;
    std::fs::set_permissions(&address, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    let listener = tokio::net::UnixListener::from_std(listener)?;
    let mine = std::fs::metadata(&address).map(|found| std::os::unix::fs::MetadataExt::uid(&found))?;
    write_note(data, &Note { address: address.clone(), program: own_program() })?;
    let places = Arc::new(tokio::sync::Semaphore::new(MOST_VISITORS));
    let task = tokio::spawn(async move {
        loop {
            let Ok(place) = Arc::clone(&places).acquire_owned().await else { return };
            match listener.accept().await {
                Ok((stream, _)) if stream.peer_cred().is_ok_and(|peer| peer.uid() == mine) => {
                    let (engine, front) = (Arc::clone(&engine), Arc::clone(&front));
                    tokio::spawn(async move {
                        let (reader, writer) = stream.into_split();
                        attend(engine, front, reader, writer).await;
                        drop(place);
                    });
                }
                Ok(_) => tracing::warn!("another user tried to talk to the app"),
                Err(error) => {
                    tracing::warn!(%error, "a visitor could not be let in");
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
            }
        }
    });
    Ok(Served { task, address })
}

#[cfg(windows)]
pub fn serve(engine: Arc<Engine>, front: Arc<dyn Front>, data: &Path) -> io::Result<Served> {
    use tokio::net::windows::named_pipe::ServerOptions;

    let address = address_for(data)?;
    let mut next = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&address)?;
    write_note(data, &Note { address: address.clone(), program: own_program() })?;
    let places = Arc::new(tokio::sync::Semaphore::new(MOST_VISITORS));
    let task = tokio::spawn(async move {
        loop {
            let Ok(place) = Arc::clone(&places).acquire_owned().await else { return };
            if let Err(error) = next.connect().await {
                tracing::warn!(%error, "a visitor could not be let in");
            }
            let fresh = loop {
                match ServerOptions::new().reject_remote_clients(true).create(&address) {
                    Ok(fresh) => break fresh,
                    Err(error) => {
                        tracing::warn!(%error, "the next pipe could not be opened");
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    }
                }
            };
            let stream = std::mem::replace(&mut next, fresh);
            let (engine, front) = (Arc::clone(&engine), Arc::clone(&front));
            tokio::spawn(async move {
                let (reader, writer) = tokio::io::split(stream);
                attend(engine, front, reader, writer).await;
                drop(place);
            });
        }
    });
    Ok(Served { task })
}

async fn attend(
    engine: Arc<Engine>,
    front: Arc<dyn Front>,
    reader: impl AsyncRead + Unpin + Send,
    mut writer: impl AsyncWrite + Unpin + Send + 'static,
) {
    let (sender, mut lines) = mpsc::channel::<Response>(WAITING_LINES);
    let writing = tokio::spawn(async move {
        while let Some(response) = lines.recv().await {
            let Ok(mut text) = serde_json::to_vec(&response) else { continue };
            text.push(b'\n');
            if writer.write_all(&text).await.is_err() || writer.flush().await.is_err() {
                return;
            }
        }
    });
    let mut reader = BufReader::new(reader);
    let mut watching: Option<JoinHandle<()>> = None;
    loop {
        let mut line = Vec::new();
        match (&mut reader).take(LONGEST_LINE).read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) if !line.ends_with(b"\n") => break,
            Ok(_) => {}
        }
        let request = match serde_json::from_slice::<Request>(&line) {
            Ok(request) => request,
            Err(error) => {
                let error = AppError::new(ErrorCode::Input, format!("This was not understood: {error}"));
                if sender.send(Response::Problem { id: 0, error }).await.is_err() {
                    break;
                }
                continue;
            }
        };
        if request.call == Call::Watch && watching.is_none() {
            watching = Some(tokio::spawn(watch(engine.subscribe(), sender.clone())));
        }
        let (engine, front, sender) = (Arc::clone(&engine), Arc::clone(&front), sender.clone());
        tokio::spawn(async move {
            let response = match answer(&engine, front.as_ref(), request.call).await {
                Ok(value) => Response::Answer { id: request.id, value },
                Err(error) => Response::Problem { id: request.id, error },
            };
            let _ = sender.send(response).await;
        });
    }
    if let Some(watching) = watching {
        watching.abort();
    }
    drop(sender);
    let _ = writing.await;
}

async fn watch(mut events: tokio::sync::broadcast::Receiver<zdd_app::AppEvent>, sender: mpsc::Sender<Response>) {
    loop {
        let response = match events.recv().await {
            Ok(event) => Response::Event { event: Box::new(event) },
            Err(RecvError::Lagged(events)) => Response::Missed { events },
            Err(RecvError::Closed) => return,
        };
        if sender.send(response).await.is_err() {
            return;
        }
    }
}
