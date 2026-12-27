use std::io::Read;

use crate::set::SetKey;

const ENDINGS: [&str; 16] =
    ["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "lzma", "lz", "tgz", "tbz", "tbz2", "txz", "tzst", "tlz"];
const TAR_BLOCK: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pack {
    Gzip,
    Bzip2,
    Xz,
    Lzma,
    Lzip,
    Zstd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Zip,
    Rar,
    SevenZip,
    Tar,
    Packed(Pack),
}

pub(crate) fn ending(name: &str) -> String {
    name.rsplit_once('.').map(|(_, ending)| ending.to_ascii_lowercase()).unwrap_or_default()
}

pub(crate) fn has_archive_ending(name: &str) -> bool {
    name.rfind('.').is_some_and(|dot| dot > 0) && ENDINGS.contains(&ending(name).as_str())
}

pub fn looks_like_archive(name: &str) -> bool {
    has_archive_ending(name) || SetKey::of(name).is_some()
}

pub(crate) fn detect(head: &[u8], name: &str) -> Option<Kind> {
    let begins = |magic: &[u8]| head.starts_with(magic);
    if begins(b"PK\x03\x04") || begins(b"PK\x05\x06") || begins(b"PK\x07\x08") || begins(b"PK00PK\x03\x04") {
        return Some(Kind::Zip);
    }
    if begins(b"Rar!\x1a\x07") || begins(b"RE~^") {
        return Some(Kind::Rar);
    }
    if begins(b"7z\xbc\xaf\x27\x1c") {
        return Some(Kind::SevenZip);
    }
    if is_tar(head) {
        return Some(Kind::Tar);
    }
    let pack = if begins(b"\x1f\x8b") {
        Pack::Gzip
    } else if begins(b"BZh") {
        Pack::Bzip2
    } else if begins(b"\xfd7zXZ\0") {
        Pack::Xz
    } else if begins(b"\x28\xb5\x2f\xfd") {
        Pack::Zstd
    } else if begins(b"LZIP") {
        Pack::Lzip
    } else if matches!(ending(name).as_str(), "lzma" | "tlz") {
        Pack::Lzma
    } else {
        return None;
    };
    Some(Kind::Packed(pack))
}

pub(crate) fn is_tar(block: &[u8]) -> bool {
    let Some(block) = block.get(..TAR_BLOCK) else {
        return false;
    };
    let stored = std::str::from_utf8(&block[148..156])
        .ok()
        .and_then(|text| u32::from_str_radix(text.trim_matches([' ', '\0']), 8).ok());
    let sum: u32 =
        block.iter().enumerate().map(|(at, byte)| if (148..156).contains(&at) { 32 } else { u32::from(*byte) }).sum();
    block[0] != 0 && stored == Some(sum)
}

pub(crate) fn read_head(reader: &mut impl Read) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::with_capacity(TAR_BLOCK);
    reader.take(TAR_BLOCK as u64).read_to_end(&mut head)?;
    Ok(head)
}

pub(crate) fn unpacked_name(name: &str) -> String {
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    match ending.to_ascii_lowercase().as_str() {
        "tgz" | "tbz" | "tbz2" | "txz" | "tzst" | "tlz" => format!("{stem}.tar"),
        other if ENDINGS.contains(&other) && !stem.is_empty() => stem.to_owned(),
        _ => format!("{name}.unpacked"),
    }
}
