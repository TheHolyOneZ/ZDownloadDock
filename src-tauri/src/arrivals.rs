use std::path::{Path, PathBuf};

use std::time::Duration;

use tauri::{AppHandle, Manager, Url};
use tauri_specta::Event;
use zdd_app::{Added, AppEvent, Wishes};

use crate::{Backend, DockEvent, commands};

pub const QUIETLY: &str = "--quietly";
const LARGEST: u64 = 32 * 1024 * 1024;
const LOOK_FOR_WINDOW: Duration = Duration::from_millis(200);
const TRIES: u32 = 100;

pub fn quiet(arguments: &[String]) -> bool {
    arguments.iter().any(|argument| argument == QUIETLY)
}

pub fn arrive(app: &AppHandle, arguments: &[String], folder: &Path) {
    let given: Vec<&String> = arguments.iter().skip(1).filter(|argument| !argument.starts_with("--")).collect();
    if given.is_empty() {
        if !quiet(arguments) {
            commands::show_main_window(app);
        }
        return;
    }
    commands::show_main_window(app);
    for argument in given {
        let why = match take(app, argument, folder) {
            Ok(added) => added.rejected.into_iter().next().map(|rejected| rejected.reason),
            Err(error) => Some(error),
        };
        if let Some(why) = why {
            tracing::warn!(why, "something that was opened with the app could not be used");
            tell_soon(app.clone(), why);
        }
    }
}

fn tell_soon(app: AppHandle, detail: String) {
    tauri::async_runtime::spawn(async move {
        let visible =
            |app: &AppHandle| app.get_webview_window("main").is_some_and(|window| window.is_visible().unwrap_or(false));
        for _ in 0..TRIES {
            if visible(&app) {
                break;
            }
            tokio::time::sleep(LOOK_FOR_WINDOW).await;
        }
        let title = "This could not be opened".to_owned();
        let _ = DockEvent(AppEvent::Notice { title, detail }).emit(&app);
    });
}

fn path_of(argument: &str, folder: &Path) -> Option<PathBuf> {
    match Url::parse(argument) {
        Ok(link) if link.scheme() == "file" => link.to_file_path().ok(),
        _ => Some(folder.join(argument)),
    }
}

fn take(app: &AppHandle, argument: &str, folder: &Path) -> Result<Added, String> {
    let state = app.state::<Backend>();
    let engine = state.engine().map_err(|error| error.to_string())?;
    let ask = engine.settings().is_ok_and(|settings| settings.ask_folder);
    let wishes = Wishes { ask, ..Wishes::default() };
    let file = path_of(argument, folder).ok_or("the place of this file was not understood")?;
    if file.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("torrent")) {
        if !file.is_file() {
            return Err(format!("{} was not found.", file.display()));
        }
        let size = std::fs::metadata(&file).map_err(|error| error.to_string())?.len();
        if size > LARGEST {
            return Err("this torrent file is too large".into());
        }
        let data = std::fs::read(&file).map_err(|error| error.to_string())?;
        let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        return engine.add_torrent_file(&name, data, &wishes).map_err(|error| error.to_string());
    }
    engine.add_links_with(argument, &wishes).map_err(|error| error.to_string())
}
