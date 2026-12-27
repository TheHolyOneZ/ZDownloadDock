use std::io::{self, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use rars::filename::{LegacyNameEncoding, decoded_name};
use rars::{
    Archive, ArchiveReadOptions, ArchiveReader, AttrSource, Error, ErrorKind, ExtractedEntryMeta, ExtractedLink,
    detect_volume_legacy_name_encoding, extract_volumes_with_links, volume_members,
};
use zdd_core::{ArchiveProblem, ArchiveTrouble};

use super::{MEMORY, Shared, damaged, needs_password, runs, too_much_memory, wrong_password};
use crate::set::PartSet;
use crate::stage::{Meta, Slot};
use crate::{Outcome, trouble};

const MOST_HEADERS: u64 = 5_000_000;

fn options(password: Option<&str>) -> ArchiveReadOptions<'_> {
    let mut options = ArchiveReadOptions::with_optional_password(password.map(str::as_bytes))
        .with_max_header_count(MOST_HEADERS)
        .with_max_reader_workspace_bytes(MEMORY);
    options.rar50_dictionary_size_limit = Some(MEMORY);
    options
}

pub(super) fn unpack(parts: &[PathBuf], password: Option<&str>, stage: &Shared) -> Outcome<()> {
    let options = options(password);
    let locked = |error: &Error| explain(error, password.is_some());
    let volumes: Vec<Archive> = parts
        .iter()
        .map(|part| ArchiveReader::read_path_with_options(part, options))
        .collect::<Result<_, _>>()
        .map_err(|error| locked(&error))?;
    if volumes.iter().any(|volume| volume.truncation().is_some()) {
        return Err(damaged("It is incomplete, the end is missing."));
    }
    if volumes.last().is_some_and(|last| last.has_next_volume() == Some(true)) {
        return Err(missing(parts));
    }
    let secret = volumes.iter().flat_map(Archive::members).any(|member| member.meta.is_encrypted);
    if secret && password.is_none() {
        return Err(needs_password());
    }
    let members = volume_members(&volumes)
        .map_err(|error| if is_missing(&error) { missing(parts) } else { explain(&error, secret) })?;
    let total = members.iter().fold(0u64, |sum, member| sum.saturating_add(member.meta.unpacked_size));
    stage.borrow_mut().expect(Some(total), members.len() as u64)?;
    let encoding = detect_volume_legacy_name_encoding(&volumes);
    let result = extract(&volumes, options, encoding, stage);
    result.map_err(|error| if is_missing(&error) { missing(parts) } else { explain(&error, secret) })
}

fn is_missing(error: &Error) -> bool {
    match error {
        Error::MissingVolume => true,
        Error::InVolume { source, .. } | Error::AtEntry { source, .. } | Error::AtArchiveOffset { source, .. } => {
            is_missing(source)
        }
        _ => false,
    }
}

fn missing(parts: &[PathBuf]) -> ArchiveProblem {
    let next = parts.first().and_then(|first| PartSet::next_after(first, parts.len()));
    trouble(ArchiveTrouble::MissingPart, next.unwrap_or_else(|| "The next part".into()))
}

struct Sink {
    stage: Shared,
    slot: Option<Slot>,
}

impl Write for Sink {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let Some(slot) = &mut self.slot else {
            return Err(io::ErrorKind::WriteZero.into());
        };
        let mut stage = self.stage.borrow_mut();
        match stage.put(slot, data) {
            Ok(()) => Ok(data.len()),
            Err(problem) => {
                let shown = io::Error::other(problem.detail.clone());
                stage.problem.get_or_insert(problem);
                Err(shown)
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        if let Some(slot) = self.slot.take() {
            let mut stage = self.stage.borrow_mut();
            if let Err(problem) = stage.end(slot) {
                stage.problem.get_or_insert(problem);
            }
        }
    }
}

fn extract(
    volumes: &[Archive],
    options: ArchiveReadOptions<'_>,
    encoding: Option<LegacyNameEncoding>,
    shared: &Shared,
) -> Result<(), Error> {
    let refuse = |problem: ArchiveProblem| {
        shared.borrow_mut().problem.get_or_insert(problem);
        Error::InvalidArgument("refused")
    };
    extract_volumes_with_links(
        volumes,
        options,
        |meta| {
            let name = shown(&meta.name, meta.name_is_unicode, encoding)?;
            if meta.is_directory {
                shared.borrow_mut().folder(&name, true, meta_of(meta)).map_err(refuse)?;
                return Ok(Box::new(io::sink()));
            }
            let slot = shared.borrow_mut().begin(&name, true, meta_of(meta)).map_err(refuse)?;
            Ok(Box::new(Sink { stage: Rc::clone(shared), slot: Some(slot) }))
        },
        |meta, link| {
            let name = shown(&meta.name, meta.name_is_unicode, encoding)?;
            let target = String::from_utf8_lossy(link.target()).into_owned();
            let mut stage = shared.borrow_mut();
            let made = match link {
                ExtractedLink::HardLink { .. } | ExtractedLink::FileCopy { .. } => stage.same_as(&name, true, &target),
                ExtractedLink::Symlink { .. } => stage.symlink(&name, true, &target),
                ExtractedLink::WindowsSymlink { .. } => stage.symlink(&name, true, &target.replace('\\', "/")),
                _ => stage.skip(),
            };
            drop(stage);
            made.map_err(refuse)
        },
    )
}

fn shown(name: &[u8], unicode: bool, encoding: Option<LegacyNameEncoding>) -> Result<String, Error> {
    Ok(String::from_utf8_lossy(&decoded_name(name, unicode, encoding)?).into_owned())
}

fn meta_of(meta: &ExtractedEntryMeta) -> Meta {
    let unix = meta.attr_source == AttrSource::Unix;
    Meta {
        runs: unix && u32::try_from(meta.file_attr).is_ok_and(runs),
        time: meta.modified.and_then(|time| SystemTime::try_from(time).ok()),
    }
}

fn explain(error: &Error, locked: bool) -> ArchiveProblem {
    match error.kind() {
        ErrorKind::PasswordRequired => needs_password(),
        ErrorKind::BadPassword => wrong_password(),
        ErrorKind::ResourceLimit => too_much_memory(),
        ErrorKind::UnsupportedFormat | ErrorKind::UnsupportedFeature => {
            trouble(ArchiveTrouble::Unsupported, format!("This kind of RAR archive is not supported ({error})."))
        }
        ErrorKind::ChecksumMismatch | ErrorKind::InvalidArchive if locked => wrong_password(),
        ErrorKind::ChecksumMismatch => damaged("A checksum in it does not match."),
        _ => damaged(error),
    }
}
