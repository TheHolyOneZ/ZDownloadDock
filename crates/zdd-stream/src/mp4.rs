use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::{StreamError, StreamResult};

const LARGEST_HEAD: u64 = 16 * 1024 * 1024;
const BUFFER: usize = 1024 * 1024;
const CLOCK: u64 = 90_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Mp4,
    Ts,
    Aac,
    Unknown,
}

impl Shape {
    pub fn ending(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Ts => "ts",
            Self::Aac => "aac",
            Self::Unknown => "bin",
        }
    }
}

pub fn shape_of(path: &Path) -> StreamResult<Shape> {
    let mut start = [0u8; 12];
    let mut file = File::open(path)?;
    let mut read = 0;
    while read < start.len() {
        match file.read(&mut start[read..])? {
            0 => break,
            count => read += count,
        }
    }
    Ok(match &start {
        [_, _, _, _, kind @ .., _, _, _, _]
            if [b"ftyp", b"styp", b"moov", b"moof", b"sidx", b"free"].contains(&kind) =>
        {
            Shape::Mp4
        }
        [0x47, ..] => Shape::Ts,
        [b'I', b'D', b'3', ..] => Shape::Aac,
        [0xff, second, ..] if second & 0xf6 == 0xf0 => Shape::Aac,
        _ => Shape::Unknown,
    })
}

struct Piece {
    kind: [u8; 4],
    start: u64,
    size: u64,
}

fn next_piece(file: &mut (impl Read + Seek), at: u64, end: u64) -> StreamResult<Option<Piece>> {
    if at + 8 > end {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(at))?;
    let mut head = [0u8; 8];
    file.read_exact(&mut head)?;
    let short = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
    let kind = [head[4], head[5], head[6], head[7]];
    let (head, size) = match short {
        0 => (8, end - at),
        1 => {
            let mut long = [0u8; 8];
            file.read_exact(&mut long)?;
            (16, u64::from_be_bytes(long))
        }
        size => (8, size),
    };
    if size < head || at.checked_add(size).is_none_or(|next| next > end) {
        return Err(StreamError::Unmergeable);
    }
    Ok(Some(Piece { kind, start: at, size }))
}

fn load(file: &mut (impl Read + Seek), piece: &Piece) -> StreamResult<Vec<u8>> {
    if piece.size > LARGEST_HEAD {
        return Err(StreamError::Unmergeable);
    }
    file.seek(SeekFrom::Start(piece.start))?;
    let mut data = vec![0; piece.size as usize];
    file.read_exact(&mut data)?;
    Ok(data)
}

fn copy(file: &mut (impl Read + Seek), piece: &Piece, out: &mut impl Write) -> StreamResult<()> {
    file.seek(SeekFrom::Start(piece.start))?;
    let copied = std::io::copy(&mut file.by_ref().take(piece.size), out)?;
    if copied == piece.size { Ok(()) } else { Err(StreamError::Unmergeable) }
}

fn children(data: &[u8]) -> StreamResult<Vec<([u8; 4], &[u8])>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let size = u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
        if size < 8 || at + size > data.len() {
            return Err(StreamError::Unmergeable);
        }
        found.push(([data[at + 4], data[at + 5], data[at + 6], data[at + 7]], &data[at..at + size]));
        at += size;
    }
    Ok(found)
}

fn boxed(kind: &[u8; 4], parts: &[&[u8]]) -> StreamResult<Vec<u8>> {
    let size = 8 + parts.iter().map(|part| part.len()).sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend(u32::try_from(size).map_err(|_| StreamError::Unmergeable)?.to_be_bytes());
    out.extend(kind);
    parts.iter().for_each(|part| out.extend_from_slice(part));
    Ok(out)
}

fn put(data: &mut [u8], at: usize, value: u32) -> StreamResult<()> {
    data.get_mut(at..at + 4).ok_or(StreamError::Unmergeable)?.copy_from_slice(&value.to_be_bytes());
    Ok(())
}

fn get(data: &[u8], at: usize) -> StreamResult<u32> {
    let bytes = data.get(at..at + 4).ok_or(StreamError::Unmergeable)?;
    Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn find<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> StreamResult<Option<&'a [u8]>> {
    let mut data = data;
    for kind in path {
        let inside = data.get(8..).ok_or(StreamError::Unmergeable)?;
        let Some((_, next)) = children(inside)?.into_iter().find(|(known, _)| known == *kind) else { return Ok(None) };
        data = next;
    }
    Ok(Some(data))
}

