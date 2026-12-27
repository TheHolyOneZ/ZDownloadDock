use unicode_normalization::UnicodeNormalization;

pub const MAX_NAME_BYTES: usize = 240;
const LONGEST_ENDING: usize = 24;
const FALLBACK: &str = "download";
const DOUBLE_EXTENSIONS: [&str; 7] = ["tar.gz", "tar.bz2", "tar.xz", "tar.zst", "tar.lz", "tar.lzma", "tar.br"];

pub fn sanitize(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).find(|part| !part.trim().is_empty()).unwrap_or("");
    let cleaned: String =
        last.nfc().filter(|c| !is_invisible(*c)).map(|c| if is_forbidden(c) { '_' } else { c }).collect();
    let trimmed = cleaned.trim_start().trim_end_matches([' ', '.', '\u{a0}']);
    if trimmed.is_empty() || trimmed.chars().all(|c| c == '.' || c == '_') {
        return FALLBACK.to_owned();
    }
    let named = if is_reserved(trimmed) { format!("_{trimmed}") } else { trimmed.to_owned() };
    shorten(&named, MAX_NAME_BYTES)
}

pub fn component(raw: &str) -> String {
    if cfg!(windows) {
        return sanitize(raw);
    }
    let cleaned: String =
        raw.chars().filter(|c| !is_invisible(*c)).map(|c| if c.is_control() || c == '/' { '_' } else { c }).collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return FALLBACK.to_owned();
    }
    shorten(&cleaned, MAX_NAME_BYTES)
}

pub fn split_extension(name: &str) -> (&str, &str) {
    for double in DOUBLE_EXTENSIONS {
        if let Some(cut) = name.len().checked_sub(double.len() + 1)
            && cut > 0
            && name.is_char_boundary(cut)
            && name.as_bytes()[cut] == b'.'
            && name[cut + 1..].eq_ignore_ascii_case(double)
        {
            return (&name[..cut], &name[cut + 1..]);
        }
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 && is_ending(&name[dot + 1..]) => (&name[..dot], &name[dot + 1..]),
        _ => (name, ""),
    }
}

fn is_ending(text: &str) -> bool {
    (1..=LONGEST_ENDING).contains(&text.len()) && !text.contains(char::is_whitespace)
}

pub fn numbered(name: &str, number: u32) -> String {
    let (stem, extension) = split_extension(name);
    let suffix = if extension.is_empty() { format!(" ({number})") } else { format!(" ({number}).{extension}") };
    let room = MAX_NAME_BYTES.saturating_sub(suffix.len());
    format!("{}{suffix}", cut(stem, room))
}

pub fn first_free(name: &str, mut taken: impl FnMut(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    let mut number = 1;
    loop {
        let candidate = numbered(name, number);
        if !taken(&candidate) {
            return candidate;
        }
        number += 1;
    }
}

pub fn is_name(text: &str) -> bool {
    !text.contains(['/', '\\', '\0'])
}

fn is_forbidden(c: char) -> bool {
    c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\')
}

fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let Some(rest) = upper.strip_prefix("COM").or_else(|| upper.strip_prefix("LPT")) else {
        return false;
    };
    let mut digits = rest.chars();
    matches!((digits.next(), digits.next()), (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None))
}

fn shorten(name: &str, limit: usize) -> String {
    if name.len() <= limit {
        return name.to_owned();
    }
    let (stem, extension) = split_extension(name);
    if extension.is_empty() || extension.len() + 1 >= limit / 2 {
        return cut(name, limit).trim_end_matches([' ', '.']).to_owned();
    }
    format!("{}.{extension}", cut(stem, limit - extension.len() - 1).trim_end())
}

fn cut(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
