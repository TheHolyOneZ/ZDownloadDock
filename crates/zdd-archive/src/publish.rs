use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use zdd_core::OwnFolder;
use zdd_core::file_name::{component, first_free};

use crate::stage::stays_inside;

pub(crate) struct Published {
    pub(crate) place: PathBuf,
    pub(crate) results: Vec<PathBuf>,
    pub(crate) refused: u64,
}

pub(crate) fn publish(stage: &Path, folder: &Path, title: &str, own: OwnFolder) -> io::Result<Published> {
    let refused = inspect(stage, stage)?;
    let mut found: Vec<fs::DirEntry> = fs::read_dir(stage)?.collect::<Result<_, _>>()?;
    found.sort_by_key(fs::DirEntry::file_name);
    let together = match own {
        OwnFolder::Always => true,
        OwnFolder::Never => false,
        OwnFolder::Auto => found.len() != 1,
    };
    if together {
        let place = settle(stage, folder, &component(title), true)?;
        return Ok(Published { place: place.clone(), results: vec![place], refused });
    }
    let mut results = Vec::with_capacity(found.len());
    for entry in found {
        let directory = entry.file_type()?.is_dir();
        results.push(settle(&entry.path(), folder, &entry.file_name().to_string_lossy(), directory)?);
    }
    fs::remove_dir(stage)?;
    let place = match results.as_slice() {
        [one] => one.clone(),
        _ => folder.to_owned(),
    };
    Ok(Published { place, results, refused })
}

fn settle(from: &Path, folder: &Path, name: &str, directory: bool) -> io::Result<PathBuf> {
    let taken = |candidate: &str| fs::symlink_metadata(folder.join(candidate)).is_ok();
    loop {
        let free = if directory {
            (0u32..)
                .map(|number| if number == 0 { name.to_owned() } else { format!("{name} ({number})") })
                .find(|candidate| !taken(candidate))
                .unwrap_or_else(|| name.to_owned())
        } else {
            first_free(name, taken)
        };
        let target = folder.join(free);
        match rename_new(from, &target) {
            Ok(()) => return Ok(target),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

#[cfg(target_os = "linux")]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => rename_if_free(from, to),
        other => other.map_err(io::Error::from),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    rename_if_free(from, to)
}

fn rename_if_free(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

fn inspect(folder: &Path, root: &Path) -> io::Result<u64> {
    let mut refused = 0;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            refused += inspect(&path, root)?;
        } else if kind.is_symlink() {
            let target = fs::read_link(&path)?;
            let inside = path.strip_prefix(root).unwrap_or(&path);
            let shown = target.to_string_lossy();
            if !stays_inside(inside, &if cfg!(windows) { shown.replace('\\', "/") } else { shown.into_owned() }) {
                fs::remove_file(&path)?;
                refused += 1;
            }
        } else if !kind.is_file() {
            fs::remove_file(&path)?;
            refused += 1;
        }
    }
    Ok(refused)
}

pub(crate) fn make_durable(folder: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    rustix::fs::syncfs(fs::File::open(folder)?)?;
    let _ = folder;
    Ok(())
}
