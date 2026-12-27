use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::EnvFilter;

const KEPT_DAYS: usize = 7;

pub struct LogGuard(#[allow(dead_code)] WorkerGuard);

pub fn start(directory: &Path) -> Option<LogGuard> {
    let files = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("zdownloaddock")
        .filename_suffix("log")
        .max_log_files(KEPT_DAYS)
        .build(directory)
        .map_err(|error| eprintln!("no log file: {error}"))
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(files);
    let filter = EnvFilter::try_from_env("ZDD_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(writer).try_init().ok()?;
    Some(LogGuard(guard))
}
