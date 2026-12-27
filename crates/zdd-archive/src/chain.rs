use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::PathBuf;

const END: &[u8] = b"PK\x05\x06";
const END_LENGTH: usize = 22;
const LONGEST_TAIL: u64 = 65_535 + 22 + 20 + 56;
const LOCATOR: &[u8] = b"PK\x06\x07";
const WIDE_END: &[u8] = b"PK\x06\x06";
const ENTRY: &[u8] = b"PK\x01\x02";
const ENTRY_LENGTH: usize = 46;
const LARGEST_LIST: u64 = 256 * 1024 * 1024;

enum Link {
    File(File),
    Memory(Cursor<Vec<u8>>),
}

pub(crate) struct Chain {
    links: Vec<(u64, u64, Link)>,
    length: u64,
    at: u64,
    current: Option<usize>,
}

impl Chain {
    pub(crate) fn open(parts: &[PathBuf]) -> io::Result<Self> {
        let mut chain = Self { links: Vec::new(), length: 0, at: 0, current: None };
        for part in parts {
            let file = File::open(part)?;
            let length = file.metadata()?.len();
            chain.push(length, Link::File(file));
        }
        Ok(chain)
    }

    pub(crate) fn length(&self) -> u64 {
        self.length
    }

    fn push(&mut self, length: u64, link: Link) {
        self.links.push((self.length, length, link));
        self.length += length;
    }

    pub(crate) fn split_zip(parts: &[PathBuf]) -> io::Result<Self> {
        let mut chain = Self::open(parts)?;
        let list = chain.joined_list()?;
        chain.push(list.len() as u64, Link::Memory(Cursor::new(list)));
        chain.seek(SeekFrom::Start(0))?;
        Ok(chain)
    }

    fn exactly(&mut self, at: u64, length: u64) -> io::Result<Vec<u8>> {
        if length > LARGEST_LIST || at.checked_add(length).is_none_or(|end| end > self.length) {
            return Err(broken("its table of contents lies outside the file"));
        }
        let mut data = vec![0; usize::try_from(length).map_err(|_| broken("it is too large for this system"))?];
        self.seek(SeekFrom::Start(at))?;
        self.read_exact(&mut data)?;
        Ok(data)
    }

    fn joined_list(&mut self) -> io::Result<Vec<u8>> {
        let starts: Vec<u64> = self.links.iter().map(|(start, ..)| *start).collect();
        let absolute = |disk: u64, offset: u64| {
            let start = usize::try_from(disk).ok().and_then(|disk| starts.get(disk)).copied();
            start
                .and_then(|start| start.checked_add(offset))
                .ok_or_else(|| broken("it points to a part that is not there"))
        };
        let tail_at = self.length.saturating_sub(LONGEST_TAIL);
        let tail = self.exactly(tail_at, self.length - tail_at)?;
        let end = (0..=tail.len().saturating_sub(END_LENGTH))
            .rev()
            .find(|at| {
                tail[*at..].starts_with(END) && at + END_LENGTH + usize::from(short(&tail, at + 20)) == tail.len()
            })
            .ok_or_else(|| broken("the end of the archive is missing"))?;
        let mut count = u64::from(short(&tail, end + 10));
        let mut size = u64::from(word(&tail, end + 12));
        let mut offset = u64::from(word(&tail, end + 16));
        let mut disk = u64::from(short(&tail, end + 6));
        if let Some(locator) = end.checked_sub(20).filter(|at| tail[*at..].starts_with(LOCATOR)) {
            let wide = self.exactly(absolute(u64::from(word(&tail, locator + 4)), long(&tail, locator + 8))?, 56)?;
            if !wide.starts_with(WIDE_END) {
                return Err(broken("its table of contents is damaged"));
            }
            disk = u64::from(word(&wide, 20));
            (count, size, offset) = (long(&wide, 32), long(&wide, 40), long(&wide, 48));
        }
        let list = self.exactly(absolute(disk, offset)?, size)?;
        let mut joined = Vec::with_capacity(list.len() + 128);
        let mut at = 0;
        for _ in 0..count {
            let entry = list.get(at..).filter(|rest| rest.len() >= ENTRY_LENGTH && rest.starts_with(ENTRY));
            let entry = entry.ok_or_else(|| broken("its table of contents is damaged"))?;
            let [name, extra, comment] = [28, 30, 32].map(|at| usize::from(short(entry, at)));
            let whole = ENTRY_LENGTH + name + extra + comment;
            let entry = entry.get(..whole).ok_or_else(|| broken("its table of contents is damaged"))?;
            append(&mut joined, entry, name, extra, &absolute)?;
            at += whole;
        }
        let (list_at, list_size) = (self.length, joined.len() as u64);
        finish(&mut joined, count, list_at, list_size);
        Ok(joined)
    }
}

