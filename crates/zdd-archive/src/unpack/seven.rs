use std::io::BufReader;
use std::path::PathBuf;
use std::time::SystemTime;

use sevenz_rust2::{ArchiveReader, Error, Password};
use zdd_core::{ArchiveProblem, ArchiveTrouble};

use super::{MEMORY, damaged, needs_password, read_link, runs, too_much_memory, wrong_password};
use crate::chain::Chain;
use crate::stage::{Meta, Stage};
use crate::{Outcome, disk, trouble};

const UNIX_MODE_STORED: u32 = 0x8000;
const KIND: u32 = 0o170_000;
const LINK: u32 = 0o120_000;
const REPARSE_POINT: u32 = 0x400;

pub(super) fn unpack(parts: &[PathBuf], password: Option<&str>, stage: &mut Stage) -> Outcome<()> {
    let chain = Chain::open(parts).map_err(|error| disk(&error))?;
    let source = BufReader::with_capacity(256 * 1024, chain);
    let key = password.map_or_else(Password::empty, Password::new);
    let limit = usize::try_from(MEMORY / 1024).unwrap_or(usize::MAX);
    let mut reader =
        ArchiveReader::new_with_memory_limit(source, key, limit).map_err(|error| explain(error, password.is_some()))?;
    let archive = reader.archive();
    let locked = (0..archive.files.len()).any(|index| archive.is_file_encrypted(index));
    if locked && password.is_none() {
        return Err(needs_password());
    }
    let total = archive.files.iter().fold(0u64, |sum, file| sum.saturating_add(file.size));
    stage.expect(Some(total), archive.files.len() as u64)?;
    let mut problem = None;
    let result = reader.for_each_entries(|entry, data| {
        let mode = entry.windows_attributes >> 16;
        let unix = entry.has_windows_attributes && entry.windows_attributes & UNIX_MODE_STORED != 0;
        let meta = Meta {
            runs: unix && runs(mode),
            time: entry.has_last_modified_date.then(|| SystemTime::from(entry.last_modified_date)),
        };
        let special = entry.has_windows_attributes && entry.windows_attributes & REPARSE_POINT != 0;
        let done = if entry.is_anti_item {
            stage.skip()
        } else if entry.is_directory {
            stage.folder(&entry.name, true, meta)
        } else if (unix && mode & KIND == LINK) || special {
            read_link(data)
                .map_err(|_| wrong_or_damaged(locked))
                .and_then(|target| stage.symlink(&entry.name, true, &target))
        } else {
            stage.copy(&entry.name, true, meta, data, &|error| match error.downcast::<Error>() {
                Ok(inner) => explain(inner, locked),
                Err(error) if locked => {
                    tracing::debug!(%error, "a locked entry could not be read");
                    wrong_password()
                }
                Err(error) => damaged(error),
            })
        };
        done.map(|()| true).map_err(|found| {
            problem = Some(found);
            Error::Other("stopped".into())
        })
    });
    match (problem, result) {
        (Some(problem), _) => Err(problem),
        (None, Err(error)) => Err(explain(error, locked)),
        (None, Ok(())) => Ok(()),
    }
}

fn wrong_or_damaged(locked: bool) -> ArchiveProblem {
    if locked { wrong_password() } else { damaged("An entry could not be read.") }
}

fn explain(error: Error, locked: bool) -> ArchiveProblem {
    match error {
        Error::PasswordRequired => needs_password(),
        Error::MaybeBadPassword(_) => wrong_password(),
        Error::MaxMemLimited { .. } => too_much_memory(),
        Error::UnsupportedCompressionMethod(method) => trouble(
            ArchiveTrouble::Unsupported,
            format!("It uses a packing method ZDownloadDock does not know ({method})."),
        ),
        Error::Unsupported(why) => trouble(ArchiveTrouble::Unsupported, why),
        Error::ExternalUnsupported | Error::UnsupportedVersion { .. } => {
            trouble(ArchiveTrouble::Unsupported, "This kind of 7z archive is not supported.")
        }
        _ if locked => wrong_password(),
        Error::ChecksumVerificationFailed => damaged("A checksum in it does not match."),
        Error::Io(error, _) => damaged(error),
        other => damaged(format!("It cannot be read ({other:?}).")),
    }
}
