use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use tokio::sync::mpsc;
use zdd_core::file_name::first_free;
use zdd_core::{ByteRange, RangeSet};

use crate::error::{DiskError, TransferError};
use crate::transfer::Ledger;

const SAVE_EVERY: Duration = Duration::from_secs(1);
const SAVE_AFTER: u64 = 64 * 1024 * 1024;

pub(crate) struct Chunk {
    pub(crate) offset: u64,
    pub(crate) data: Bytes,
}

pub(crate) fn open_part(path: &Path, total: Option<u64>, resume: bool) -> Result<File, DiskError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(DiskError)?;
    }
    let file =
        OpenOptions::new().read(true).write(true).create(true).truncate(!resume).open(path).map_err(DiskError)?;
    if let (Some(total), false) = (total, resume) {
        reserve(&file, total)?;
        file.set_len(total).map_err(DiskError)?;
    }
    Ok(file)
}

pub(crate) fn can_resume(path: &Path, total: Option<u64>) -> bool {
    match (fs::metadata(path), total) {
        (Ok(found), Some(total)) => found.is_file() && found.len() == total,
        _ => false,
    }
}

#[cfg(not(windows))]
fn reserve(file: &File, total: u64) -> Result<(), DiskError> {
    match fs4::FileExt::allocate(file, total) {
        Err(error) if matches!(error.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) => {
            Err(DiskError(error))
        }
        _ => Ok(()),
    }
}

#[cfg(windows)]
fn reserve(file: &File, _total: u64) -> Result<(), DiskError> {
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;

    let mut returned = 0;
    let made_sparse = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if made_sparse == 0 {
        tracing::debug!("this disk has no sparse files, starting may take longer");
    }
    Ok(())
}

#[cfg(unix)]
fn write_at(file: &File, data: &[u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, data, offset)
}

#[cfg(windows)]
fn write_at(file: &File, mut data: &[u8], mut offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !data.is_empty() {
        match file.seek_write(data, offset) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => {
                data = &data[written..];
                offset += written as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(crate) fn write_all(
    file: &File,
    mut ranges: RangeSet,
    mut chunks: mpsc::Receiver<Chunk>,
    ledger: &Arc<dyn Ledger>,
) -> Result<RangeSet, TransferError> {
    let mut unsaved = 0;
    let mut saved_at = Instant::now();
    while let Some(chunk) = chunks.blocking_recv() {
        let size = chunk.data.len() as u64;
        write_at(file, &chunk.data, chunk.offset).map_err(DiskError)?;
        ranges.extend(chunk.offset, size);
        unsaved += size;
        if unsaved >= SAVE_AFTER || saved_at.elapsed() >= SAVE_EVERY {
            save(file, &ranges, ledger)?;
            unsaved = 0;
            saved_at = Instant::now();
        }
    }
    save(file, &ranges, ledger)?;
    Ok(ranges)
}

fn save(file: &File, ranges: &RangeSet, ledger: &Arc<dyn Ledger>) -> Result<(), TransferError> {
    file.sync_data().map_err(DiskError)?;
    ledger.ranges(ranges).map_err(TransferError::Ledger)
}

trait Extend {
    fn extend(&mut self, offset: u64, size: u64);
}

impl Extend for RangeSet {
    fn extend(&mut self, offset: u64, size: u64) {
        if let Some(range) = ByteRange::new(offset, offset + size) {
            self.insert(range);
        }
    }
}

pub fn publish(part: &Path, directory: &Path, name: &str) -> Result<PathBuf, DiskError> {
    loop {
        let free = first_free(name, |candidate| fs::symlink_metadata(directory.join(candidate)).is_ok());
        let target = directory.join(free);
        match place(part, &target) {
            Ok(()) => {
                mark_as_downloaded(&target);
                #[cfg(unix)]
                if let Ok(folder) = File::open(directory) {
                    let _ = folder.sync_all();
                }
                return Ok(target);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(DiskError(error)),
        }
    }
}

#[cfg(not(windows))]
fn mark_as_downloaded(_target: &Path) {}

#[cfg(windows)]
fn mark_as_downloaded(target: &Path) {
    let mut stream = target.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    if let Err(error) = fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        tracing::debug!(%error, "this disk cannot mark files as downloaded");
    }
}

fn place(part: &Path, target: &Path) -> io::Result<()> {
    match fs::hard_link(part, target) {
        Ok(()) => fs::remove_file(part),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(error),
        Err(_) => {
            OpenOptions::new().write(true).create_new(true).open(target)?;
            fs::rename(part, target)
        }
    }
}
