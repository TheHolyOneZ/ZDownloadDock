use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use zdd_api::{Browser, Browsers};
use zdd_app::Look;
use zdd_app::wifi::WifiView;
use zdd_app::{
    Added, AppError, Details, ErrorCode, ExtractionAction, Finished, HookReport, HookSecrets, Order, Plugin,
    PluginOffer, Proposal, Rejected, RelayCheck, SavedHook, SavedLogin, Snapshot, Sorted, Space, TorrentAction,
    TorrentDetails, WhichRules, Wishes,
};
use zdd_core::FoundFile;
use zdd_core::{
    Activity, CategoryId, CategoryPlan, Download, DownloadId, ExtractionId, HookEvent, Options, Priority, RuleId,
    RulePlan, Settings,
};

use crate::after::{self, After, AfterAll};
use crate::extension;
use crate::frame::{self, Shape};
use crate::update::{self, Newer};
use crate::{Backend, arrivals, autostart};

const LARGEST_PLUGIN: u64 = 8 * 1024 * 1024;

#[tauri::command(async)]
#[specta::specta]
pub fn snapshot(backend: State<'_, Backend>) -> Result<Snapshot, AppError> {
    backend.engine()?.snapshot()
}

#[tauri::command(async)]
#[specta::specta]
pub fn save_settings(backend: State<'_, Backend>, settings: Settings) -> Result<Settings, AppError> {
    backend.engine()?.save_settings(settings)
}

#[tauri::command(async)]
#[specta::specta]
pub fn set_favorite(backend: State<'_, Backend>, id: DownloadId, favorite: bool) -> Result<Download, AppError> {
    backend.engine()?.set_favorite(id, favorite)
}

#[tauri::command(async)]
#[specta::specta]
pub fn add_links(backend: State<'_, Backend>, text: String, wishes: Wishes) -> Result<Added, AppError> {
    backend.engine()?.add_links_with(&text, &wishes)
}

#[tauri::command(async)]
#[specta::specta]
pub fn recognises(backend: State<'_, Backend>, text: String) -> Result<bool, AppError> {
    Ok(backend.engine()?.recognises(&text))
}

#[tauri::command]
#[specta::specta]
pub async fn look_into(backend: State<'_, Backend>, text: String) -> Result<Look, AppError> {
    backend.engine()?.look_into(&text).await
}

#[tauri::command(async)]
#[specta::specta]
pub fn add_found(
    backend: State<'_, Backend>,
    files: Vec<FoundFile>,
    folder: Option<String>,
    wishes: Wishes,
) -> Result<Added, AppError> {
    backend.engine()?.add_found(&files, folder.as_deref(), &wishes)
}

#[tauri::command]
#[specta::specta]
pub async fn save_source_token(backend: State<'_, Backend>, site: String, token: String) -> Result<bool, AppError> {
    backend.engine()?.save_source_token(site, token).await
}

#[tauri::command(async)]
#[specta::specta]
pub fn add_torrent_file(
    backend: State<'_, Backend>,
    name: String,
    data: Vec<u8>,
    wishes: Wishes,
) -> Result<Added, AppError> {
    backend.engine()?.add_torrent_file(&name, data, &wishes)
}

#[tauri::command(async)]
#[specta::specta]
pub fn choose_torrents(window: WebviewWindow, backend: State<'_, Backend>, wishes: Wishes) -> Result<Added, AppError> {
    let dialog = window.dialog().file().set_parent(&window).add_filter("Torrent", &["torrent"]);
    let mut all = Added::default();
    for chosen in dialog.blocking_pick_files().unwrap_or_default() {
        let Ok(path) = chosen.into_path() else { continue };
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let data = std::fs::read(&path)
            .map_err(|error| AppError::new(ErrorCode::Folder, format!("{name} could not be read: {error}")))?;
        let one = backend.engine()?.add_torrent_file(&name, data, &wishes)?;
        all.downloads.extend(one.downloads);
        all.already_there.extend(one.already_there);
        all.rejected.extend(one.rejected);
    }
    Ok(all)
}

#[tauri::command(async)]
#[specta::specta]
pub fn torrent_details(backend: State<'_, Backend>, id: DownloadId) -> Result<TorrentDetails, AppError> {
    backend.engine()?.torrent_details(id)
}