fn clock_of(movie: &[u8]) -> StreamResult<u64> {
    let head = find(movie, &[b"mvhd"])?.ok_or(StreamError::Unmergeable)?;
    Ok(u64::from(get(head, if head.get(8) == Some(&1) { 28 } else { 20 })?.max(1)))
}

fn rescale(data: &mut [u8], at: usize, long: bool, (from, to): (u64, u64)) -> StreamResult<()> {
    let convert = |value: u64| {
        let exact = (u128::from(value) * u128::from(to) + u128::from(from) / 2) / u128::from(from);
        u64::try_from(exact).unwrap_or(u64::MAX)
    };
    if long {
        let value = u64::from(get(data, at)?) << 32 | u64::from(get(data, at + 4)?);
        if value != u64::MAX {
            let value = convert(value);
            put(data, at, (value >> 32) as u32)?;
            put(data, at + 4, value as u32)?;
        }
    } else {
        let value = get(data, at)?;
        if value != u32::MAX {
            put(data, at, u32::try_from(convert(value.into())).unwrap_or(u32::MAX))?;
        }
    }
    Ok(())
}

fn with_clock(edits: &[u8], clock: (u64, u64)) -> StreamResult<Vec<u8>> {
    let mut data = edits.to_vec();
    if data.get(12..16) != Some(b"elst".as_slice()) {
        return Ok(data);
    }
    let long = data.get(16) == Some(&1);
    let count = get(&data, 20)? as usize;
    let step = if long { 20 } else { 12 };
    for number in 0..count.min(data.len() / step) {
        rescale(&mut data, 24 + number * step, long, clock)?;
    }
    Ok(data)
}

