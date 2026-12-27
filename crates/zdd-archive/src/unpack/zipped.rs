use std::io::{self, BufReader};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zdd_core::{ArchiveProblem, ArchiveTrouble};
use zip::ZipArchive;
use zip::extra_fields::ExtraField;
use zip::read::{ZipFile, ZipReadOptions};
use zip::result::ZipError;

use super::{damaged, local_time, needs_password, read_link, runs, wrong_password};
use crate::chain::Chain;
use crate::stage::{Meta, Stage};
use crate::{Outcome, disk, trouble};

pub(super) fn unpack(parts: &[PathBuf], password: Option<&str>, stage: &mut Stage) -> Outcome<()> {
    let split =
        parts.last().is_some_and(|last| parts.len() > 1 && crate::kind::ending(&last.to_string_lossy()) == "zip");
    let chain = if split { Chain::split_zip(parts) } else { Chain::open(parts) };
    let chain = chain
        .map_err(|error| if error.kind() == io::ErrorKind::InvalidData { damaged(error) } else { disk(&error) })?;
    let mut archive =
        ZipArchive::new(BufReader::with_capacity(256 * 1024, chain)).map_err(|error| explain(error, false))?;
    if archive.has_overlapping_entries().map_err(|error| explain(error, false))? {
        return Err(trouble(ArchiveTrouble::Dangerous, "Files inside it overlap, like in an archive bomb."));
    }
    let mut total = 0u64;
    let mut locked = false;
    for index in 0..archive.len() {
        let entry = archive.by_index_data(index).map_err(|error| explain(error, false))?;
        total = total.saturating_add(entry.size());
        locked |= entry.encrypted();
    }
    if locked && password.is_none() {
        return Err(needs_password());
    }
    stage.expect(Some(total), archive.len() as u64)?;
    for index in 0..archive.len() {
        let options = ZipReadOptions::new().password(password.map(str::as_bytes));
        let mut file = archive.by_index_with_options(index, options).map_err(|error| explain(error, locked))?;
        let name = file.name().map_err(|error| explain(error, false))?.into_owned();
        let encrypted = file.encrypted();
        let meta = Meta { runs: file.unix_mode().is_some_and(runs), time: time_of(&file) };
        if file.is_dir() {
            stage.folder(&name, true, meta)?;
        } else if file.is_symlink() {
            let target = read_link(&mut file).map_err(|error| broken(error, encrypted))?;
            stage.symlink(&name, true, &target)?;
        } else {
            stage.copy(&name, true, meta, &mut file, &|error| broken(error, encrypted))?;
        }
    }
    Ok(())
}

fn time_of<R: io::Read>(file: &ZipFile<'_, R>) -> Option<SystemTime> {
    let exact = file.extra_data_fields().find_map(|field| match field {
        ExtraField::ExtendedTimestamp(times) => times.mod_time(),
        _ => None,
    });
    if let Some(seconds) = exact {
        return Some(UNIX_EPOCH + Duration::from_secs(seconds.into()));
    }
    let time = file.last_modified()?;
    local_time(
        i16::try_from(time.year()).ok()?,
        i8::try_from(time.month()).ok()?,
        i8::try_from(time.day()).ok()?,
        i8::try_from(time.hour()).ok()?,
        i8::try_from(time.minute()).ok()?,
        i8::try_from(time.second()).ok()?,
    )
}

fn broken(error: io::Error, encrypted: bool) -> ArchiveProblem {
    if encrypted { wrong_password() } else { damaged(error) }
}

fn explain(error: ZipError, locked: bool) -> ArchiveProblem {
    match error {
        ZipError::InvalidPassword => wrong_password(),
        ZipError::CompressionMethodNotSupported(method) => trouble(
            ArchiveTrouble::Unsupported,
            format!("It uses a packing method ZDownloadDock does not know ({method})."),
        ),
        ZipError::UnsupportedArchive(why) => trouble(ArchiveTrouble::Unsupported, why),
        ZipError::Io(error) if locked && error.kind() == io::ErrorKind::InvalidData => wrong_password(),
        other => damaged(other),
    }
}
