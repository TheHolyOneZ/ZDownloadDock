use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, PoisonError};

use zdd_core::{Download, DownloadId, DownloadKind, Status};
use zdd_http::part_path;

use crate::AppResult;
use crate::engine::{AppEvent, Engine, Wish};

pub type Trash = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

pub(crate) fn no_trash() -> Trash {
    Arc::new(|_| Err("this system has no trash".into()))
}

fn delete(path: &Path) {
    let gone = if path.is_dir() && !path.is_symlink() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
    if let Err(error) = gone
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(%error, path = %path.display(), "a file could not be deleted");
    }
}

fn inside(folder: &Path, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    let plain = relative.components().all(|part| matches!(part, Component::Normal(_)));
    (plain && !relative.as_os_str().is_empty()).then(|| folder.join(relative))
}

fn remove_empty(folder: &Path, stop: &Path) {
    let mut at = folder;
    while at != stop && at.starts_with(stop) && fs::remove_dir(at).is_ok() {
        let Some(parent) = at.parent() else { return };
        at = parent;
    }
}

fn holds_only(folder: &Path, known: &[PathBuf]) -> bool {
    let Ok(entries) = fs::read_dir(folder) else { return false };
    entries.flatten().all(|entry| {
        let path = entry.path();
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_folder { holds_only(&path, known) } else { known.contains(&path) }
    })
}

impl Engine {
    pub fn remove(&self, ids: &[DownloadId], with_files: bool) -> AppResult<()> {
        let hidden = self.store().hide(ids, with_files, self.clock.now())?;
        for id in &hidden {
            self.ask_to_stop(*id, Wish::Remove);
        }
        if !hidden.is_empty() {
            self.emit(AppEvent::Removed { ids: hidden });
            self.wake.notify_one();
        }
        Ok(())
    }

    pub fn restore(&self, ids: &[DownloadId]) -> AppResult<()> {
        let back = {
            let _alone = self.removing.lock().unwrap_or_else(PoisonError::into_inner);
            self.store().unhide(ids)?
        };
        for download in &back {
            self.wish_again(download.id);
        }
        let known: Vec<DownloadId> = back.iter().map(|download| download.id).collect();
        self.changed(back);
        for record in self.store().extractions()? {
            if record.shown.download.is_some_and(|id| known.contains(&id)) {
                self.emit(AppEvent::Extraction { extraction: Box::new(record.shown) });
            }
        }
        self.wake.notify_one();
        Ok(())
    }

    pub(crate) fn purge(&self, latest: i64) {
        let gone = match self.store().hidden_until(latest) {
            Ok(gone) => gone,
            Err(error) => {
                tracing::error!(%error, "removed downloads could not be read");
                return;
            }
        };
        for (download, with_files) in gone {
            let _alone = self.removing.lock().unwrap_or_else(PoisonError::into_inner);
            if self.wish_of(download.id).is_some() || !self.store().is_hidden(download.id).unwrap_or(false) {
                continue;
            }
            if let Err(error) = self.forget(&download, with_files) {
                tracing::error!(%error, id = %download.id, "a removed download could not be deleted");
            }
        }
    }

    fn forget(&self, download: &Download, with_files: bool) -> AppResult<()> {
        let folder = Path::new(&download.directory);
        if download.kind == DownloadKind::Torrent {
            self.forget_torrent(download, folder, with_files)?;
        } else if download.status == Status::Completed {
            if with_files {
                self.throw_away(&download.name, &folder.join(&download.name));
            }
        } else {
            delete(&part_path(folder, &download.name, &download.id.to_string()));
        }
        self.store().remove(download.id)?;
        Ok(())
    }

    fn forget_torrent(&self, download: &Download, folder: &Path, with_files: bool) -> AppResult<()> {
        let record = self.store().torrent(download.id)?;
        let paths: Vec<PathBuf> = record.files.iter().filter_map(|file| inside(folder, &file.path)).collect();
        if record.finished {
            if with_files {
                let root = folder.join(&download.name);
                if root.is_dir() && holds_only(&root, &paths) {
                    self.throw_away(&download.name, &root);
                } else {
                    for path in &paths {
                        self.throw_away(&download.name, path);
                    }
                }
            }
            return Ok(());
        }
        if record.found_files || !self.store().is_placed(download.id)? {
            return Ok(());
        }
        for path in &paths {
            let mut unfinished = path.clone().into_os_string();
            unfinished.push(".unfinished");
            delete(path);
            delete(Path::new(&unfinished));
        }
        for path in &paths {
            if let Some(parent) = path.parent() {
                remove_empty(parent, folder);
            }
        }
        delete(&folder.join(format!(".{}.parts", record.hash)));
        Ok(())
    }

    fn throw_away(&self, name: &str, path: &Path) {
        if fs::symlink_metadata(path).is_err() {
            return;
        }
        if let Err(error) = (self.trash)(path) {
            tracing::warn!(%error, path = %path.display(), "a file could not be moved to the trash");
            self.emit(AppEvent::Notice {
                title: format!("{name} is still in its folder"),
                detail: format!("It could not be moved to the trash: {error}"),
            });
        }
    }
}
