use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use sha2::Digest;
use tokio_util::sync::CancellationToken;
use zdd_core::{Checksum, ChecksumKind};

const BLOCK: usize = 1024 * 1024;

pub(crate) fn of(file: &File, kind: ChecksumKind, stop: &CancellationToken) -> io::Result<Option<String>> {
    match kind {
        ChecksumKind::Md5 => read::<md5::Md5>(file, stop),
        ChecksumKind::Sha1 => read::<sha1::Sha1>(file, stop),
        ChecksumKind::Sha256 => read::<sha2::Sha256>(file, stop),
        ChecksumKind::Sha512 => read::<sha2::Sha512>(file, stop),
    }
}

fn read<D: Digest>(mut file: &File, stop: &CancellationToken) -> io::Result<Option<String>> {
    file.seek(SeekFrom::Start(0))?;
    let mut digest = D::new();
    let mut block = vec![0; BLOCK];
    loop {
        if stop.is_cancelled() {
            return Ok(None);
        }
        match file.read(&mut block)? {
            0 => break,
            size => digest.update(&block[..size]),
        }
    }
    Ok(Some(digest.finalize().iter().map(|byte| format!("{byte:02x}")).collect()))
}

pub(crate) fn fits(wanted: &Checksum, found: &str) -> bool {
    wanted.hex.eq_ignore_ascii_case(found)
}
