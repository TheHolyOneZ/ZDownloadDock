use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::{Updater, UpdaterExt};
use tauri_specta::Event;
use zdd_app::{AppError, ErrorCode};

use crate::Backend;

const PAGE: &str = "https://github.com/TheHolyOneZ/ZDownloadDock/releases/latest";
const FIRST_LOOK: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_secs(24 * 3600);
const QUIT_PATIENCE: Duration = Duration::from_secs(6);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Newer {
    pub version: String,
    pub notes: String,
    pub installs_itself: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Event)]
pub struct UpdateFound(pub Newer);

fn trouble(error: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Network, format!("The update did not work: {error}"))
}

fn installs_itself() -> bool {
    if zdd_api::is_portable() {
        return false;
    }
    cfg!(windows) || std::env::var_os("APPIMAGE").is_some()
}

async fn updater(app: &AppHandle) -> Result<Updater, AppError> {
    let engine = app.state::<Backend>().engine()?.clone();
    let mut builder = app.updater_builder();
    if let Some(proxy) = engine.proxy_link().await? {
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(trouble)
}

pub async fn look(app: &AppHandle) -> Result<Option<Newer>, AppError> {
    let found = updater(app).await?.check().await.map_err(trouble)?;
    Ok(found.map(|update| Newer {
        version: update.version.clone(),
        notes: update.body.clone().unwrap_or_default(),
        installs_itself: installs_itself(),
    }))
}

pub async fn install(app: &AppHandle) -> Result<(), AppError> {
    if !installs_itself() {
        return app.opener().open_url(PAGE, None::<&str>).map_err(trouble);
    }
    let found = updater(app).await?.check().await.map_err(trouble)?;
    let Some(update) = found else {
        return Err(AppError::new(ErrorCode::NotFound, "There is no newer version."));
    };
    let data = update.download(|_, _| {}, || {}).await.map_err(trouble)?;
    if cfg!(windows) {
        if let Ok(engine) = app.state::<Backend>().engine().cloned() {
            engine.quit(QUIT_PATIENCE).await;
        }
        if let Err(error) = update.install(data) {
            tracing::error!(%error, "the update was not installed, starting the old version again");
        }
    } else {
        update.install(data).map_err(trouble)?;
    }
    app.restart();
}

pub fn keep_looking(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut told = String::new();
        tokio::time::sleep(FIRST_LOOK).await;
        loop {
            let wanted = {
                let backend = app.state::<Backend>();
                backend
                    .engine()
                    .and_then(|engine| engine.settings())
                    .is_ok_and(|settings| settings.system.look_for_updates)
            };
            if wanted {
                match look(&app).await {
                    Ok(Some(newer)) if newer.version != told => {
                        told.clone_from(&newer.version);
                        let _ = UpdateFound(newer).emit(&app);
                    }
                    Ok(_) => {}
                    Err(error) => tracing::info!(%error, "no update could be looked up"),
                }
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
    });
}
