mod packed;
mod rar;
mod seven;
mod tarball;
mod zipped;

use std::cell::{Cell, RefCell};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use zdd_core::{ArchiveProblem, ArchiveTrouble};

use crate::chain::Chain;
use crate::kind::{Kind, detect, read_head};
use crate::stage::{Limits, Report, Stage};
use crate::{Outcome, disk, trouble};

pub(crate) const MEMORY: u64 = 1536 * 1024 * 1024;
const LONGEST_LINK: u64 = 4096;

type Shared = Rc<RefCell<Stage>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Job {
    pub(crate) parts: Vec<PathBuf>,
    pub(crate) name: String,
    pub(crate) stage: PathBuf,
    pub(crate) passwords: Vec<String>,
    pub(crate) limits: Limits,
}

pub(crate) fn unpack(job: &Job, tell: impl FnMut(u64, Option<u64>, &str) + 'static) -> Outcome<Report> {
    let mut chain = Chain::open(&job.parts).map_err(|error| disk(&error))?;
    let head = read_head(&mut chain).map_err(|error| disk(&error))?;
    let kind = detect(&head, &job.name).ok_or_else(|| {
        let why =
            if chain.length() == 0 { "The file is empty." } else { "This is not an archive ZDownloadDock knows." };
        trouble(ArchiveTrouble::Unsupported, why)
    })?;
    drop(chain);
    let stage = Shared::new(RefCell::new(Stage::new(job.stage.clone(), job.limits, Box::new(tell))));
    let first = attempt(kind, job, &stage, None);
    let Err(problem) = first else {
        return first;
    };
    if !matches!(problem.kind, ArchiveTrouble::NeedsPassword | ArchiveTrouble::WrongPassword) {
        return Err(problem);
    }
    let mut last = trouble(ArchiveTrouble::NeedsPassword, "This archive needs a password.");
    for (index, password) in job.passwords.iter().enumerate() {
        stage.borrow_mut().clear()?;
        match attempt(kind, job, &stage, Some(password)) {
            Ok(report) => return Ok(Report { password: Some(index), ..report }),
            Err(problem) if problem.kind == ArchiveTrouble::WrongPassword => last = problem,
            Err(problem) => return Err(problem),
        }
    }
    Err(last)
}

fn attempt(kind: Kind, job: &Job, shared: &Shared, password: Option<&str>) -> Outcome<Report> {
    let result = match kind {
        Kind::Zip => zipped::unpack(&job.parts, password, &mut shared.borrow_mut()),
        Kind::Rar => rar::unpack(&job.parts, password, shared),
        Kind::SevenZip => seven::unpack(&job.parts, password, &mut shared.borrow_mut()),
        Kind::Tar => tarball::unpack(source(job)?, &mut shared.borrow_mut()),
        Kind::Packed(pack) => packed::unpack(pack, job, &mut shared.borrow_mut()),
    };
    let mut stage = shared.borrow_mut();
    if let Some(problem) = stage.problem.take() {
        return Err(problem);
    }
    result?;
    stage.finish()
}

fn source(job: &Job) -> Outcome<Chain> {
    Chain::open(&job.parts).map_err(|error| disk(&error))
}

fn damaged(detail: impl std::fmt::Display) -> ArchiveProblem {
    trouble(ArchiveTrouble::Damaged, detail)
}

fn wrong_password() -> ArchiveProblem {
    trouble(ArchiveTrouble::WrongPassword, "None of the passwords fits, or the archive is damaged.")
}

fn needs_password() -> ArchiveProblem {
    trouble(ArchiveTrouble::NeedsPassword, "This archive needs a password.")
}

fn too_much_memory() -> ArchiveProblem {
    trouble(ArchiveTrouble::Unsupported, "Unpacking it needs more memory than ZDownloadDock allows.")
}

fn read_link(reader: &mut dyn Read) -> io::Result<String> {
    let mut target = Vec::new();
    reader.take(LONGEST_LINK).read_to_end(&mut target)?;
    Ok(String::from_utf8_lossy(&target).into_owned())
}

pub(crate) fn runs(mode: u32) -> bool {
    mode & 0o111 != 0
}

fn local_time(year: i16, month: i8, day: i8, hour: i8, minute: i8, second: i8) -> Option<SystemTime> {
    let time = jiff::civil::DateTime::new(year, month, day, hour, minute, second, 0).ok()?;
    Some(time.to_zoned(jiff::tz::TimeZone::system()).ok()?.timestamp().into())
}

struct Counted<R> {
    inner: R,
    read: Rc<Cell<u64>>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.read.set(self.read.get() + read as u64);
        Ok(read)
    }
}

impl<R: Seek> Seek for Counted<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}
