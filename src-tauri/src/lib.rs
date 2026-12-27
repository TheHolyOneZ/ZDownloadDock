mod after;
mod arrivals;
mod autostart;
mod awake;
mod background;
mod clipboard;
mod commands;
mod extension;
mod frame;
mod logging;
mod trash;
mod update;

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{App, AppHandle, Manager, RunEvent, Wry};
use tauri_plugin_window_state::StateFlags;
use tauri_specta::{Builder, Event, collect_commands, collect_events};
use tokio::sync::broadcast::error::RecvError;
use zdd_app::{AppError, AppEvent, Engine, Flow, Setup, SwarmPhase};
use zdd_core::ApiSettings;

const QUIT_PATIENCE: Duration = Duration::from_secs(4);

pub struct Backend(Result<Arc<Engine>, AppError>);

impl Backend {
    pub fn engine(&self) -> Result<&Arc<Engine>, AppError> {
        self.0.as_ref().map_err(Clone::clone)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, Event)]
pub struct DockEvent(pub AppEvent);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, specta::Type, Event)]
pub struct DockResync;

fn specta_builder() -> Builder<Wry> {
    Builder::<Wry>::new()
        .commands(collect_commands![
            commands::snapshot,
            commands::save_settings,
            commands::set_favorite,
            commands::add_links,
            commands::recognises,
            commands::look_into,
            commands::add_found,
            commands::save_source_token,
            commands::add_torrent_file,
            commands::choose_torrents,
            commands::torrent_details,
            commands::choose_torrent_files,
            commands::torrent_action,
            commands::torrent_port,
            commands::pause,
            commands::resume,
            commands::remove,
            commands::restore,
            commands::save_category,
            commands::remove_category,
            commands::order_categories,
            commands::save_rule,
            commands::remove_rule,
            commands::order_rules,
            commands::try_rules,
            commands::run_rules,
            commands::undo,
            commands::activity,
            commands::clear_activity,
            commands::set_category,
            commands::change_tags,
            commands::move_files,
            commands::place_downloads,
            commands::move_to_category,
            commands::rename_file,
            commands::details,
            commands::set_options,
            commands::set_priority,
            commands::move_in_queue,
            commands::log_in,
            commands::logins,
            commands::forget_login,
            commands::trust_server,
            commands::save_proxy_password,
            commands::skip_schedule,
            commands::space,
            commands::history,
            commands::clear_history,
            commands::show_in_folder,
            commands::extract_download,
            commands::choose_archives,
            commands::act_on_extraction,
            commands::clear_extractions,
            commands::show_extraction,
            commands::unlock_archive,
            commands::archive_passwords,
            commands::save_archive_passwords,
            commands::choose_folder,
            commands::browsers,
            commands::api_token,
            commands::save_webhook,
            commands::remove_webhook,
            commands::webhook_secrets,
            commands::try_webhook,
            commands::webhook_reports,
            commands::save_relay,
            commands::check_relay,
            commands::plugins,
            commands::choose_plugin,
            commands::offer_plugin,
            commands::accept_plugin,
            commands::switch_plugin,
            commands::remove_plugin,
            commands::wifi_look,
            commands::wifi_join,
            commands::wifi_leave,
            commands::export_settings,
            commands::import_settings,
            commands::open_page,
            commands::show_logs,
            commands::after_all,
            commands::set_after_all,
            commands::look_for_update,
            commands::install_update,
            commands::connect_browser,
            commands::prepare_extension,
            commands::show_extension,
            commands::starts_with_system,
            commands::start_with_system,
            commands::window_shape,
            commands::window_ready,
        ])
        .events(collect_events![
            DockEvent,
            DockResync,
            frame::ShapeChanged,
            after::AfterAllChanged,
            update::UpdateFound
        ])
        .constant("KIND_ENDINGS", zdd_core::KIND_ENDINGS)
        .dangerously_cast_bigints_to_number()
        .disable_serde_phases()
}

#[cfg(debug_assertions)]
pub fn export_bindings(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    specta_builder().export(specta_typescript::Typescript::default(), path)?;
    Ok(())
}

