use std::fs;
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use zdd_api::{Client, data_folder};
use zdd_app::{Engine, NetworkState, Setup};
use zdd_core::{ArchiveSettings, Download, ExtractionState, Settings, Status};

const SIZE: usize = 12_000_000;
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Report {
    problems: u32,
}

impl Report {
    fn good(&self, what: &str, detail: impl std::fmt::Display) {
        println!("  ok       {what}: {detail}");
    }

    fn note(&self, what: &str, detail: impl std::fmt::Display) {
        println!("  note     {what}: {detail}");
    }

    fn bad(&mut self, what: &str, detail: impl std::fmt::Display) {
        self.problems += 1;
        println!("  PROBLEM  {what}: {detail}");
    }

    fn check(&mut self, what: &str, result: Result<String, String>) {
        match result {
            Ok(detail) => self.good(what, detail),
            Err(detail) => self.bad(what, detail),
        }
    }
}

pub async fn examine(data: &Path, self_test: bool) -> ExitCode {
    let mut report = Report::default();
    println!("ZDownloadDock {} on {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    println!();
    println!("This computer");
    report.good("Data folder", data.display());
    if data_folder().is_none() {
        report.bad("User", "the folder of this user was not found");
    }
    match Client::connect(data).await {
        Ok(_) => report.good("App", "running"),
        Err(error) => report.note("App", error),
    }
    vault(&mut report);
    let scratch = match tempfile::tempdir() {
        Ok(scratch) => scratch,
        Err(error) => {
            report.bad("Temporary folder", error);
            return ExitCode::FAILURE;
        }
    };
    let engine = match open(scratch.path()) {
        Ok(engine) => engine,
        Err(error) => {
            report.bad("Engine", error);
            return ExitCode::FAILURE;
        }
    };
    let work = tokio::spawn(Arc::clone(&engine).work());
    networks(&mut report, &engine).await;
    if self_test {
        println!();
        println!("Self-test, without the internet");
        let zip = archive().map_err(|error| error.to_string());
        let tested = match zip {
            Ok(zip) => downloads(&mut report, &engine, scratch.path(), zip).await,
            Err(error) => Err(error),
        };
        if let Err(error) = tested {
            report.bad("Self-test", error);
        }
    }
    engine.quit(Duration::from_secs(4)).await;
    work.abort();
    println!();
    if report.problems == 0 {
        println!("Everything works.");
        ExitCode::SUCCESS
    } else {
        println!("{} of these did not work.", report.problems);
        ExitCode::FAILURE
    }
}

fn vault(report: &mut Report) {
    use zdd_app::Vault;
    const KEY: &str = "doctor";
    let vault = zdd_app::SystemVault::default();
    let kept = vault.write(KEY, "test").and_then(|()| vault.read(KEY)).and_then(|found| {
        vault.forget(KEY)?;
        if found.as_deref() == Some("test") { Ok(()) } else { Err("it did not give the password back".into()) }
    });
    match kept {
        Ok(()) => report.good("Password store", "works"),
        Err(error) => {
            report.note("Password store", format!("not available, passwords last until the app closes ({error})"))
        }
    }
}

fn open(scratch: &Path) -> Result<Arc<Engine>, String> {
    let setup = Setup::new(scratch.join("data"), scratch.join("files"));
    let engine = Engine::open(setup).map_err(|error| error.to_string())?;
    let archives = ArchiveSettings { automatic: true, ..ArchiveSettings::default() };
    engine_with(engine, Settings { archives, retries: 1, ..Settings::default() })
}

fn engine_with(engine: Engine, settings: Settings) -> Result<Arc<Engine>, String> {
    let engine = Arc::new(engine);
    engine.save_settings(settings).map_err(|error| error.to_string())?;
    Ok(engine)
}

async fn networks(report: &mut Report, engine: &Engine) {
    let started = Instant::now();
    let found = loop {
        let networks = engine.snapshot().map(|snapshot| snapshot.networks.networks).unwrap_or_default();
        if !networks.is_empty() || started.elapsed() > Duration::from_secs(5) {
            break networks;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    if found.is_empty() {
        report.note("Networks", "none was found");
    }
    for network in found {
        let state = match network.state {
            NetworkState::Ready => "ready",
            NetworkState::Resting => "resting",
            NetworkState::NoInternet => "no way to the internet",
            NetworkState::Disconnected => "not connected",
        };
        let usual = if network.is_default { ", the usual one" } else { "" };
        report.good("Network", format!("{} is {state}{usual}", network.name));
        let address = network.address.as_deref().and_then(|text| text.parse::<IpAddr>().ok());
        if let (NetworkState::Ready, Some(address)) = (network.state, address) {
            let bound = std::net::UdpSocket::bind(SocketAddr::new(address, 0));
            report.check(
                "Own address",
                bound
                    .map(|_| format!("{} can be used for connections", network.name))
                    .map_err(|error| error.to_string()),
            );
        }
    }
}

fn content(at: usize) -> u8 {
    (at ^ (at >> 8) ^ (at >> 16)) as u8
}

fn archive() -> zip::result::ZipResult<Vec<u8>> {
    use zip::write::SimpleFileOptions;
    let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    let plain = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    writer.start_file("inside/hello.txt", plain)?;
    writer.write_all(b"hello")?;
    writer.start_file("inside/numbers.bin", plain)?;
    writer.write_all(&(0..200_000).map(content).collect::<Vec<_>>())?;
    Ok(writer.finish()?.into_inner())
}

async fn provide(list: Vec<(&'static str, Vec<u8>)>) -> io::Result<SocketAddr> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let list = Arc::new(list);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let list = Arc::clone(&list);
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                loop {
                    let (mut path, mut range) = (String::new(), None);
                    loop {
                        let mut line = String::new();
                        if stream.read_line(&mut line).await? == 0 {
                            return Ok::<_, io::Error>(());
                        }
                        let line = line.trim();
                        if path.is_empty() {
                            path = line.split(' ').nth(1).unwrap_or_default().trim_start_matches('/').to_owned();
                        } else if let Some(text) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            range = text.split_once('-').map(|(from, to)| (from.parse().unwrap_or(0), to.parse().ok()));
                        } else if line.is_empty() {
                            break;
                        }
                    }
                    let Some((_, data)) = list.iter().find(|(name, _)| *name == path) else {
                        stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await?;
                        continue;
                    };
                    let (from, to): (usize, Option<usize>) = range.unwrap_or((0, None));
                    let end = to.map_or(data.len(), |to| (to + 1).min(data.len()));
                    let part = data.get(from..end).unwrap_or_default();
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\n\r\n",
                        part.len(),
                        end.saturating_sub(1),
                        data.len()
                    );
                    stream.write_all(head.as_bytes()).await?;
                    stream.write_all(part).await?;
                }
            });
        }
    });
    Ok(address)
}

