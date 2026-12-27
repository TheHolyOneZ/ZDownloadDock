mod doctor;
mod show;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};
use zdd_api::{Call, Client, ClientError, Front, HttpApi, NoWindow, data_folder, host, serve};
use zdd_app::{Added, AppEvent, Engine, Setup, Wishes};
use zdd_core::{Category, Download, DownloadId, Status};
use zdd_http::RelayLine;
use zdd_relay::{RelayServer, RelaySetup};

const QUIT_PATIENCE: Duration = Duration::from_secs(5);

#[derive(Parser)]
#[command(name = "zdd", version, about = "Controls ZDownloadDock from the command line")]
struct Arguments {
    #[arg(long, global = true, value_name = "FOLDER", help = "Use another data folder")]
    data: Option<PathBuf>,
    #[command(subcommand)]
    order: Order,
}

#[derive(Subcommand)]
enum Order {
    #[command(about = "Add links, magnets included")]
    Add(Add),
    #[command(about = "Show the downloads")]
    List {
        #[arg(long, help = "Only what is not finished")]
        open: bool,
        #[arg(long, help = "Write JSON")]
        json: bool,
    },
    #[command(about = "Pause downloads, or all of them")]
    Pause(Which),
    #[command(about = "Resume downloads, or all of them")]
    Resume(Which),
    #[command(about = "Take downloads out of the list")]
    Remove {
        #[arg(required = true, value_name = "NUMBER")]
        ids: Vec<i64>,
        #[arg(long, help = "Move finished files to the trash too")]
        files: bool,
    },
    #[command(about = "Write every change as one line of JSON")]
    Watch,
    #[command(about = "Bring the window to the front")]
    Show,
    #[command(about = "Show the token for the local API")]
    Token {
        #[arg(long, help = "Make a new one, the old one stops working")]
        renew: bool,
    },
    #[command(about = "Run without a window until Ctrl+C")]
    Serve,
    #[command(about = "Run a relay on a server of yours, so one download can use several networks at once")]
    Relay(RelayWish),
    #[command(about = "Check that everything works on this computer")]
    Doctor {
        #[arg(long, help = "Also download, bind, verify and extract test files, without using the internet")]
        self_test: bool,
    },
}

#[derive(Args)]
struct Add {
    #[arg(required = true, value_name = "LINK")]
    links: Vec<String>,
    #[arg(long, value_name = "FOLDER", help = "Save here")]
    folder: Option<PathBuf>,
    #[arg(long, value_name = "NAME", help = "Put it into this category")]
    category: Option<String>,
    #[arg(long, value_name = "TAG", help = "Tag it, can be used several times")]
    tag: Vec<String>,
    #[arg(long, help = "Do not start yet")]
    later: bool,
    #[arg(long, help = "Wait until everything has ended")]
    wait: bool,
}

#[derive(Args)]
struct RelayWish {
    #[arg(long, value_name = "NAME", help = "Name or address under which your computer reaches this server")]
    host: String,
    #[arg(long, default_value_t = 8991, help = "Port to listen on")]
    port: u16,
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u8).range(1..=32), help = "Downloads at the same time")]
    downloads: u8,
    #[arg(long, default_value_t = 128, value_parser = clap::value_parser!(u32).range(16..=2048), value_name = "MB", help = "Memory for each download")]
    memory: u32,
    #[arg(long, help = "Also fetch from the private network of this server")]
    allow_private: bool,
    #[arg(long, help = "Make a new line, the old one stops working")]
    renew: bool,
}

#[derive(Args)]
struct Which {
    #[arg(value_name = "NUMBER", required_unless_present = "all")]
    ids: Vec<i64>,
    #[arg(long, conflicts_with = "ids")]
    all: bool,
}