fn start(app: &App, adjust: impl FnOnce(Setup) -> Setup) -> Result<(), Box<dyn std::error::Error>> {
    let directory = zdd_api::data_folder().map_or_else(|| app.path().app_local_data_dir(), Ok)?;
    let data = directory.clone();
    if let Some(guard) = logging::start(&directory.join("logs")) {
        app.manage(guard);
    }
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");
    let downloads = app.path().download_dir().or_else(|_| app.path().home_dir().map(|home| home.join("Downloads")))?;
    let mut setup = Setup::new(directory, downloads);
    setup.trash = Arc::new(trash::throw_away);
    if let Ok(home) = app.path().home_dir() {
        setup = setup.with_system_access(&home);
    }
    let engine = Engine::open(adjust(setup)).map(Arc::new);
    if let Err(error) = &engine {
        tracing::error!(%error, "the engine did not start");
    }
    let running = engine.as_ref().ok().cloned();
    let settings = running.as_ref().and_then(|engine| engine.settings().ok()).unwrap_or_default();
    app.manage(Backend(engine));
    app.manage(clipboard::Watch::default());
    app.manage(background::Background::default());
    app.manage(Api::default());
    app.manage(after::After::default());
    if let Some(engine) = running {
        forward_events(app.handle().clone(), &engine);
        tauri::async_runtime::spawn(Arc::clone(&engine).work());
        let front = background::front(app.handle());
        match tauri::async_runtime::block_on(async { zdd_api::serve(engine, front, &data) }) {
            Ok(served) => {
                app.manage(served);
            }
            Err(error) => tracing::warn!(%error, "browsers and the command line cannot reach the app"),
        }
        if let Some(browsers) = zdd_api::Browsers::of_this_user(&data) {
            std::thread::spawn(move || browsers.refresh());
        }
    }
    follow_api(app.handle(), settings.api.clone());
    clipboard::follow(app.handle(), settings.clipboard);
    background::follow(app.handle(), &settings.system);
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.len() > 1 {
        arrivals::arrive(app.handle(), &arguments, &std::env::current_dir().unwrap_or_default());
    }
    frame::create(app)?;
    extension::refresh(app.handle());
    update::keep_looking(app.handle().clone());
    Ok(())
}

#[derive(Default)]
pub struct Api(tokio::sync::Mutex<zdd_api::HttpApi>);

fn follow_api(app: &AppHandle, settings: ApiSettings) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let backend = app.state::<Backend>();
        let Ok(engine) = backend.engine() else { return };
        let api = app.state::<Api>();
        if let Err(error) = api.0.lock().await.follow(engine, &background::front(&app), &settings).await {
            tracing::warn!(%error, "the local API could not be opened");
            let title = format!("The local API could not use port {}", settings.port);
            let _ = DockEvent(AppEvent::Notice { title, detail: error.to_string() }).emit(&app);
        }
    });
}

fn forward_events(app: AppHandle, engine: &Engine) {
    let mut events = engine.subscribe();
    let mut teller = background::Teller::new(&app);
    let awake = awake::Awake::start();
    let mut keep_awake = engine.settings().is_ok_and(|settings| settings.system.keep_awake);
    tauri::async_runtime::spawn(async move {
        loop {
            let sent = match events.recv().await {
                Ok(event) => {
                    if let AppEvent::Settings { settings } = &event {
                        clipboard::follow(&app, settings.clipboard);
                        background::follow(&app, &settings.system);
                        follow_api(&app, settings.api.clone());
                        keep_awake = settings.system.keep_awake;
                    }
                    if let AppEvent::Traffic { traffic } = &event {
                        let seeding =
                            |flow: &Flow| flow.swarm.as_ref().is_some_and(|swarm| swarm.phase == SwarmPhase::Seeding);
                        awake.wish(keep_awake && traffic.flows.iter().any(|flow| !seeding(flow)));
                    }
                    if matches!(event, AppEvent::Asks { .. }) {
                        commands::show_main_window(&app);
                    }
                    teller.hear(&event);
                    after::hear(&app, &event);
                    DockEvent(event).emit(&app)
                }
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!(missed, "the window fell behind and reloads its list");
                    DockResync.emit(&app)
                }
                Err(RecvError::Closed) => break,
            };
            if let Err(error) = sent {
                tracing::warn!(%error, "an event did not reach the window");
            }
        }
    });
}

pub fn run() {
    run_with(|setup| setup);
}

pub fn run_with(adjust: impl FnOnce(Setup) -> Setup + Send + 'static) {
    let specta = specta_builder();
    let remembered = StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED;
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_notification::init());
    let result = builder
        .plugin(tauri_plugin_single_instance::init(|app, arguments, directory| {
            arrivals::arrive(app, &arguments, std::path::Path::new(&directory));
        }))
        .plugin(tauri_plugin_window_state::Builder::default().with_state_flags(remembered).build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::Builder::new().arg(arrivals::QUIETLY).build())
        .on_window_event(background::closing)
        .invoke_handler(specta.invoke_handler())
        .setup(move |app| {
            specta.mount_events(app);
            start(app, adjust)
        })
        .build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|app, event| {
            if matches!(event, RunEvent::Exit)
                && let Some(Ok(engine)) = app.try_state::<Backend>().map(|backend| backend.engine().cloned())
            {
                tauri::async_runtime::block_on(engine.quit(QUIT_PATIENCE));
            }
        }),
        Err(error) => {
            tracing::error!(%error, "ZDownloadDock could not start");
            eprintln!("ZDownloadDock could not start: {error}");
            std::process::exit(1);
        }
    }
}
