use std::cell::Cell;
use std::io::{self, BufRead, BufReader, Read};
use std::rc::Rc;

use bzip2::read::MultiBzDecoder;
use flate2::read::MultiGzDecoder;
use lzma_rust2::{LzipReader, LzmaReader, XzReader};

use super::{Counted, Job, MEMORY, damaged, source, tarball};
use crate::kind::{Pack, is_tar, unpacked_name};
use crate::stage::{Meta, Stage};
use crate::{Outcome, disk};

const PEEK: usize = 64 * 1024;
const LARGEST_WINDOW: u32 = 30;

pub(super) fn unpack(pack: Pack, job: &Job, stage: &mut Stage) -> Outcome<()> {
    let read = Rc::new(Cell::new(0));
    let input = BufReader::with_capacity(PEEK, Counted { inner: source(job)?, read: Rc::clone(&read) });
    let limit = u32::try_from(MEMORY / 1024).unwrap_or(u32::MAX);
    let decoder: Box<dyn Read> = match pack {
        Pack::Gzip => Box::new(MultiGzDecoder::new(input)),
        Pack::Bzip2 => Box::new(MultiBzDecoder::new(input)),
        Pack::Xz => Box::new(XzReader::new_mem_limit(input, true, limit)),
        Pack::Lzip => Box::new(LzipReader::new(input)),
        Pack::Lzma => Box::new(LzmaReader::new_mem_limit(input, limit, None).map_err(damaged)?),
        Pack::Zstd => {
            let mut decoder = zstd::Decoder::with_buffer(input).map_err(|error| disk(&error))?;
            decoder.window_log_max(LARGEST_WINDOW).map_err(|error| disk(&error))?;
            Box::new(decoder)
        }
    };
    let mut content = BufReader::with_capacity(PEEK, Filled(decoder));
    let head = content.fill_buf().map_err(damaged)?;
    let is_tar = is_tar(head);
    stage.follow_input(read);
    if is_tar {
        return tarball::unpack(content, stage);
    }
    let name = unpacked_name(&job.name);
    stage.copy(&name, false, Meta::default(), &mut content, &|error| damaged(error))
}

struct Filled(Box<dyn Read>);

impl Read for Filled {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut filled = 0;
        while filled < buffer.len() {
            match self.0.read(&mut buffer[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(filled)
    }
}
