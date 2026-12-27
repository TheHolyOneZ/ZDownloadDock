use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Window, WindowEvent};
use tokio::sync::mpsc;
use zdd_app::AppEvent;
use zdd_core::{DownloadId, ExtractionState, Status, SystemSettings};

use crate::{Backend, commands};

const NAME: &str = "ZDownloadDock";
const GATHER: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct Background {
    tray: Mutex<Option<TrayIcon>>,
    settings: Mutex<SystemSettings>,
}

impl Background {
    fn settings(&self) -> SystemSettings {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

pub fn follow(app: &AppHandle, settings: &SystemSettings) {
    let state = app.state::<Background>();
    *state.settings.lock().unwrap_or_else(PoisonError::into_inner) = settings.clone();
    let mut tray = state.tray.lock().unwrap_or_else(PoisonError::into_inner);
    if settings.tray && tray.is_none() {
        match build_tray(app) {
            Ok(built) => *tray = Some(built),
            Err(error) => tracing::warn!(%error, "there is no icon in the tray"),
        }
    } else if !settings.tray && tray.take().is_some() {
        let _ = app.remove_tray_by_id("main");
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("show", "Open ZDownloadDock")?,
            &item("pause", "Pause all")?,
            &item("resume", "Resume all")?,
            &item("quit", "Quit")?,
        ],
    )?;
    let mut builder =
        TrayIconBuilder::with_id("main").title(NAME).tooltip(NAME).menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => commands::show_main_window(app),
            "quit" => app.exit(0),
            other => all(app, other == "pause"),
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                commands::show_main_window(tray.app_handle());
            }
        })
        .build(app)
}

fn all(app: &AppHandle, pause: bool) {
    let state = app.state::<Backend>();
    let done = state.engine().and_then(|engine| {
        let downloads = engine.snapshot()?.downloads.into_iter();
        let fits = |status: Status| if pause { status.can_pause() } else { status == Status::Paused };
        let ids: Vec<DownloadId> = downloads.filter(|one| fits(one.status)).map(|one| one.id).collect();
        if pause { engine.pause(&ids) } else { engine.resume(&ids) }
    });
    if let Err(error) = done {
        tracing::warn!(%error, "the tray menu did not work");
    }
}

pub fn closing(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else { return };
    let state = window.state::<Background>();
    let has_tray = state.tray.lock().unwrap_or_else(PoisonError::into_inner).is_some();
    if state.settings().keep_running && has_tray && tray_is_shown() && window.hide().is_ok() {
        api.prevent_close();
        tell_once(window.app_handle());
    }
}

#[cfg(target_os = "linux")]
fn tray_is_shown() -> bool {
    use zbus::{Connection, Proxy, block_on};

    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    let asked = block_on(async {
        let bus = Connection::session().await?;
        let watcher = Proxy::new(&bus, WATCHER, "/StatusNotifierWatcher", WATCHER).await?;
        watcher.get_property::<bool>("IsStatusNotifierHostRegistered").await
    });
    asked.unwrap_or(false)
}

#[cfg(windows)]
fn tray_is_shown() -> bool {
    true
}

fn tell_once(app: &AppHandle) {
    let Some(mark) = zdd_api::data_folder().map(|data| data.join("told-background")) else { return };
    if !mark.exists() && std::fs::write(&mark, "").is_ok() {
        show(app, "ZDownloadDock keeps running", "Downloads go on. Open or quit it with the icon in the tray.");
    }
}

enum News {
    Said(String, String),
    Finished(String),
    Problem(String, String),
}

pub struct Teller {
    known: HashMap<DownloadId, Status>,
    news: mpsc::UnboundedSender<News>,
}

impl Teller {
    pub fn new(app: &AppHandle) -> Self {
        let (news, heard) = mpsc::unbounded_channel();
        tauri::async_runtime::spawn(tell(app.clone(), heard));
        Self { known: HashMap::new(), news }
    }