#[tauri::command(async)]
#[specta::specta]
pub fn choose_torrent_files(backend: State<'_, Backend>, id: DownloadId, priorities: Vec<u8>) -> Result<(), AppError> {
    backend.engine()?.choose_torrent_files(id, priorities)
}

#[tauri::command(async)]
#[specta::specta]
pub fn torrent_action(backend: State<'_, Backend>, id: DownloadId, action: TorrentAction) -> Result<(), AppError> {
    backend.engine()?.torrent_action(id, action)
}

#[tauri::command(async)]
#[specta::specta]
pub fn torrent_port(backend: State<'_, Backend>) -> Result<Option<u16>, AppError> {
    Ok(backend.engine()?.torrent_port())
}

#[tauri::command(async)]
#[specta::specta]
pub fn pause(backend: State<'_, Backend>, ids: Vec<DownloadId>) -> Result<(), AppError> {
    backend.engine()?.pause(&ids)
}

#[tauri::command(async)]
#[specta::specta]
pub fn resume(backend: State<'_, Backend>, ids: Vec<DownloadId>) -> Result<(), AppError> {
    backend.engine()?.resume(&ids)
}

#[tauri::command(async)]
#[specta::specta]
pub fn remove(backend: State<'_, Backend>, ids: Vec<DownloadId>, with_files: bool) -> Result<(), AppError> {
    backend.engine()?.remove(&ids, with_files)
}

#[tauri::command(async)]
#[specta::specta]
pub fn restore(backend: State<'_, Backend>, ids: Vec<DownloadId>) -> Result<(), AppError> {
    backend.engine()?.restore(&ids)
}

#[tauri::command(async)]
#[specta::specta]
pub fn save_category(
    backend: State<'_, Backend>,
    id: Option<CategoryId>,
    plan: CategoryPlan,
) -> Result<Order, AppError> {
    backend.engine()?.save_category(id, plan)
}

#[tauri::command(async)]
#[specta::specta]
pub fn remove_category(backend: State<'_, Backend>, id: CategoryId) -> Result<Order, AppError> {
    backend.engine()?.remove_category(id)
}

#[tauri::command(async)]
#[specta::specta]
pub fn order_categories(backend: State<'_, Backend>, ids: Vec<CategoryId>) -> Result<Order, AppError> {
    backend.engine()?.order_categories(&ids)
}

#[tauri::command(async)]
#[specta::specta]
pub fn save_rule(backend: State<'_, Backend>, id: Option<RuleId>, plan: RulePlan) -> Result<Order, AppError> {
    backend.engine()?.save_rule(id, plan)
}

#[tauri::command(async)]
#[specta::specta]
pub fn remove_rule(backend: State<'_, Backend>, id: RuleId) -> Result<Order, AppError> {
    backend.engine()?.remove_rule(id)
}

#[tauri::command(async)]
#[specta::specta]
pub fn order_rules(backend: State<'_, Backend>, ids: Vec<RuleId>) -> Result<Order, AppError> {
    backend.engine()?.order_rules(&ids)
}

#[tauri::command(async)]
#[specta::specta]
pub fn try_rules(backend: State<'_, Backend>, which: WhichRules) -> Result<Vec<Proposal>, AppError> {
    backend.engine()?.try_rules(&which, None)
}

#[tauri::command]
#[specta::specta]
pub async fn run_rules(backend: State<'_, Backend>, which: WhichRules) -> Result<Sorted, AppError> {
    backend.engine()?.run_rules(which, None).await
}

#[tauri::command]
#[specta::specta]
pub async fn undo(backend: State<'_, Backend>, batch: i64) -> Result<Sorted, AppError> {
    backend.engine()?.undo(batch).await
}

#[tauri::command(async)]
#[specta::specta]
pub fn activity(backend: State<'_, Backend>) -> Result<Vec<Activity>, AppError> {
    backend.engine()?.activity()
}

#[tauri::command(async)]
#[specta::specta]
pub fn clear_activity(backend: State<'_, Backend>) -> Result<(), AppError> {
    backend.engine()?.clear_activity()
}

#[tauri::command(async)]
#[specta::specta]
pub fn set_category(
    backend: State<'_, Backend>,
    ids: Vec<DownloadId>,
    category: Option<CategoryId>,
) -> Result<Sorted, AppError> {
    backend.engine()?.set_category(&ids, category)
}