fn main() -> ExitCode {
    if let Some(ended) = zdd_archive::serve_if_asked() {
        return ended;
    }
    let browser = host::asked_by_a_browser(std::env::args().skip(1));
    if browser {
        let Some(data) = data_folder() else { return ExitCode::FAILURE };
        return if host::run(&data).is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let arguments = Arguments::parse();
    let Some(data) = arguments.data.or_else(data_folder) else {
        eprintln!("The folder of this user was not found.");
        return ExitCode::FAILURE;
    };
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(follow(arguments.order, data)) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

type Outcome = Result<ExitCode, Box<dyn std::error::Error>>;

async fn follow(order: Order, data: PathBuf) -> Outcome {
    match order {
        Order::Doctor { self_test } => return Ok(doctor::examine(&data, self_test).await),
        Order::Serve => return run_alone(data).await,
        Order::Relay(wish) => return run_relay(wish, &data).await,
        Order::Add(add) => return add_links(add, &data).await,
        Order::Show => {
            let mut client = Client::connect_or_start(&data).await?;
            client.ask::<serde_json::Value>(Call::Show).await?;
        }
        Order::Token { renew } => {
            let token: String = Client::connect(&data).await?.ask(Call::Token { renew }).await?;
            println!("{token}");
        }
        Order::List { open, json } => {
            let mut all: Vec<Download> = Client::connect(&data).await?.ask(Call::List).await?;
            all.retain(|download| !open || !matches!(download.status, Status::Completed | Status::Seeding));
            if json {
                println!("{}", serde_json::to_string_pretty(&all)?);
            } else {
                show::table(&all);
            }
        }
        Order::Pause(which) => {
            let mut client = Client::connect(&data).await?;
            let ids = chosen(&mut client, which, Status::can_pause).await?;
            client.ask::<serde_json::Value>(Call::Pause { ids }).await?;
        }
        Order::Resume(which) => {
            let mut client = Client::connect(&data).await?;
            let ids = chosen(&mut client, which, |status| status == Status::Paused).await?;
            client.ask::<serde_json::Value>(Call::Resume { ids }).await?;
        }
        Order::Remove { ids, files } => {
            let ids = ids.into_iter().map(DownloadId).collect();
            let mut client = Client::connect(&data).await?;
            client.ask::<serde_json::Value>(Call::Remove { ids, with_files: files }).await?;
        }
        Order::Watch => {
            let mut client = Client::connect(&data).await?;
            client.ask::<bool>(Call::Watch).await?;
            loop {
                if let Some(event) = client.event().await?
                    && writeln!(std::io::stdout(), "{}", serde_json::to_string(&event)?).is_err()
                {
                    break;
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

async fn run_relay(wish: RelayWish, data: &std::path::Path) -> Outcome {
    let mut setup = RelaySetup::new(data.join("relay"), (std::net::Ipv6Addr::UNSPECIFIED, wish.port).into());
    setup.sessions = wish.downloads.into();
    setup.window = u64::from(wish.memory) * 1024 * 1024;
    setup.only_public = !wish.allow_private;
    setup.renew = wish.renew;
    let relay = match RelayServer::start(setup.clone()).await {
        Ok(relay) => relay,
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => return Err(Box::new(error)),
        Err(_) => {
            setup.listen = (std::net::Ipv4Addr::UNSPECIFIED, wish.port).into();
            RelayServer::start(setup).await?
        }
    };
    let line = relay.line(&wish.host).text();
    if RelayLine::parse(&line).is_none() {
        return Err(format!("“{}” is not a name or an address. Leave out https:// and the port.", wish.host).into());
    }
    println!("The relay listens on port {}. Allow this port in the firewall of the server.", relay.address.port());
    println!("Paste this line into ZDownloadDock under Settings, Network. Whoever has it can use your relay:\n");
    println!("{line}\n");
    tokio::signal::ctrl_c().await?;
    Ok(ExitCode::SUCCESS)
}

async fn chosen(
    client: &mut Client,
    which: Which,
    fits: impl Fn(Status) -> bool,
) -> Result<Vec<DownloadId>, ClientError> {
    if !which.all {
        return Ok(which.ids.into_iter().map(DownloadId).collect());
    }
    let all: Vec<Download> = client.ask(Call::List).await?;
    Ok(all.into_iter().filter(|download| fits(download.status)).map(|download| download.id).collect())
}

async fn add_links(add: Add, data: &std::path::Path) -> Outcome {
    let mut client = Client::connect_or_start(data).await?;
    let category = match add.category {
        None => None,
        Some(name) => {
            let known: Vec<Category> = client.ask(Call::Categories).await?;
            let found = known.iter().find(|category| category.plan.name.to_lowercase() == name.to_lowercase());
            Some(found.ok_or_else(|| format!("There is no category “{name}”."))?.id)
        }
    };
    let folder = add.folder.map(std::path::absolute).transpose()?;
    let wishes = Wishes {
        folder: folder.map(|folder| folder.to_string_lossy().into_owned()),
        category,
        tags: add.tag,
        paused: add.later,
        headers: Vec::new(),
        ..Wishes::default()
    };
    if add.wait {
        client.ask::<bool>(Call::Watch).await?;
    }
    let added: Added = client.ask(Call::Add { links: add.links.join("\n"), wishes }).await?;
    for one in &added.rejected {
        eprintln!("Not added: {} ({})", one.text, one.reason);
    }
    for id in &added.already_there {
        eprintln!("Already in the list: {id}");
    }
    for download in &added.downloads {
        println!("{}  {}", download.id, download.name);
    }
    let mut ids: Vec<DownloadId> = added.downloads.iter().map(|download| download.id).collect();
    ids.extend(added.already_there);
    let good = if add.wait { wait_for(&mut client, ids).await? } else { true };
    Ok(if good && added.rejected.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

async fn wait_for(client: &mut Client, mut ids: Vec<DownloadId>) -> Result<bool, ClientError> {
    let mut good = true;
    let mut settle = |ids: &mut Vec<DownloadId>, downloads: &[Download]| {
        for download in downloads.iter().filter(|one| ids.contains(&one.id)).collect::<Vec<_>>() {
            let done = matches!(download.status, Status::Completed | Status::Seeding);
            if done || download.status == Status::Failed {
                good &= done;
                show::ending(download);
                ids.retain(|id| *id != download.id);
            }
        }
    };
    let all: Vec<Download> = client.ask(Call::List).await?;
    settle(&mut ids, &all);
    while !ids.is_empty() {
        match client.event().await? {
            Some(AppEvent::Changed { downloads }) => settle(&mut ids, &downloads),
            Some(AppEvent::Removed { ids: gone }) => ids.retain(|id| !gone.contains(id)),
            None => {
                let all: Vec<Download> = client.ask(Call::List).await?;
                settle(&mut ids, &all);
            }
            Some(_) => {}
        }
    }
    Ok(good)
}

async fn run_alone(data: PathBuf) -> Outcome {
    let filter = tracing_subscriber::EnvFilter::try_from_env("ZDD_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).try_init();
    let folders = directories::UserDirs::new().ok_or("The folder of this user was not found.")?;
    let home = folders.home_dir().to_owned();
    let downloads = folders.download_dir().map_or_else(|| home.join("Downloads"), ToOwned::to_owned);
    let engine = Arc::new(Engine::open(Setup::new(data.clone(), downloads).with_system_access(&home))?);
    let front: Arc<dyn Front> = Arc::new(NoWindow);
    let served = serve(Arc::clone(&engine), Arc::clone(&front), &data)?;
    let mut api = HttpApi::default();
    if let Err(error) = api.follow(&engine, &front, &engine.settings()?.api).await {
        eprintln!("The local API could not be opened: {error}");
    }
    let work = tokio::spawn(Arc::clone(&engine).work());
    println!("ZDownloadDock runs without a window. Ctrl+C ends it.");
    until_told_to_stop().await;
    engine.quit(QUIT_PATIENCE).await;
    work.abort();
    drop((served, api));
    Ok(ExitCode::SUCCESS)
}

#[cfg(unix)]
async fn until_told_to_stop() {
    use tokio::signal::unix::{SignalKind, signal};
    let Ok(mut asked) = signal(SignalKind::terminate()) else {
        let _ = tokio::signal::ctrl_c().await;
        return;
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = asked.recv() => {}
    }
}

#[cfg(not(unix))]
async fn until_told_to_stop() {
    let _ = tokio::signal::ctrl_c().await;
}
