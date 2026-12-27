use hyper::header::{CONTENT_DISPOSITION, HeaderMap};
use percent_encoding::percent_decode_str;
use url::Url;
use zdd_core::file_name::sanitize;

pub fn file_name(url: &Url, headers: Option<&HeaderMap>) -> String {
    let from_server = headers
        .and_then(|headers| headers.get(CONTENT_DISPOSITION))
        .and_then(|value| disposition(&String::from_utf8_lossy(value.as_bytes())));
    if let Some(name) = from_server {
        return sanitize(&name);
    }
    let last = url.path_segments().and_then(|mut parts| parts.rfind(|part| !part.is_empty()));
    match last {
        Some(part) => sanitize(&percent_decode_str(part).decode_utf8_lossy()),
        None => sanitize(url.host_str().unwrap_or_default()),
    }
}

fn disposition(value: &str) -> Option<String> {
    let mut plain = None;
    for (key, text) in parameters(value) {
        if key.eq_ignore_ascii_case("filename*") {
            let mut parts = text.splitn(3, '\'');
            let (charset, _, encoded) = (parts.next()?, parts.next(), parts.next());
            if let Some(encoded) = encoded {
                let bytes: Vec<u8> = percent_decode_str(encoded).collect();
                let decoded = if charset.eq_ignore_ascii_case("iso-8859-1") {
                    bytes.iter().map(|byte| char::from(*byte)).collect()
                } else {
                    String::from_utf8_lossy(&bytes).into_owned()
                };
                if !decoded.trim().is_empty() {
                    return Some(decoded);
                }
            }
        } else if key.eq_ignore_ascii_case("filename") && !text.trim().is_empty() {
            plain = Some(percent_decode_str(&text).decode_utf8().map(|name| name.into_owned()).unwrap_or(text));
        }
    }
    plain
}

fn parameters(value: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = value.find(';').map_or("", |at| &value[at + 1..]);
    while let Some(equals) = rest.find('=') {
        let key = rest[..equals].trim().trim_start_matches(';').trim().to_owned();
        let after = rest[equals + 1..].trim_start();
        let (text, next) = if let Some(quoted) = after.strip_prefix('"') {
            let mut text = String::new();
            let mut end = quoted.len();
            let mut characters = quoted.char_indices();
            while let Some((at, character)) = characters.next() {
                match character {
                    '\\' => text.extend(characters.next().map(|(_, escaped)| escaped)),
                    '"' => {
                        end = at + 1;
                        break;
                    }
                    other => text.push(other),
                }
            }
            (text, &quoted[end..])
        } else {
            let end = after.find(';').unwrap_or(after.len());
            (after[..end].trim().to_owned(), &after[end..])
        };
        found.push((key, text));
        rest = next.find(';').map_or("", |at| &next[at + 1..]);
    }
    found
}
