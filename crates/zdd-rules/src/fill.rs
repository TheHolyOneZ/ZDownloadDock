use std::path::{Component, Path, PathBuf};

use zdd_core::FileKind;
use zdd_core::file_name::{component, sanitize, split_extension};

const WORDS: [&str; 8] = ["site", "type", "category", "year", "month", "day", "name", "ending"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Date {
    pub year: i16,
    pub month: i8,
    pub day: i8,
}

#[derive(Debug, Clone, Copy)]
pub struct Words<'a> {
    pub name: &'a str,
    pub site: &'a str,
    pub category: Option<&'a str>,
    pub date: Date,
}

impl Words<'_> {
    fn of(&self, word: &str) -> Option<String> {
        let (stem, ending) = split_extension(self.name);
        Some(match word {
            "site" if self.site.is_empty() => "Unknown".to_owned(),
            "site" => self.site.strip_prefix("www.").unwrap_or(self.site).to_owned(),
            "type" => kind_name(FileKind::of(self.name)).to_owned(),
            "category" => self.category.unwrap_or("Other").to_owned(),
            "year" => format!("{:04}", self.date.year),
            "month" => format!("{:02}", self.date.month),
            "day" => format!("{:02}", self.date.day),
            "name" => stem.to_owned(),
            "ending" => ending.to_owned(),
            _ => return None,
        })
    }
}

fn kind_name(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Archives => "Archives",
        FileKind::Video => "Video",
        FileKind::Music => "Music",
        FileKind::Images => "Images",
        FileKind::Documents => "Documents",
        FileKind::Programs => "Programs",
        FileKind::Other => "Other",
    }
}

fn fill(text: &str, mut word: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let inner = &rest[start + 1..];
        let Some(end) = inner.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        match word(&inner[..end]) {
            Some(value) => out.push_str(&value),
            None => out.push_str(&rest[start..=start + 1 + end]),
        }
        rest = &inner[end + 1..];
    }
    out.push_str(rest);
    out
}

pub fn unknown_word(text: &str) -> Option<String> {
    let mut unknown = None;
    fill(text, |word| {
        if !WORDS.contains(&word) && unknown.is_none() {
            unknown = Some(word.to_owned());
        }
        None
    });
    unknown
}

pub fn fill_folder(template: &str, words: &Words<'_>, base: &Path) -> PathBuf {
    let filled = Path::new(template).components().filter_map(|part| match part {
        Component::Normal(text) => {
            let text = text.to_string_lossy();
            let full = fill(&text, |word| words.of(word));
            Some(if full == text { text.into_owned() } else { component(&full) })
        }
        _ => None,
    });
    let given = Path::new(template);
    let start = if given.is_absolute() {
        given.components().take_while(|part| matches!(part, Component::Prefix(_) | Component::RootDir)).collect()
    } else {
        base.to_owned()
    };
    filled.fold(start, |path: PathBuf, part| path.join(part))
}

pub fn fill_name(template: &str, words: &Words<'_>) -> String {
    let filled = sanitize(&fill(template, |word| words.of(word)).replace(['/', '\\'], "_"));
    let (_, own) = split_extension(words.name);
    let (_, new) = split_extension(&filled);
    if own.is_empty() || new.eq_ignore_ascii_case(own) || template.contains("{ending}") {
        filled
    } else {
        sanitize(&format!("{filled}.{own}"))
    }
}