#[tauri::command(async)]
#[specta::specta]
pub fn change_tags(
    backend: State<'_, Backend>,
    ids: Vec<DownloadId>,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<Sorted, AppError> {
    backend.engine()?.change_tags(&ids, add, &remove)
}

#[tauri::command]
#[specta::specta]
pub async fn move_files(backend: State<'_, Backend>, ids: Vec<DownloadId>, folder: String) -> Result<Sorted, AppError> {
    backend.engine()?.move_files(ids, folder).await
}

#[tauri::command]
#[specta::specta]
pub async fn move_to_category(backend: State<'_, Backend>, ids: Vec<DownloadId>) -> Result<Sorted, AppError> {
    backend.engine()?.move_to_category(ids).await
}

#[tauri::command]
#[specta::specta]
pub async fn rename_file(backend: State<'_, Backend>, id: DownloadId, name: String) -> Result<Sorted, AppError> {
    backend.engine()?.rename_file(id, name).await
}

#[tauri::command(async)]
#[specta::specta]
pub fn details(backend: State<'_, Backend>, id: DownloadId) -> Result<Details, AppError> {
    backend.engine()?.details(id)
}

#[tauri::command(async)]
#[specta::specta]
pub fn set_options(
    backend: State<'_, Backend>,
    id: DownloadId,
    options: Options,
    start_at: Option<i64>,
) -> Result<Details, AppError> {
    backend.engine()?.set_options(id, options, start_at)
}

#[tauri::command(async)]
#[specta::specta]
pub fn set_priority(backend: State<'_, Backend>, ids: Vec<DownloadId>, priority: Priority) -> Result<(), AppError> {
    backend.engine()?.set_priority(&ids, priority)
}

#[tauri::command(async)]
#[specta::specta]
pub fn move_in_queue(backend: State<'_, Backend>, ids: Vec<DownloadId>, first: bool) -> Result<(), AppError> {
    backend.engine()?.move_in_queue(&ids, first)
}

#[tauri::command]
#[specta::specta]
pub async fn log_in(
    backend: State<'_, Backend>,
    id: DownloadId,
    user: String,
    password: String,
    remember: bool,
) -> Result<bool, AppError> {
    backend.engine()?.log_in(id, user, password, remember).await
}

#[tauri::command(async)]
#[specta::specta]
pub fn logins(backend: State<'_, Backend>) -> Result<Vec<SavedLogin>, AppError> {
    backend.engine()?.logins()
}

#[tauri::command]
#[specta::specta]
pub async fn forget_login(backend: State<'_, Backend>, id: i64) -> Result<(), AppError> {
    backend.engine()?.forget_login(id).await
}

#[tauri::command(async)]
#[specta::specta]
pub fn trust_server(backend: State<'_, Backend>, id: DownloadId, fingerprint: String) -> Result<(), AppError> {
    backend.engine()?.trust_server(id, &fingerprint)
}

#[tauri::command]
#[specta::specta]
pub async fn save_proxy_password(backend: State<'_, Backend>, password: String) -> Result<bool, AppError> {
    backend.engine()?.save_proxy_password(password).await
}

#[tauri::command(async)]
#[specta::specta]
pub fn skip_schedule(backend: State<'_, Backend>, skip: bool) -> Result<(), AppError> {
    backend.engine()?.skip_schedule(skip);
    Ok(())
}

#[tauri::command(async)]
#[specta::specta]
pub fn history(backend: State<'_, Backend>, since: i64) -> Result<Vec<Finished>, AppError> {
    backend.engine()?.history(since)
}

#[tauri::command(async)]
#[specta::specta]
pub fn clear_history(backend: State<'_, Backend>) -> Result<(), AppError> {
    backend.engine()?.clear_history()
}

#[tauri::command(async)]
#[specta::specta]
pub fn space(backend: State<'_, Backend>) -> Result<Space, AppError> {
    backend.engine()?.space()
}

#[tauri::command(async)]
#[specta::specta]
pub fn show_in_folder(app: AppHandle, backend: State<'_, Backend>, id: DownloadId) -> Result<(), AppError> {
    reveal(&app, &backend.engine()?.finished_file(id)?)
}

fn reveal(app: &AppHandle, path: &Path) -> Result<(), AppError> {
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|error| AppError::new(ErrorCode::Folder, format!("The folder could not be opened: {error}")))
}

#[tauri::command(async)]
#[specta::specta]
pub fn extract_download(backend: State<'_, Backend>, id: DownloadId) -> Result<(), AppError> {
    backend.engine()?.extract_download(id)
}

