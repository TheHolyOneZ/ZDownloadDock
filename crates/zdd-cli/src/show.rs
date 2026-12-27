use zdd_core::{Download, Status};

const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
const NAME: usize = 48;

pub fn bytes(amount: i64) -> String {
    let mut value = amount.max(0) as f64;
    let mut unit = 0;
    while value >= 999.5 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 { format!("{value:.0} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

fn share(download: &Download) -> String {
    if matches!(download.status, Status::Completed | Status::Seeding) {
        return "100%".into();
    }
    match download.total_bytes {
        Some(total) if total > 0 => format!("{}%", (download.done_bytes * 100 / total).min(99)),
        _ => String::new(),
    }
}

fn shortened(name: &str) -> String {
    if name.chars().count() <= NAME {
        return name.to_owned();
    }
    name.chars().take(NAME - 1).chain(['…']).collect()
}

pub fn table(downloads: &[Download]) {
    if downloads.is_empty() {
        println!("The list is empty.");
        return;
    }
    for download in downloads {
        let size = download.total_bytes.map(bytes).unwrap_or_default();
        let detail = download.failure.as_ref().map(|failure| failure.detail.as_str()).unwrap_or_default();
        let line = format!(
            "{:>5}  {:<10}  {:>4}  {:>9}  {:<NAME$}  {detail}",
            download.id.0,
            download.status.as_str(),
            share(download),
            size,
            shortened(&download.name)
        );
        println!("{}", line.trim_end());
    }
}

pub fn ending(download: &Download) {
    let path = std::path::Path::new(&download.directory).join(&download.name);
    match &download.failure {
        Some(failure) => eprintln!("Failed: {} ({})", download.name, failure.detail),
        None => println!("Done: {}", path.display()),
    }
}
