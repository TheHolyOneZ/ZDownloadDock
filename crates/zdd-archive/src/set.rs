use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::kind::has_archive_ending;

const MOST_PARTS: u32 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Family {
    Part,
    OldRar,
    SplitZip,
    Split,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SetKey {
    base: String,
    family: Family,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    key: SetKey,
    title: String,
    index: u32,
    width: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartSet {
    pub title: String,
    pub parts: Vec<PathBuf>,
    pub missing: Option<String>,
}

impl SetKey {
    pub fn of(name: &str) -> Option<Self> {
        place(name).map(|place| place.key)
    }
}

fn number(text: &str) -> Option<u32> {
    let digits = !text.is_empty() && text.len() <= 5 && text.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| text.parse().ok()).flatten().filter(|number| *number <= MOST_PARTS)
}

fn place(name: &str) -> Option<Place> {
    let (stem, ending) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty())?;
    let ending = ending.to_ascii_lowercase();
    let make = |family, title: &str, index, width| {
        let key = SetKey { base: title.to_lowercase(), family };
        Some(Place { key, title: title.to_owned(), index, width })
    };
    if ending == "rar" {
        if let Some((title, part)) = stem.rsplit_once('.').filter(|(title, _)| !title.is_empty())
            && part.len() > 4
            && part.is_char_boundary(4)
            && part[..4].eq_ignore_ascii_case("part")
            && let Some(number) = number(&part[4..]).filter(|number| *number > 0)
        {
            return make(Family::Part, title, number - 1, part.len() - 4);
        }
        return make(Family::OldRar, stem, 0, 2);
    }
    if ending == "zip" {
        return make(Family::SplitZip, stem, u32::MAX, 2);
    }
    let mut letters = ending.chars();
    let (first, rest) = (letters.next()?, letters.as_str());
    if rest.len() == 2
        && let Some(number) = number(rest)
    {
        match first {
            'z' if number > 0 => return make(Family::SplitZip, stem, number - 1, 2),
            'r'..='y' => return make(Family::OldRar, stem, (first as u32 - 'r' as u32) * 100 + number + 1, 2),
            _ => {}
        }
    }
    if ending.len() >= 3 && has_archive_ending(stem) {
        return number(&ending).and_then(|number| make(Family::Split, stem, number, ending.len()));
    }
    None
}

fn name_of(place: &Place, index: u32) -> String {
    let Place { key, title, width, .. } = place;
    match key.family {
        Family::Part => format!("{title}.part{:0width$}.rar", index + 1),
        Family::OldRar if index == 0 => format!("{title}.rar"),
        Family::OldRar => {
            let letter = char::from_u32('r' as u32 + (index - 1) / 100).unwrap_or('z');
            format!("{title}.{letter}{:02}", (index - 1) % 100)
        }
        Family::SplitZip if index == u32::MAX => format!("{title}.zip"),
        Family::SplitZip => format!("{title}.z{:02}", index + 1),
        Family::Split => format!("{title}.{index:0width$}"),
    }
}

impl PartSet {
    pub fn find(path: &Path) -> io::Result<Self> {
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let alone = || Self { title: title_of(&name), parts: vec![path.to_owned()], missing: None };
        let Some(mine) = place(&name) else {
            return Ok(alone());
        };
        let folder = path.parent().unwrap_or(Path::new("."));
        let mut found: Vec<(u32, PathBuf)> = fs::read_dir(folder)?
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| {
                let other = place(&entry.file_name().to_string_lossy())?;
                (other.key == mine.key).then(|| (other.index, entry.path()))
            })
            .collect();
        found.sort();
        found.dedup_by_key(|(index, _)| *index);
        if found.is_empty() || (found.len() == 1 && mine.index == u32::MAX) {
            return Ok(alone());
        }
        let begin = u32::from(mine.key.family == Family::Split && !found.iter().any(|(index, _)| *index == 0));
        let mut wanted = begin;
        let mut missing = None;
        for (index, _) in &found {
            if *index != wanted && *index != u32::MAX {
                missing = Some(name_of(&mine, wanted));
                break;
            }
            wanted = wanted.saturating_add(1);
        }
        if mine.key.family == Family::SplitZip && found.last().is_none_or(|(index, _)| *index != u32::MAX) {
            missing = missing.or_else(|| Some(name_of(&mine, u32::MAX)));
        }
        let title = if mine.key.family == Family::Split { title_of(&mine.title) } else { mine.title };
        Ok(Self { title, parts: found.into_iter().map(|(_, path)| path).collect(), missing })
    }

    pub fn next_after(path: &Path, parts: usize) -> Option<String> {
        let place = place(&path.file_name()?.to_string_lossy())?;
        let begin = u32::from(place.key.family == Family::Split && place.index != 0);
        Some(name_of(&place, u32::try_from(parts).ok()? + begin))
    }
}

pub(crate) fn title_of(name: &str) -> String {
    let mut title = name;
    while has_archive_ending(title) {
        let Some((stem, _)) = title.rsplit_once('.') else { break };
        title = stem;
    }
    title.to_owned()
}