#[tauri::command(async)]
#[specta::specta]
pub fn choose_archives(window: WebviewWindow, backend: State<'_, Backend>) -> Result<Vec<Rejected>, AppError> {
    let engine = backend.engine()?;
    let chosen = window.dialog().file().set_parent(&window).blocking_pick_files().unwrap_or_default();
    let refused = chosen.into_iter().filter_map(|chosen| chosen.into_path().ok()).filter_map(|path| {
        let error = engine.extract_file(&path).err()?;
        let text = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        Some(Rejected { text, reason: error.to_string() })
    });
    Ok(refused.collect())
}

#[tauri::command(async)]
#[specta::specta]
pub fn act_on_extraction(
    backend: State<'_, Backend>,
    id: ExtractionId,
    action: ExtractionAction,
) -> Result<(), AppError> {
    backend.engine()?.act_on_extraction(id, action)
}

#[tauri::command(async)]
#[specta::specta]
pub fn clear_extractions(backend: State<'_, Backend>) -> Result<(), AppError> {
    backend.engine()?.clear_extractions()
}

#[tauri::command(async)]
#[specta::specta]
pub fn show_extraction(app: AppHandle, backend: State<'_, Backend>, id: ExtractionId) -> Result<(), AppError> {
    reveal(&app, &backend.engine()?.extraction_result(id)?)
}

#[tauri::command]
#[specta::specta]
pub async fn unlock_archive(
    backend: State<'_, Backend>,
    id: ExtractionId,
    password: String,
    remember: bool,
) -> Result<bool, AppError> {
    backend.engine()?.unlock_archive(id, password, remember).await
}

#[tauri::command]
#[specta::specta]
pub async fn archive_passwords(backend: State<'_, Backend>) -> Result<Vec<String>, AppError> {
    backend.engine()?.saved_archive_passwords().await
}

#[tauri::command]
#[specta::specta]
pub async fn save_archive_passwords(backend: State<'_, Backend>, list: Vec<String>) -> Result<bool, AppError> {
    backend.engine()?.save_archive_passwords(list).await
}

#[tauri::command(async)]
#[specta::specta]
pub fn place_downloads(
    backend: State<'_, Backend>,
    ids: Vec<DownloadId>,
    folder: Option<String>,
    category: Option<CategoryId>,
) -> Result<(), AppError> {
    backend.engine()?.place_downloads(&ids, folder.as_deref(), category)
}

#[tauri::command(async)]
#[specta::specta]
pub fn choose_folder(window: WebviewWindow) -> Option<String> {
    let chosen = window.dialog().file().set_parent(&window).blocking_pick_folder()?;
    chosen.into_path().ok().map(|path| path.to_string_lossy().into_owned())
}

#[tauri::command]
#[specta::specta]
pub fn window_shape(window: WebviewWindow) -> Shape {
    frame::shape(&window)
}

#[tauri::command]
#[specta::specta]
pub fn window_ready(window: WebviewWindow) {
    let arguments: Vec<String> = std::env::args().collect();
    if arrivals::quiet(&arguments) {
        return;
    }
    if let Err(error) = window.show() {
        tracing::error!(%error, "the window could not be shown");
    }
}

fn known_browsers() -> Result<Browsers, AppError> {
    let missing = || AppError::new(ErrorCode::Folder, "The folder of this user was not found.");
    let data = zdd_api::data_folder().ok_or_else(missing)?;
    Browsers::of_this_user(&data).ok_or_else(missing)
}

#[tauri::command(async)]
#[specta::specta]
pub fn browsers() -> Result<Vec<Browser>, AppError> {
    Ok(known_browsers()?.list())
}

#[tauri::command(async)]
#[specta::specta]
pub fn connect_browser(name: String, connected: bool) -> Result<Vec<Browser>, AppError> {
    let browsers = known_browsers()?;
    browsers
        .connect(&name, connected)
        .map_err(|error| AppError::new(ErrorCode::Folder, format!("{name} could not be changed: {error}")))?;
    Ok(browsers.list())
}

#[tauri::command(async)]
#[specta::specta]
pub fn prepare_extension(app: AppHandle, firefox: bool) -> Result<String, AppError> {
    extension::unpack(&app, firefox).map(|place| place.to_string_lossy().into_owned()).map_err(|error| {
        AppError::new(ErrorCode::Folder, format!("The extension could not be put into its folder: {error}"))
    })
}

