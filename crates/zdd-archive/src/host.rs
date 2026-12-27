use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;
use zdd_core::{ArchiveProblem, ArchiveTrouble, OwnFolder};

use crate::publish::{make_durable, publish};
use crate::stage::{Limits, Report};
use crate::unpack::Job;
use crate::worker::{ASKED, LONGEST_LINE, Word};
use crate::{Outcome, disk, trouble};

const RESERVE: u64 = 256 * 1024 * 1024;
const KEPT_VARIABLES: [&str; 6] = ["TZ", "LANG", "LC_ALL", "SystemRoot", "LD_LIBRARY_PATH", "TEMP"];

#[derive(Debug, Clone)]
pub struct Unpacker {
    program: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub parts: Vec<PathBuf>,
    pub title: String,
    pub folder: PathBuf,
    pub tag: String,
    pub passwords: Vec<String>,
    pub own_folder: OwnFolder,
    pub bold: bool,
    pub durable: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub place: PathBuf,
    pub results: Vec<PathBuf>,
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub password: Option<usize>,
}

fn stage_path(folder: &Path, tag: &str) -> PathBuf {
    folder.join(format!(".zdd-unpack-{tag}"))
}

pub fn clean_up(folder: &Path, tag: &str) {
    let stage = stage_path(folder, tag);
    if fs::symlink_metadata(&stage).is_ok_and(|found| found.is_dir())
        && let Err(error) = fs::remove_dir_all(&stage)
    {
        tracing::warn!(%error, stage = %stage.display(), "half unpacked files could not be deleted");
    }
}

struct Swept {
    folder: PathBuf,
    tag: String,
}

impl Drop for Swept {
    fn drop(&mut self) {
        clean_up(&self.folder, &self.tag);
    }
}

impl Unpacker {
    pub fn new(program: PathBuf) -> Self {
        Self { program }
    }

    pub fn this_program() -> io::Result<Self> {
        let program = std::env::current_exe()?;
        let running = Path::new("/proc/self/exe");
        Ok(Self::new(if cfg!(target_os = "linux") && running.exists() { running.to_owned() } else { program }))
    }

    fn start(&self) -> io::Result<Child> {
        let mut command = Command::new(&self.program);
        command.arg(ASKED).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let kept = KEPT_VARIABLES.iter().filter_map(|name| Some((name, std::env::var_os(name)?)));
        command.envs(kept.collect::<Vec<(_, OsString)>>()).kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        command.spawn()
    }

    pub async fn unpack(
        &self,
        request: Request,
        stop: &CancellationToken,
        tell: impl FnMut(Progress) + Send,
    ) -> Option<Outcome<Done>> {
        self.run(request, stop, tell).await.transpose()
    }

    async fn run(
        &self,
        request: Request,
        stop: &CancellationToken,
        tell: impl FnMut(Progress) + Send,
    ) -> Outcome<Option<Done>> {
        let Request { parts, title, folder, tag, passwords, own_folder, bold, durable } = request;
        let name = parts.first().and_then(|part| part.file_name()).map(|name| name.to_string_lossy().into_owned());
        let stage = stage_path(&folder, &tag);
        let sweep = Swept { folder: folder.clone(), tag };
        let prepared = {
            let (parts, stage, folder) = (parts.clone(), stage.clone(), folder.clone());
            tokio::task::spawn_blocking(move || prepare(&parts, &stage, &folder)).await
        };
        let (room, packed) = prepared.map_err(inside)??;
        let limits = Limits { room, packed, bold, durable: durable && cfg!(windows) };
        let job = Job { parts, name: name.unwrap_or_default(), stage: stage.clone(), passwords, limits };
        let Some(report) = self.supervise(&job, stop, tell).await? else {
            return Ok(None);
        };
        let published = tokio::task::spawn_blocking(move || {
            if durable {
                make_durable(&folder)?;
            }
            publish(&stage, &folder, &title, own_folder)
        });
        let published = published.await.map_err(inside)?.map_err(|error| disk(&error))?;
        drop(sweep);
        Ok(Some(Done {
            place: published.place,
            results: published.results,
            files: report.files,
            bytes: report.bytes,
            skipped: report.skipped + published.refused,
            password: report.password,
        }))
    }

    async fn supervise(
        &self,
        job: &Job,
        stop: &CancellationToken,
        mut tell: impl FnMut(Progress) + Send,
    ) -> Outcome<Option<Report>> {
        let mut child = self.start().map_err(|error| inside(format!("The unpacker did not start: {error}")))?;
        #[cfg(windows)]
        let _limits = crate::confine::limit(&child);
        let mut line = serde_json::to_string(job).map_err(|_| {
            trouble(ArchiveTrouble::Unsupported, "The path of the archive contains characters that cannot be used.")
        })?;
        line.push('\n');
        let mut input = child.stdin.take().ok_or_else(|| inside("the unpacker has no input"))?;
        let output = child.stdout.take().ok_or_else(|| inside("the unpacker has no output"))?;
        input.write_all(line.as_bytes()).await.map_err(inside)?;
        let mut output = BufReader::new(output);
        let mut end = None;
        loop {
            let mut line = Vec::new();
            let mut limited = (&mut output).take(LONGEST_LINE);
            let read = tokio::select! {
                biased;
                () = stop.cancelled() => {
                    child.kill().await.map_err(inside)?;
                    return Ok(None);
                }
                read = limited.read_until(b'\n', &mut line) => read.map_err(inside)?,
            };
            if read == 0 {
                break;
            }
            match serde_json::from_slice(&line).map_err(inside)? {
                Word::Progress { done, total, file } => tell(Progress { done, total, file }),
                Word::Done(report) => end = Some(Ok(report)),
                Word::Problem(problem) => end = Some(Err(problem)),
            }
        }
        let ended = child.wait().await.map_err(inside)?;
        drop(input);
        end.map(|end| end.map(Some)).unwrap_or_else(|| {
            tracing::warn!(%ended, "the unpacker stopped without an answer");
            Err(trouble(ArchiveTrouble::Damaged, "The archive made the unpacker stop. It is probably damaged."))
        })
    }
}

fn inside(error: impl std::fmt::Display) -> ArchiveProblem {
    trouble(ArchiveTrouble::Internal, error)
}

fn prepare(parts: &[PathBuf], stage: &Path, folder: &Path) -> Outcome<(u64, u64)> {
    let mut packed = 0;
    for part in parts {
        let found = fs::metadata(part).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => trouble(ArchiveTrouble::Gone, "The archive is no longer in its folder."),
            _ => disk(&error),
        })?;
        packed += found.len();
    }
    fs::create_dir_all(folder).map_err(|error| disk(&error))?;
    if fs::symlink_metadata(stage).is_ok() {
        fs::remove_dir_all(stage).map_err(|error| disk(&error))?;
    }
    fs::create_dir(stage).map_err(|error| disk(&error))?;
    let free = fs4::available_space(folder).map_err(|error| disk(&error))?;
    Ok((free.saturating_sub(RESERVE), packed))
}