async fn until(what: &str, mut ready: impl FnMut() -> Result<bool, String>) -> Result<Duration, String> {
    let started = Instant::now();
    while !ready()? {
        if started.elapsed() > PATIENCE {
            return Err(format!("{what} took too long"));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(started.elapsed())
}

async fn downloads(report: &mut Report, engine: &Arc<Engine>, scratch: &Path, zip: Vec<u8>) -> Result<(), String> {
    let words = |error: &dyn std::fmt::Display| error.to_string();
    let numbers: Vec<u8> = (0..SIZE).map(content).collect();
    let server = provide(vec![("numbers.bin", numbers.clone()), ("files.zip", zip)]).await.map_err(|e| words(&e))?;
    let links = format!("http://{server}/numbers.bin http://{server}/files.zip");
    let added = engine.add_links(&links).map_err(|error| words(&error))?;
    let list = |engine: &Engine| engine.snapshot().map_err(|error| error.to_string());
    let took = until("The download", || {
        let all: Vec<Download> = list(engine)?.downloads;
        if let Some(failure) = all.iter().find_map(|one| one.failure.as_ref()) {
            return Err(format!("The download failed: {}", failure.detail));
        }
        Ok(all.len() == added.downloads.len() && all.iter().all(|one| one.status == Status::Completed))
    })
    .await;
    report.check("Download with several connections", took.map(|took| format!("12 MB in {} ms", took.as_millis())));
    let files = scratch.join("files");
    let same = fs::read(files.join("numbers.bin")).is_ok_and(|found| found == numbers);
    report.check("Content", if same { Ok("every byte is right".into()) } else { Err("the file is wrong".into()) });
    let unpacked = until("Extracting", || {
        let all = list(engine)?.extractions;
        match all.first() {
            Some(one) if one.state == ExtractionState::Failed => {
                Err(one.problem.as_ref().map_or("it failed".into(), |problem| problem.detail.clone()))
            }
            Some(one) => Ok(one.state == ExtractionState::Done),
            None => Ok(false),
        }
    })
    .await;
    let right = fs::read(files.join("inside/hello.txt")).is_ok_and(|text| text == b"hello");
    report.check(
        "Extraction in the locked process",
        unpacked.and_then(
            |took| if right { Ok(format!("{} ms", took.as_millis())) } else { Err("a file is missing".into()) },
        ),
    );
    let batch = engine.move_files(vec![added.downloads[0].id], scratch.join("moved").to_string_lossy().into_owned());
    let moved = batch.await.map_err(|error| words(&error))?;
    let there = scratch.join("moved/numbers.bin").exists();
    report.check("Moving a file", if there { Ok("works".into()) } else { Err(format!("{:?}", moved.problems)) });
    if let Some(batch) = moved.batch {
        let _ = engine.undo(batch).await;
        let back = files.join("numbers.bin").exists();
        report.check("Undo", if back { Ok("works".into()) } else { Err("the file did not come back".into()) });
    }
    Ok(())
}
