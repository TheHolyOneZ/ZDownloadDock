use std::sync::Arc;

use serde::Serialize;
use serde_json::{Value, json};
use zdd_app::{AppError, AppResult, Engine, ErrorCode};

use crate::protocol::{Call, Hello};

pub trait Front: Send + Sync + 'static {
    fn show(&self) -> bool;
    fn has_window(&self) -> bool;
}

pub struct NoWindow;

impl Front for NoWindow {
    fn show(&self) -> bool {
        false
    }

    fn has_window(&self) -> bool {
        false
    }
}

fn value(of: impl Serialize) -> AppResult<Value> {
    serde_json::to_value(of).map_err(|error| AppError::new(ErrorCode::NotPossibleNow, error.to_string()))
}

pub async fn answer(engine: &Arc<Engine>, front: &dyn Front, call: Call) -> AppResult<Value> {
    match call {
        Call::Hello { browser } => {
            if browser {
                engine.seen_by_a_browser();
            }
            value(Hello {
                name: "ZDownloadDock".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                window: front.has_window(),
            })
        }
        Call::Watch => value(true),
        Call::Show => Ok(json!({ "shown": front.show() })),
        Call::Token { renew } => value(engine.api_token(renew).await?),
        Call::TakeOver { link, expected, wishes, hold } => {
            value(engine.take_over(&link, &expected, &wishes, hold).await?)
        }
        other => {
            let engine = Arc::clone(engine);
            tokio::task::spawn_blocking(move || direct(&engine, other))
                .await
                .unwrap_or_else(|error| Err(AppError::new(ErrorCode::NotPossibleNow, error.to_string())))
        }
    }
}

fn direct(engine: &Arc<Engine>, call: Call) -> AppResult<Value> {
    match call {
        Call::List => value(engine.snapshot()?.downloads),
        Call::Get { id } => {
            let found = engine.snapshot()?.downloads.into_iter().find(|download| download.id == id);
            let download =
                found.ok_or_else(|| AppError::new(ErrorCode::NotFound, format!("There is no download {id}.")))?;
            Ok(json!({ "download": download, "details": engine.details(id)? }))
        }
        Call::Add { links, wishes } => value(engine.add_links_with(&links, &wishes)?),
        Call::Begin { id } => value(engine.let_go(id)?),
        Call::Pause { ids } => value(engine.pause(&ids)?),
        Call::Resume { ids } => value(engine.resume(&ids)?),
        Call::Remove { ids, with_files } => value(engine.remove(&ids, with_files)?),
        Call::Categories => value(engine.order()?.categories),
        Call::Hello { .. } | Call::Show | Call::Watch | Call::Token { .. } | Call::TakeOver { .. } => Ok(Value::Null),
    }
}