fn append(
    out: &mut Vec<u8>,
    entry: &[u8],
    name: usize,
    extra: usize,
    absolute: &impl Fn(u64, u64) -> io::Result<u64>,
) -> io::Result<()> {
    let mut packed = u64::from(word(entry, 20));
    let mut full = u64::from(word(entry, 24));
    let mut disk = u64::from(short(entry, 34));
    let mut offset = u64::from(word(entry, 42));
    let mut kept = Vec::with_capacity(extra + 28);
    let mut rest = &entry[ENTRY_LENGTH + name..ENTRY_LENGTH + name + extra];
    while rest.len() >= 4 {
        let (id, length) = (short(rest, 0), usize::from(short(rest, 2)));
        let Some(field) = rest.get(4..4 + length) else { break };
        if id == 1 {
            let mut wide = field;
            let mut next = |value: &mut u64, limit: u64| {
                if *value == limit && wide.len() >= 8 {
                    *value = long(wide, 0);
                    wide = &wide[8..];
                }
            };
            next(&mut full, 0xffff_ffff);
            next(&mut packed, 0xffff_ffff);
            next(&mut offset, 0xffff_ffff);
            if disk == 0xffff && wide.len() >= 4 {
                disk = u64::from(word(wide, 0));
            }
        } else {
            kept.extend(&rest[..4 + length]);
        }
        rest = &rest[4 + length..];
    }
    let place = absolute(disk, offset)?;
    kept.extend(1u16.to_le_bytes());
    kept.extend(24u16.to_le_bytes());
    for value in [full, packed, place] {
        kept.extend(value.to_le_bytes());
    }
    let extra = u16::try_from(kept.len()).map_err(|_| broken("its table of contents is damaged"))?;
    let begin = out.len();
    out.extend(&entry[..ENTRY_LENGTH + name]);
    out.extend(&kept);
    out.extend(&entry[entry.len() - usize::from(short(entry, 32))..]);
    let mut put = |at: usize, bytes: &[u8]| out[begin + at..begin + at + bytes.len()].copy_from_slice(bytes);
    put(20, &[0xff; 8]);
    put(30, &extra.to_le_bytes());
    put(34, &[0; 2]);
    put(42, &[0xff; 4]);
    Ok(())
}

fn finish(out: &mut Vec<u8>, count: u64, list_at: u64, list_size: u64) {
    out.extend(WIDE_END);
    out.extend(44u64.to_le_bytes());
    out.extend([45, 0, 45, 0]);
    out.extend([0; 8]);
    for value in [count, count, list_size, list_at] {
        out.extend(value.to_le_bytes());
    }
    out.extend(LOCATOR);
    out.extend([0; 4]);
    out.extend((list_at + list_size).to_le_bytes());
    out.extend(1u32.to_le_bytes());
    out.extend(END);
    out.extend([0; 4]);
    out.extend([0xff; 12]);
    out.extend([0; 2]);
}

fn broken(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

fn array<const N: usize>(data: &[u8], at: usize) -> [u8; N] {
    let mut bytes = [0; N];
    if let Some(found) = data.get(at..at + N) {
        bytes.copy_from_slice(found);
    }
    bytes
}

fn short(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(array(data, at))
}

fn word(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(array(data, at))
}

fn long(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(array(data, at))
}

impl Read for Chain {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() || self.at >= self.length {
            return Ok(0);
        }
        let index = self.links.partition_point(|(start, length, _)| start + length <= self.at);
        let Some((start, length, link)) = self.links.get_mut(index) else {
            return Ok(0);
        };
        let inside = self.at - *start;
        if self.current != Some(index) {
            match link {
                Link::File(file) => file.seek(SeekFrom::Start(inside))?,
                Link::Memory(memory) => memory.seek(SeekFrom::Start(inside))?,
            };
            self.current = Some(index);
        }
        let most = usize::try_from(*length - inside).unwrap_or(usize::MAX).min(buffer.len());
        let read = match link {
            Link::File(file) => file.read(&mut buffer[..most])?,
            Link::Memory(memory) => memory.read(&mut buffer[..most])?,
        };
        if read == 0 {
            return Err(broken("one part became shorter while it was read"));
        }
        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for Chain {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.length.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        let target = target.ok_or_else(|| broken("it points outside the file"))?;
        if target != self.at {
            self.at = target;
            self.current = None;
        }
        Ok(target)
    }
}