fn renumbered(trak: &[u8], id: u32, clock: (u64, u64)) -> StreamResult<Vec<u8>> {
    let mut parts = Vec::new();
    for (kind, data) in children(trak.get(8..).ok_or(StreamError::Unmergeable)?)? {
        let mut data = data.to_vec();
        if &kind == b"tkhd" {
            let long = data.get(8) == Some(&1);
            put(&mut data, if long { 28 } else { 20 }, id)?;
            rescale(&mut data, if long { 36 } else { 28 }, long, clock)?;
        } else if &kind == b"edts" {
            data = with_clock(&data, clock)?;
        }
        parts.push(data);
    }
    boxed(b"trak", &parts.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

struct Input {
    file: BufReader<File>,
    end: u64,
    at: u64,
    kind_of_file: Vec<u8>,
    movie: Vec<u8>,
    scale: f64,
    waiting: Option<(f64, Vec<u8>)>,
}

impl Input {
    fn open(path: &Path) -> StreamResult<Self> {
        let file = File::open(path)?;
        let end = file.metadata()?.len();
        let mut input = Self {
            file: BufReader::with_capacity(BUFFER, file),
            end,
            at: 0,
            kind_of_file: Vec::new(),
            movie: Vec::new(),
            scale: 1.0,
            waiting: None,
        };
        while let Some(piece) = next_piece(&mut input.file, input.at, end)? {
            input.at = piece.start + piece.size;
            match &piece.kind {
                b"ftyp" => input.kind_of_file = load(&mut input.file, &piece)?,
                b"moov" => {
                    input.movie = load(&mut input.file, &piece)?;
                    break;
                }
                _ => {}
            }
        }
        let is_split = find(&input.movie, &[b"mvex"])?.is_some();
        let count =
            children(input.movie.get(8..).unwrap_or_default())?.iter().filter(|(kind, _)| kind == b"trak").count();
        let time = find(&input.movie, &[b"trak", b"mdia", b"mdhd"])?.ok_or(StreamError::Unmergeable)?;
        let at = if time.get(8) == Some(&1) { 28 } else { 20 };
        input.scale = f64::from(get(time, at)?.max(1));
        if input.kind_of_file.is_empty() || !is_split || count != 1 {
            return Err(StreamError::Unmergeable);
        }
        input.advance()?;
        Ok(input)
    }

    fn advance(&mut self) -> StreamResult<()> {
        self.waiting = None;
        while let Some(piece) = next_piece(&mut self.file, self.at, self.end)? {
            self.at = piece.start + piece.size;
            if &piece.kind == b"moof" {
                let data = load(&mut self.file, &piece)?;
                let time = find(&data, &[b"traf", b"tfdt"])?.ok_or(StreamError::Unmergeable)?;
                let ticks = if time.get(8) == Some(&1) {
                    f64::from(get(time, 12)?) * 4_294_967_296.0 + f64::from(get(time, 16)?)
                } else {
                    f64::from(get(time, 12)?)
                };
                self.waiting = Some((ticks / self.scale, data));
                return Ok(());
            }
        }
        Ok(())
    }

    fn write(&mut self, out: &mut impl Write, id: u32, number: u32) -> StreamResult<()> {
        let Some((_, mut data)) = self.waiting.take() else { return Ok(()) };
        let mut at = 8;
        while at + 8 <= data.len() {
            let size = get(&data, at)? as usize;
            if size < 8 || at + size > data.len() {
                return Err(StreamError::Unmergeable);
            }
            match &data[at + 4..at + 8] {
                b"mfhd" => put(&mut data, at + 12, number)?,
                b"traf" => {
                    let mut inner = at + 8;
                    while inner + 8 <= at + size {
                        let step = get(&data, inner)? as usize;
                        if step < 8 || inner + step > at + size {
                            return Err(StreamError::Unmergeable);
                        }
                        if &data[inner + 4..inner + 8] == b"tfhd" {
                            if get(&data, inner + 8)? & 1 != 0 {
                                return Err(StreamError::Unmergeable);
                            }
                            put(&mut data, inner + 12, id)?;
                        }
                        inner += step;
                    }
                }
                _ => {}
            }
            at += size;
        }
        out.write_all(&data)?;
        let mut has_data = false;
        while let Some(piece) = next_piece(&mut self.file, self.at, self.end)? {
            if &piece.kind == b"moof" {
                break;
            }
            self.at = piece.start + piece.size;
            if &piece.kind == b"mdat" || !has_data {
                has_data |= &piece.kind == b"mdat";
                copy(&mut self.file, &piece, out)?;
            }
        }
        self.advance()
    }
}

pub fn merge(tracks: &[&Path], target: &Path) -> StreamResult<()> {
    let mut inputs = tracks.iter().map(|path| Input::open(path)).collect::<StreamResult<Vec<_>>>()?;
    let first = inputs.first().ok_or(StreamError::Unmergeable)?;
    let mut parts = vec![find(&first.movie, &[b"mvhd"])?.ok_or(StreamError::Unmergeable)?.to_vec()];
    let next = u32::try_from(inputs.len()).map_err(|_| StreamError::Unmergeable)? + 1;
    let last = parts[0].len().checked_sub(4).ok_or(StreamError::Unmergeable)?;
    put(&mut parts[0], last, next)?;
    let long = parts[0].get(8) == Some(&1);
    let own_clock = clock_of(&first.movie)?;
    put(&mut parts[0], if long { 28 } else { 20 }, CLOCK as u32)?;
    rescale(&mut parts[0], if long { 32 } else { 24 }, long, (own_clock, CLOCK))?;
    let mut extends = Vec::new();
    for (input, id) in inputs.iter().zip(1u32..) {
        let trak = find(&input.movie, &[b"trak"])?.ok_or(StreamError::Unmergeable)?;
        parts.push(renumbered(trak, id, (clock_of(&input.movie)?, CLOCK))?);
        let mut trex = find(&input.movie, &[b"mvex", b"trex"])?.ok_or(StreamError::Unmergeable)?.to_vec();
        put(&mut trex, 12, id)?;
        extends.push(trex);
    }
    parts.push(boxed(b"mvex", &extends.iter().map(Vec::as_slice).collect::<Vec<_>>())?);
    let movie = boxed(b"moov", &parts.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
    let mut out = BufWriter::with_capacity(BUFFER, File::create(target)?);
    out.write_all(&inputs[0].kind_of_file)?;
    out.write_all(&movie)?;
    let mut number = 1u32;
    loop {
        let times = inputs.iter().enumerate().filter_map(|(at, input)| Some((input.waiting.as_ref()?.0, at)));
        let Some((_, at)) = times.min_by(|a, b| a.0.total_cmp(&b.0)) else { break };
        inputs[at].write(&mut out, at as u32 + 1, number)?;
        number = number.wrapping_add(1);
    }
    out.flush()?;
    out.get_ref().sync_all()?;
    Ok(())
}

pub fn join(parts: &[&Path], target: &Path) -> StreamResult<()> {
    let mut out = BufWriter::with_capacity(BUFFER, File::create(target)?);
    for part in parts {
        std::io::copy(&mut File::open(part)?, &mut out)?;
    }
    out.flush()?;
    out.get_ref().sync_all()?;
    Ok(())
}
