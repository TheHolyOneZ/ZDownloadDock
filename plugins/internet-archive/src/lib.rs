mod zdd;

use serde_json::{Value, json};

const HIDDEN: [&str; 4] = ["_files.xml", "_meta.xml", "_meta.sqlite", "_reviews.xml"];

pub fn about() -> Value {
    json!({
        "api": 1,
        "id": "org.archive.items",
        "name": "Internet Archive",
        "version": env!("CARGO_PKG_VERSION"),
        "about": "Shows the files of a page on archive.org, with checksums.",
        "links": ["archive.org/details/*", "www.archive.org/details/*"],
        "hosts": ["archive.org"],
    })
}

pub fn ask(question: &Value) -> Result<Value, String> {
    let link = question["link"].as_str().ok_or("There is no link.")?;
    let id = link.split("/details/").nth(1).and_then(|rest| rest.split(['/', '?', '#']).next());
    let id = id.filter(|id| !id.is_empty()).ok_or("This link names no item.")?;
    let item = zdd::get(&format!("https://archive.org/metadata/{id}"))?;
    let files = item["files"].as_array().ok_or("This item does not exist, or it is not public.")?;
    let words = |name: &str| match &item["metadata"][name] {
        Value::Array(all) => all.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        one => one.as_str().unwrap_or_default().to_owned(),
    };
    if item["metadata"]["access-restricted-item"] == "true" {
        return Err("This item can only be borrowed, not downloaded.".to_owned());
    }
    let shown: Vec<Value> = files.iter().filter_map(|file| describe(id, file)).collect();
    zdd::say(&format!("{} files in {id}", shown.len()));
    Ok(json!({ "found": {
        "title": words("title"),
        "about": words("creator"),
        "folder": words("title"),
        "files": shown,
    }}))
}

fn describe(id: &str, file: &Value) -> Option<Value> {
    let name = file["name"].as_str()?;
    if HIDDEN.iter().any(|ending| name.ends_with(ending)) || file["private"] == "true" {
        return None;
    }
    let checksum = file["sha1"].as_str().map(|sum| format!("sha1:{sum}"));
    Some(json!({
        "path": name,
        "link": format!("https://archive.org/download/{id}/{}", encode(name)),
        "size": file["size"].as_str().and_then(|size| size.parse::<u64>().ok()),
        "checksum": checksum,
        "suggested": file["source"] == "original",
    }))
}

fn encode(name: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte);
    name.bytes().fold(String::new(), |mut text, byte| {
        if plain(byte) { text.push(byte as char) } else { text.push_str(&format!("%{byte:02X}")) }
        text
    })
}