#[tauri::command(async)]
#[specta::specta]
pub fn show_extension(app: AppHandle, firefox: bool) -> Result<(), AppError> {
    let place = PathBuf::from(prepare_extension(app.clone(), firefox)?);
    reveal(&app, &place.join("manifest.json"))
}

#[tauri::command]
#[specta::specta]
pub async fn api_token(backend: State<'_, Backend>, renew: bool) -> Result<String, AppError> {
    backend.engine()?.api_token(renew).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_webhook(
    backend: State<'_, Backend>,
    id: Option<String>,
    address: String,
    events: Vec<HookEvent>,
) -> Result<SavedHook, AppError> {
    backend.engine()?.save_webhook(id, address, events).await
}

#[tauri::command]
#[specta::specta]
pub async fn remove_webhook(backend: State<'_, Backend>, id: String) -> Result<Settings, AppError> {
    backend.engine()?.remove_webhook(id).await
}

#[tauri::command]
#[specta::specta]
pub async fn webhook_secrets(backend: State<'_, Backend>, id: String) -> Result<Option<HookSecrets>, AppError> {
    backend.engine()?.webhook_secrets(id).await
}

#[tauri::command]
#[specta::specta]
pub async fn try_webhook(backend: State<'_, Backend>, id: String) -> Result<HookReport, AppError> {
    backend.engine()?.try_webhook(id).await
}

#[tauri::command]
#[specta::specta]
pub fn webhook_reports(backend: State<'_, Backend>) -> Result<Vec<HookReport>, AppError> {
    Ok(backend.engine()?.webhook_reports())
}

#[tauri::command]
#[specta::specta]
pub async fn save_relay(backend: State<'_, Backend>, line: String) -> Result<bool, AppError> {
    backend.engine()?.save_relay(line).await
}

#[tauri::command]
#[specta::specta]
pub async fn check_relay(backend: State<'_, Backend>) -> Result<Vec<RelayCheck>, AppError> {
    backend.engine()?.check_relay().await
}

#[tauri::command]
#[specta::specta]
pub async fn plugins(backend: State<'_, Backend>) -> Result<Vec<Plugin>, AppError> {
    backend.engine()?.plugins().await
}

#[tauri::command]
#[specta::specta]
pub async fn choose_plugin(
    window: WebviewWindow,
    backend: State<'_, Backend>,
) -> Result<Option<PluginOffer>, AppError> {
    let (send, chosen) = tokio::sync::oneshot::channel();
    let dialog = window.dialog().file().set_parent(&window).add_filter("Plugin", &["wasm"]);
    dialog.pick_file(move |file| {
        let _ = send.send(file);
    });
    let Some(path) = chosen.await.ok().flatten().and_then(|file| file.into_path().ok()) else { return Ok(None) };
    let too_large = std::fs::metadata(&path).is_ok_and(|found| found.len() > LARGEST_PLUGIN);
    if too_large {
        return Err(AppError::new(ErrorCode::Input, "This file is too large for a plugin."));
    }
    let data = std::fs::read(&path).map_err(|error| AppError::new(ErrorCode::Folder, error.to_string()))?;
    backend.engine()?.offer_plugin(data).await.map(Some)
}

#[tauri::command]
#[specta::specta]
pub async fn offer_plugin(backend: State<'_, Backend>, data: Vec<u8>) -> Result<PluginOffer, AppError> {
    backend.engine()?.offer_plugin(data).await
}

#[tauri::command]
#[specta::specta]
pub async fn accept_plugin(backend: State<'_, Backend>, sha256: String) -> Result<Vec<Plugin>, AppError> {
    backend.engine()?.accept_plugin(sha256).await
}

#[tauri::command]
#[specta::specta]
pub async fn switch_plugin(backend: State<'_, Backend>, id: String, enabled: bool) -> Result<Vec<Plugin>, AppError> {
    backend.engine()?.switch_plugin(id, enabled).await
}

#[tauri::command]
#[specta::specta]
pub async fn remove_plugin(backend: State<'_, Backend>, id: String) -> Result<Vec<Plugin>, AppError> {
    backend.engine()?.remove_plugin(id).await
}

#[tauri::command]
#[specta::specta]
pub async fn wifi_look(scan: bool) -> Result<WifiView, AppError> {
    zdd_app::wifi::look(scan).await
}

#[tauri::command]
#[specta::specta]
pub async fn wifi_join(name: String, password: Option<String>) -> Result<(), AppError> {
    zdd_app::wifi::join(&name, password.as_deref()).await
}

#[tauri::command]
#[specta::specta]
pub async fn wifi_leave() -> Result<(), AppError> {
    zdd_app::wifi::leave().await
}

#[tauri::command(async)]
#[specta::specta]
pub fn export_settings(window: WebviewWindow, backend: State<'_, Backend>) -> Result<bool, AppError> {
    let text = backend.engine()?.pack_settings()?;
    let dialog = window.dialog().file().set_parent(&window).set_file_name("zdownloaddock-settings.json");
    let Some(path) = dialog.blocking_save_file().and_then(|chosen| chosen.into_path().ok()) else {
        return Ok(false);
    };
    std::fs::write(&path, text)
        .map_err(|error| AppError::new(ErrorCode::Folder, format!("The file could not be written: {error}")))?;
    Ok(true)
}

#[tauri::command(async)]
#[specta::specta]
pub fn import_settings(window: WebviewWindow, backend: State<'_, Backend>) -> Result<bool, AppError> {
    let dialog = window.dialog().file().set_parent(&window).add_filter("Settings", &["json"]);
    let Some(path) = dialog.blocking_pick_file().and_then(|chosen| chosen.into_path().ok()) else {
        return Ok(false);
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|error| AppError::new(ErrorCode::Folder, format!("The file could not be read: {error}")))?;
    backend.engine()?.unpack_settings(&text)?;
    Ok(true)
}

#[tauri::command]
#[specta::specta]
pub fn after_all(app: AppHandle) -> AfterAll {
    app.state::<After>().what()
}

#[tauri::command(async)]
#[specta::specta]
pub fn set_after_all(app: AppHandle, what: AfterAll) -> Result<(), AppError> {
    after::choose(&app, what)
}

#[tauri::command]
#[specta::specta]
pub async fn look_for_update(app: AppHandle) -> Result<Option<Newer>, AppError> {
    update::look(&app).await
}

#[tauri::command]
#[specta::specta]
pub async fn install_update(app: AppHandle) -> Result<(), AppError> {
    update::install(&app).await
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    Home,
    Manual,
    Author,
    Tools,
    Mods,
    Source,
    Problems,
}

impl Page {
    fn address(self) -> &'static str {
        match self {
            Self::Home => "https://zsync.eu/zdownloaddock/",
            Self::Manual => "https://zsync.eu/zdownloaddock/docs/",
            Self::Author => "https://github.com/TheHolyOneZ",
            Self::Tools => "https://zsync.eu/",
            Self::Mods => "https://zlogic.eu/mods",
            Self::Source => "https://github.com/TheHolyOneZ/ZDownloadDock",
            Self::Problems => "https://github.com/TheHolyOneZ/ZDownloadDock/issues",
        }
    }
}

