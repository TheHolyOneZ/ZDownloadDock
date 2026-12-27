use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use zdd_app::{AppError, AppEvent, Engine, ErrorCode};
use zdd_core::{ExtractionState, Status};

use crate::Backend;

const COUNTDOWN: u32 = 60;
const QUIT_PATIENCE: Duration = Duration::from_secs(6);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum AfterAll {
    #[default]
    Nothing,
    Quit,
    Sleep,
    ShutDown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, specta::Type, Event)]
pub struct AfterAllChanged {
    pub what: AfterAll,
    pub seconds: Option<u32>,
}

#[derive(Default)]
struct Plan {
    what: AfterAll,
    round: u64,
    counting: bool,
}

#[derive(Default)]
pub struct After(Mutex<Plan>);

impl After {
    fn plan(&self) -> MutexGuard<'_, Plan> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn what(&self) -> AfterAll {
        self.plan().what
    }
}

fn tell(app: &AppHandle, what: AfterAll, seconds: Option<u32>) {
    if let Err(error) = (AfterAllChanged { what, seconds }).emit(app) {
        tracing::warn!(%error, "the window does not know what happens at the end");
    }
}

fn busy(engine: &Engine) -> bool {
    let Ok(now) = engine.snapshot() else { return true };
    let downloads = now.downloads.iter().any(|one| one.status.can_pause() || one.status == Status::Verifying);
    let archives =
        now.extractions.iter().any(|one| matches!(one.state, ExtractionState::Running | ExtractionState::Queued));
    downloads || archives
}

pub fn choose(app: &AppHandle, what: AfterAll) -> Result<(), AppError> {
    if what != AfterAll::Nothing && !busy(app.state::<Backend>().engine()?) {
        return Err(AppError::new(ErrorCode::NotPossibleNow, "Nothing is running right now."));
    }
    let after = app.state::<After>();
    {
        let mut plan = after.plan();
        plan.what = what;
        plan.round += 1;
        plan.counting = false;
    }
    tell(app, what, None);
    Ok(())
}

pub fn hear(app: &AppHandle, event: &AppEvent) {
    let ending = matches!(event, AppEvent::Changed { .. } | AppEvent::Removed { .. } | AppEvent::Extraction { .. });
    let after = app.state::<After>();
    if !ending || after.what() == AfterAll::Nothing {
        return;
    }
    let backend = app.state::<Backend>();
    let Ok(engine) = backend.engine() else { return };
    let busy = busy(engine);
    let mut plan = after.plan();
    if busy {
        if std::mem::take(&mut plan.counting) {
            plan.round += 1;
            tell(app, plan.what, None);
        }
        return;
    }
    if plan.counting {
        return;
    }
    plan.counting = true;
    plan.round += 1;
    let (round, what) = (plan.round, plan.what);
    drop(plan);
    tell(app, what, Some(COUNTDOWN));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(COUNTDOWN.into())).await;
        let due = {
            let after = app.state::<After>();
            let plan = after.plan();
            plan.round == round && plan.counting
        };
        if due {
            leave(&app, what).await;
        }
    });
}

async fn leave(app: &AppHandle, what: AfterAll) {
    *app.state::<After>().plan() = Plan::default();
    tell(app, AfterAll::Nothing, None);
    if what == AfterAll::ShutDown
        && let Ok(engine) = app.state::<Backend>().engine().cloned()
    {
        engine.quit(QUIT_PATIENCE).await;
    }
    let result = match what {
        AfterAll::Nothing => Ok(()),
        AfterAll::Quit => {
            app.exit(0);
            Ok(())
        }
        AfterAll::Sleep => tokio::task::spawn_blocking(system::sleep).await.unwrap_or_else(|e| Err(e.to_string())),
        AfterAll::ShutDown => {
            tokio::task::spawn_blocking(system::shut_down).await.unwrap_or_else(|e| Err(e.to_string()))
        }
    };
    if let Err(error) = result {
        tracing::warn!(error, ?what, "the computer did not follow");
    }
    if what == AfterAll::ShutDown {
        app.exit(0);
    }
}

#[cfg(target_os = "linux")]
mod system {
    use zbus::{Connection, block_on};

    fn ask(method: &str) -> Result<(), String> {
        let bus = block_on(Connection::system()).map_err(|error| error.to_string())?;
        let answer = block_on(bus.call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            method,
            &false,
        ));
        answer.map(|_| ()).map_err(|error| error.to_string())
    }

    pub fn sleep() -> Result<(), String> {
        ask("Suspend")
    }

    pub fn shut_down() -> Result<(), String> {
        ask("PowerOff")
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::System::Power::SetSuspendState;

    pub fn sleep() -> Result<(), String> {
        if unsafe { SetSuspendState(false, false, false) } { Ok(()) } else { Err("Windows did not allow it".into()) }
    }

    pub fn shut_down() -> Result<(), String> {
        let root = std::env::var_os("SystemRoot").ok_or("the Windows folder is unknown")?;
        let program = std::path::Path::new(&root).join("System32").join("shutdown.exe");
        std::process::Command::new(program)
            .args(["/s", "/t", "5"])
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}
