use std::io::Read;
use std::time::{Duration, UNIX_EPOCH};

use tar::{Archive, EntryType};

use super::{damaged, runs};
use crate::Outcome;
use crate::stage::{Meta, Stage};

pub(super) fn unpack(source: impl Read, stage: &mut Stage) -> Outcome<()> {
    let mut archive = Archive::new(source);
    archive.set_ignore_zeros(false);
    let mut any = false;
    for entry in archive.entries().map_err(damaged)? {
        let mut entry = entry.map_err(damaged)?;
        any = true;
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let target = entry.link_name_bytes().map(|target| String::from_utf8_lossy(&target).into_owned());
        let header = entry.header();
        let meta = Meta {
            runs: header.mode().is_ok_and(runs),
            time: header.mtime().ok().and_then(|seconds| UNIX_EPOCH.checked_add(Duration::from_secs(seconds))),
        };
        match (header.entry_type(), target) {
            (EntryType::Directory, _) => stage.folder(&name, false, meta)?,
            (EntryType::Regular, _) if name.ends_with('/') => stage.folder(&name, false, meta)?,
            (EntryType::Regular | EntryType::Continuous | EntryType::GNUSparse, _) => {
                stage.copy(&name, false, meta, &mut entry, &|error| damaged(error))?;
            }
            (EntryType::Symlink, Some(target)) => stage.symlink(&name, false, &target)?,
            (EntryType::Link, Some(target)) => stage.same_as(&name, false, &target)?,
            (EntryType::XGlobalHeader, _) => {}
            _ => stage.skip()?,
        }
    }
    if any { Ok(()) } else { Err(damaged("There is nothing in it.")) }
}
