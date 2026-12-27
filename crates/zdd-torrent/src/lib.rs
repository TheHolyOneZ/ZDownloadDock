mod ffi;

use std::sync::Arc;

use cxx::UniquePtr;
use zdd_libtorrent_sys as _;

pub use ffi::raw::{FileRow, PeerRow, Preview, StatusRow, TrackerRow, Tuning};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentError(pub String);

impl std::fmt::Display for TorrentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TorrentError {}

impl From<cxx::Exception> for TorrentError {
    fn from(error: cxx::Exception) -> Self {
        Self(error.what().to_owned())
    }
}

pub type Result<T> = std::result::Result<T, TorrentError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    CheckingFiles,
    FindingFiles,
    Downloading,
    Finished,
    Seeding,
    CheckingResume,
}

impl StatusRow {
    pub fn phase(&self) -> Phase {
        match self.state {
            1 => Phase::CheckingFiles,
            2 => Phase::FindingFiles,
            4 => Phase::Finished,
            5 => Phase::Seeding,
            7 => Phase::CheckingResume,
            _ => Phase::Downloading,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    FilesKnown { hash: String },
    Finished { hash: String },
    Failed { hash: String, reason: String },
    Saved { hash: String, data: Vec<u8> },
    NothingToSave { hash: String },
    Removed { hash: String },
}

struct Inner(UniquePtr<ffi::raw::Session>);

unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

#[derive(Clone)]
pub struct Session(Arc<Inner>);

pub struct Source<'a> {
    pub magnet: &'a str,
    pub torrent: &'a [u8],
    pub resume: &'a [u8],
    pub folder: &'a str,
    pub priorities: &'a [u8],
    pub root: &'a str,
}

pub fn inspect(torrent: &[u8]) -> Result<Preview> {
    Ok(ffi::raw::inspect(torrent)?)
}

pub fn read_magnet(uri: &str) -> Result<Preview> {
    Ok(ffi::raw::magnet_hash(uri)?)
}

impl Session {
    pub fn open(state: &[u8], tuning: &Tuning) -> Result<Self> {
        Ok(Self(Arc::new(Inner(ffi::raw::open_session(state, tuning)?))))
    }

    fn inner(&self) -> &ffi::raw::Session {
        &self.0.0
    }

    pub fn tune(&self, tuning: &Tuning) -> Result<()> {
        Ok(self.inner().tune(tuning)?)
    }

    pub fn add(&self, source: &Source<'_>) -> Result<String> {
        Ok(self.inner().add(
            source.magnet,
            source.torrent,
            source.resume,
            source.folder,
            source.priorities,
            source.root,
        )?)
    }

    pub fn begin(&self, hash: &str, folder: &str, priorities: &[u8], root: &str) -> Result<()> {
        Ok(self.inner().begin(hash, folder, priorities, root)?)
    }

    pub fn pause(&self, hash: &str) -> Result<()> {
        Ok(self.inner().pause(hash)?)
    }

    pub fn resume(&self, hash: &str) -> Result<()> {
        Ok(self.inner().resume(hash)?)
    }

    pub fn remove(&self, hash: &str, files: bool) -> Result<()> {
        Ok(self.inner().remove(hash, files)?)
    }

    pub fn recheck(&self, hash: &str) -> Result<()> {
        Ok(self.inner().recheck(hash)?)
    }

    pub fn announce(&self, hash: &str) -> Result<()> {
        Ok(self.inner().announce(hash)?)
    }

    pub fn limit(&self, hash: &str, down: i32, up: i32) -> Result<()> {
        Ok(self.inner().limit(hash, down, up)?)
    }

    pub fn sequential(&self, hash: &str, on: bool) -> Result<()> {
        Ok(self.inner().sequential(hash, on)?)
    }

    pub fn choose(&self, hash: &str, priorities: &[u8]) -> Result<()> {
        Ok(self.inner().choose(hash, priorities)?)
    }

    pub fn set_trackers(&self, hash: &str, urls: &[String]) -> Result<()> {
        Ok(self.inner().trackers_set(hash, urls)?)
    }

    pub fn add_peer(&self, hash: &str, address: &str, port: u16) -> Result<()> {
        Ok(self.inner().peer_add(hash, address, port)?)
    }

    pub fn files(&self, hash: &str) -> Result<Vec<FileRow>> {
        Ok(self.inner().files(hash)?)
    }

    pub fn peers(&self, hash: &str) -> Result<Vec<PeerRow>> {
        Ok(self.inner().peers(hash)?)
    }

    pub fn trackers(&self, hash: &str) -> Result<Vec<TrackerRow>> {
        Ok(self.inner().trackers(hash)?)
    }

    pub fn pieces(&self, hash: &str) -> Result<Vec<u8>> {
        Ok(self.inner().pieces(hash)?)
    }

    pub fn statuses(&self) -> Vec<StatusRow> {
        self.inner().statuses()
    }

    pub fn save(&self, hash: &str) -> Result<()> {
        Ok(self.inner().save(hash)?)
    }

    pub fn state(&self) -> Vec<u8> {
        self.inner().state()
    }

    pub fn port(&self) -> u16 {
        self.inner().port()
    }

    pub fn events(&self, wait: std::time::Duration) -> Vec<Event> {
        let wait = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX);
        self.inner()
            .events(wait)
            .into_iter()
            .filter_map(|event| {
                let hash = event.hash;
                Some(match event.kind {
                    1 => Event::FilesKnown { hash },
                    2 => Event::Finished { hash },
                    3 => Event::Failed { hash, reason: event.text },
                    4 => Event::Saved { hash, data: event.data },
                    5 => Event::Removed { hash },
                    6 => Event::NothingToSave { hash },
                    _ => return None,
                })
            })
            .collect()
    }
}
