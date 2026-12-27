use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use zdd_archive::rename_new;
use zdd_core::file_name::first_free;

pub(crate) fn move_into(from: &Path, folder: &Path, name: &str) -> io::Result<PathBuf> {
    let wanted = folder.join(name);
    if wanted == from {
        return Ok(wanted);
    }
    fs::create_dir_all(folder)?;
    if folder.starts_with(from) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a folder cannot be moved into itself"));
    }
    loop {
        let free = first_free(name, |candidate| fs::symlink_metadata(folder.join(candidate)).is_ok());
        let target = folder.join(free);
        match rename_new(from, &target) {
            Ok(()) => return Ok(target),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                let hidden = folder.join(format!(".{}.zdd-move", target_name(&target)));
                let copied = copy(from, &hidden).and_then(|()| rename_new(&hidden, &target));
                if let Err(error) = copied {
                    let _ = remove(&hidden);
                    if error.kind() == io::ErrorKind::AlreadyExists {
                        continue;
                    }
                    return Err(error);
                }
                remove(from)?;
                return Ok(target);
            }
            Err(error) => return Err(error),
        }
    }
}

fn target_name(path: &Path) -> String {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    name.chars().take(60).collect()
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(from)?;
    if kind.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if kind.is_symlink() {
        return link(&fs::read_link(from)?, to);
    }
    let copied = fs::copy(from, to)?;
    if copied != kind.len() {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the copy is not complete"));
    }
    let file = fs::File::options().write(true).open(to)?;
    if let Ok(time) = kind.modified() {
        let _ = file.set_modified(time);
    }
    file.sync_all()
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

#[cfg(not(unix))]
fn link(_target: &Path, _at: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "links cannot be moved to another disk"))
}

fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }
}
