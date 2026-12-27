use std::fs;
use std::path::{Path, PathBuf};

use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use zdd_api::flatpak_launcher;

use crate::arrivals;

fn entry() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join(".config/autostart/eu.zsync.zdownloaddock.desktop"))
}

pub fn is_on(app: &AppHandle) -> bool {
    if flatpak_launcher().is_some() {
        return entry().is_some_and(|entry| entry.is_file());
    }
    app.autolaunch().is_enabled().unwrap_or(false)
}

pub fn switch(app: &AppHandle, wanted: bool) -> Result<(), String> {
    let Some(launcher) = flatpak_launcher() else {
        let start = app.autolaunch();
        return if wanted { start.enable() } else { start.disable() }.map_err(|error| error.to_string());
    };
    let entry = entry().ok_or("the home folder is not known")?;
    if !wanted {
        return match fs::remove_file(entry) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        };
    }
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=ZDownloadDock\nExec=\"{}\" {}\nTerminal=false\n",
        launcher.display(),
        arrivals::QUIETLY
    );
    let folder = entry.parent().ok_or("the home folder is not known")?;
    fs::create_dir_all(folder).and_then(|()| fs::write(&entry, text)).map_err(|error| error.to_string())
}
