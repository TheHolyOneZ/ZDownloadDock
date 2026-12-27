use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use tauri::{AppHandle, Manager, Runtime};

const PACK: &str = "extension.json";
const MANIFEST: &str = "manifest.json";

fn folder(firefox: bool) -> Option<PathBuf> {
    let name = if firefox { "firefox" } else { "chromium" };
    Some(zdd_api::data_folder()?.join("extension").join(name))
}

fn missing() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "this version was built without the extension")
}

fn pack<R: Runtime>(app: &AppHandle<R>) -> io::Result<BTreeMap<String, String>> {
    let found = app.asset_resolver().get(PACK.to_owned()).ok_or_else(missing)?;
    Ok(serde_json::from_slice(&found.bytes)?)
}

fn is_plain(path: &Path) -> bool {
    path.components().all(|part| matches!(part, Component::Normal(_)))
}

pub fn unpack<R: Runtime>(app: &AppHandle<R>, firefox: bool) -> io::Result<PathBuf> {
    let place = folder(firefox).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no folder of this user"))?;
    let own = if firefox { "firefox/" } else { "chromium/" };
    let mut complete = false;
    for (name, text) in pack(app)? {
        let Some(file) = name.strip_prefix(own).map(Path::new).filter(|file| is_plain(file)) else { continue };
        let target = place.join(file);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = BASE64_STANDARD.decode(text).map_err(io::Error::other)?;
        if fs::read(&target).ok().as_deref() != Some(bytes.as_slice()) {
            fs::write(&target, bytes)?;
        }
        complete |= file == Path::new(MANIFEST);
    }
    if complete { Ok(place) } else { Err(missing()) }
}

pub fn refresh(app: &AppHandle) {
    let app = app.app_handle().clone();
    std::thread::spawn(move || {
        for firefox in [false, true] {
            let used = folder(firefox).is_some_and(|place| place.join(MANIFEST).is_file());
            if used && let Err(error) = unpack(&app, firefox) {
                tracing::warn!(%error, "the browser extension could not be brought up to date");
            }
        }
    });
}
