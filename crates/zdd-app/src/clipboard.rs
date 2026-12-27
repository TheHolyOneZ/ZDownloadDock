use std::path::Path;
use std::sync::Arc;

use zdd_core::{ClipboardWatch, DownloadKind, FileKind};

use crate::AppResult;
use crate::engine::{AppEvent, Engine};
use crate::links::{Link, read_links, without_password};
use crate::order::Wishes;

const LONGEST: usize = 200_000;
const PAGES: [&str; 5] = ["html", "htm", "json", "xml", "md"];

fn leads_to_a_file(link: &Link) -> bool {
    if link.kind() != DownloadKind::Http {
        return true;
    }
    let Some(last) = link.url.path_segments().and_then(|mut parts| parts.next_back()) else { return false };
    let ending = Path::new(last).extension().map(|ending| ending.to_string_lossy().to_lowercase()).unwrap_or_default();
    !PAGES.contains(&ending.as_str()) && (ending == "torrent" || FileKind::of(last) != FileKind::Other)
}

impl Engine {
    pub fn see_clipboard(self: &Arc<Self>, text: &str) -> AppResult<()> {
        if text.len() > LONGEST {
            return Ok(());
        }
        let (watch, ask) = {
            let settings = self.store().settings()?;
            (settings.clipboard, settings.ask_folder)
        };
        if watch == ClipboardWatch::Off {
            return Ok(());
        }
        let (links, rejected) = read_links(text);
        if links.is_empty() || !rejected.is_empty() || !links.iter().all(leads_to_a_file) {
            return Ok(());
        }
        let fresh = {
            let store = self.store();
            let mut fresh = Vec::new();
            for link in links {
                let shown = without_password(link.url.as_str());
                if store.find_by_url(link.url.as_str())?.is_empty() && !fresh.contains(&shown) {
                    fresh.push(shown);
                }
            }
            fresh
        };
        if fresh.is_empty() {
            return Ok(());
        }
        if watch == ClipboardWatch::Ask {
            self.emit(AppEvent::Caught { links: fresh });
            return Ok(());
        }
        let added = self.add_links_with(text, &Wishes { ask, ..Wishes::default() })?.downloads;
        if let Some(first) = added.first().filter(|_| !ask) {
            let title = if added.len() == 1 {
                format!("Added {}", first.name)
            } else {
                format!("Added {} downloads", added.len())
            };
            self.emit(AppEvent::Notice { title, detail: "From the clipboard".into() });
        }
        Ok(())
    }
}