    pub fn hear(&mut self, event: &AppEvent) {
        match event {
            AppEvent::Changed { downloads } => {
                for download in downloads {
                    let before = self.known.insert(download.id, download.status);
                    if before == Some(download.status) {
                        continue;
                    }
                    let worked = before.is_some_and(|status| status.is_running() && status != Status::Seeding);
                    let done = matches!(download.status, Status::Completed | Status::Seeding);
                    if worked && done {
                        let _ = self.news.send(News::Finished(download.name.clone()));
                    } else if worked && let Some(failure) = &download.failure {
                        let _ = self.news.send(News::Problem(download.name.clone(), failure.detail.clone()));
                    }
                }
            }
            AppEvent::Extraction { extraction } if extraction.state == ExtractionState::Failed => {
                if let Some(problem) = &extraction.problem {
                    let _ = self.news.send(News::Problem(extraction.name.clone(), problem.detail.clone()));
                }
            }
            AppEvent::Notice { title, detail } => {
                let _ = self.news.send(News::Said(title.clone(), detail.clone()));
            }
            AppEvent::Removed { ids } => ids.iter().for_each(|id| {
                self.known.remove(id);
            }),
            _ => {}
        }
    }
}

async fn tell(app: AppHandle, mut heard: mpsc::UnboundedReceiver<News>) {
    while let Some(first) = heard.recv().await {
        tokio::time::sleep(GATHER).await;
        let mut all = vec![first];
        while let Ok(more) = heard.try_recv() {
            all.push(more);
        }
        let watched = app
            .get_webview_window("main")
            .is_some_and(|window| window.is_focused().unwrap_or(false) && window.is_visible().unwrap_or(false));
        if watched {
            continue;
        }
        let settings = app.state::<Background>().settings();
        let (mut finished, mut problems) = (Vec::new(), Vec::new());
        for one in all {
            match one {
                News::Said(title, text) => show(&app, &title, &text),
                News::Finished(name) => finished.push(name),
                News::Problem(name, why) => problems.push((name, why)),
            }
        }
        if settings.notify_finished {
            match finished.as_slice() {
                [] => {}
                [one] => show(&app, "Download finished", one),
                [first, rest @ ..] => {
                    show(&app, &format!("{} downloads finished", rest.len() + 1), &format!("{first} and more"));
                }
            }
        }
        if settings.notify_problems {
            match problems.as_slice() {
                [] => {}
                [(name, why)] => show(&app, name, why),
                [(first, _), rest @ ..] => {
                    show(&app, &format!("{} downloads need you", rest.len() + 1), &format!("{first} and more"));
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn show(app: &AppHandle, title: &str, body: &str) {
    use notify_rust::{Hint, Notification, get_capabilities};

    let (app, title, body) = (app.clone(), title.to_owned(), body.to_owned());
    std::thread::spawn(move || {
        let reads_markup = get_capabilities().is_ok_and(|all| all.iter().any(|one| one == "body-markup"));
        let body =
            if reads_markup { body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") } else { body };
        let sent = Notification::new()
            .appname(NAME)
            .summary(&title)
            .body(&body)
            .icon("zdownloaddock")
            .hint(Hint::DesktopEntry(NAME.into()))
            .action("default", "Open")
            .show();
        match sent {
            Ok(shown) => shown.wait_for_action(|action| {
                if action == "default" {
                    commands::show_main_window(&app);
                }
            }),
            Err(error) => tracing::info!(%error, "a notification was not shown"),
        }
    });
}

#[cfg(windows)]
fn show(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;

    if let Err(error) = app.notification().builder().title(title).body(body).show() {
        tracing::info!(%error, "a notification was not shown");
    }
}

pub struct Shown(pub AppHandle);

impl zdd_api::Front for Shown {
    fn show(&self) -> bool {
        commands::show_main_window(&self.0);
        true
    }

    fn has_window(&self) -> bool {
        true
    }
}

pub fn front(app: &AppHandle) -> Arc<dyn zdd_api::Front> {
    Arc::new(Shown(app.clone()))
}