#[tauri::command(async)]
#[specta::specta]
pub fn open_page(app: AppHandle, page: Page) -> Result<(), AppError> {
    app.opener()
        .open_url(page.address(), None::<&str>)
        .map_err(|error| AppError::new(ErrorCode::NotPossibleNow, format!("The browser could not be opened: {error}")))
}

#[tauri::command(async)]
#[specta::specta]
pub fn show_logs(app: AppHandle) -> Result<(), AppError> {
    let folder = zdd_api::data_folder().map(|folder| folder.join("logs"));
    let folder = folder.ok_or_else(|| AppError::new(ErrorCode::Folder, "The folder of this user was not found."))?;
    app.opener()
        .open_path(folder.to_string_lossy(), None::<&str>)
        .map_err(|error| AppError::new(ErrorCode::Folder, format!("The folder could not be opened: {error}")))
}

#[tauri::command(async)]
#[specta::specta]
pub fn starts_with_system(app: AppHandle) -> bool {
    autostart::is_on(&app)
}

#[tauri::command(async)]
#[specta::specta]
pub fn start_with_system(app: AppHandle, wanted: bool) -> Result<bool, AppError> {
    autostart::switch(&app, wanted)
        .map_err(|error| AppError::new(ErrorCode::Folder, format!("This could not be changed: {error}")))?;
    Ok(autostart::is_on(&app))
}

pub(crate) fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let shown = window.show().and_then(|()| window.unminimize()).and_then(|()| window.set_focus());
        if let Err(error) = shown {
            tracing::warn!(%error, "the window could not be brought to the front");
        }
    }
}
