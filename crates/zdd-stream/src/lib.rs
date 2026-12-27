mod dash;
mod hls;
mod mp4;

use std::future::Future;

use aes::Aes128;
use cbc::Decryptor;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit};
use url::Url;

pub use mp4::{Shape, join, merge, shape_of};

const MOST_PARTS: usize = 200_000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StreamError {
    #[error("{0}")]
    Network(String),
    #[error("This is not a video stream.")]
    NotAStream,
    #[error("This stream is protected (DRM). It can only be watched, not downloaded.")]
    Protected,
    #[error("This is a live stream. It can be downloaded when it has ended.")]
    Live,
    #[error("This kind of stream does not work yet: {0}")]
    Unknown(&'static str),
    #[error("The file could not be written: {0}")]
    Disk(String),
    #[error("Picture and sound do not fit together.")]
    Unmergeable,
    #[error("A part of the stream could not be decrypted.")]
    WrongKey,
}

pub type StreamResult<T> = Result<T, StreamError>;

impl From<std::io::Error> for StreamError {
    fn from(error: std::io::Error) -> Self {
        Self::Disk(error.to_string())
    }
}

pub trait Fetch: Sync {
    fn get(&self, url: &Url) -> impl Future<Output = Result<(Url, Vec<u8>), String>> + Send;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Quality {
    pub id: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bandwidth: Option<u64>,
    pub fps: Option<f64>,
    pub codecs: String,
    pub sounds: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sound {
    pub id: String,
    pub name: String,
    pub language: Option<String>,
    pub group: String,
    pub usual: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub qualities: Vec<Quality>,
    pub sounds: Vec<Sound>,
    pub seconds: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choice {
    pub quality: Option<String>,
    pub sound: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub link: Url,
    pub iv: [u8; 16],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub link: Url,
    pub range: Option<(u64, u64)>,
    pub seconds: f64,
    pub key: Option<Key>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub parts: Vec<Part>,
    pub has_head: bool,
    pub whole_file: bool,
}

impl Track {
    pub fn seconds(&self) -> f64 {
        self.parts.iter().map(|part| part.seconds).sum()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub tracks: Vec<Track>,
    pub bandwidth: Option<u64>,
}

#[derive(Debug, Clone)]
enum Source {
    Hls(hls::Master),
    Dash(dash::Manifest),
}

#[derive(Debug, Clone)]
pub struct Opened {
    pub menu: Menu,
    source: Source,
}

pub fn looks_like_stream(link: &Url) -> bool {
    let path = link.path().to_lowercase();
    matches!(link.scheme(), "http" | "https") && [".m3u8", ".mpd"].iter().any(|ending| path.ends_with(ending))
}

pub fn open(link: &Url, body: &[u8]) -> StreamResult<Opened> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with("#EXTM3U") {
        let master = hls::open(link, text)?;
        return Ok(Opened { menu: master.menu(), source: Source::Hls(master) });
    }
    if text.contains("<MPD") {
        let manifest = dash::open(link, text)?;
        return Ok(Opened { menu: manifest.menu(), source: Source::Dash(manifest) });
    }
    Err(StreamError::NotAStream)
}

pub fn best<'a>(qualities: &'a [Quality], wanted: Option<&str>) -> Option<&'a Quality> {
    let rank = |quality: &Quality| (quality.height.unwrap_or(0), quality.bandwidth.unwrap_or(0));
    let exact = qualities.iter().find(|quality| Some(quality.id.as_str()) == wanted);
    let height = wanted.and_then(|id| id.split('p').next()?.parse::<u32>().ok());
    let near = || {
        let fits = qualities.iter().filter(|quality| height.is_some() && quality.height <= height);
        fits.max_by_key(|quality| rank(quality))
    };
    exact.or_else(near).or_else(|| qualities.iter().max_by_key(|quality| rank(quality)))
}

fn chosen_sound<'a>(sounds: &'a [Sound], group: Option<&str>, wanted: Option<&str>) -> Option<&'a Sound> {
    let of_group = || sounds.iter().filter(|sound| Some(sound.group.as_str()) == group);
    let by_id = of_group().find(|sound| Some(sound.id.as_str()) == wanted);
    let same_name = || {
        let name = &sounds.iter().find(|sound| Some(sound.id.as_str()) == wanted)?.name;
        of_group().find(|sound| sound.name == *name)
    };
    by_id.or_else(same_name).or_else(|| of_group().find(|sound| sound.usual)).or_else(|| of_group().next())
}

pub async fn plan(opened: &Opened, choice: &Choice, fetch: &impl Fetch) -> StreamResult<Plan> {
    let plan = match &opened.source {
        Source::Hls(master) => hls::plan(master, choice, fetch).await?,
        Source::Dash(manifest) => dash::plan(manifest, choice)?,
    };
    if plan.tracks.is_empty() || plan.tracks.iter().any(|track| track.parts.is_empty()) {
        return Err(StreamError::NotAStream);
    }
    if plan.tracks.iter().map(|track| track.parts.len()).sum::<usize>() > MOST_PARTS {
        return Err(StreamError::Unknown("it has too many parts"));
    }
    Ok(plan)
}

pub fn unlock(data: &mut Vec<u8>, key: &[u8], iv: &[u8; 16]) -> StreamResult<()> {
    let key: [u8; 16] = key.try_into().map_err(|_| StreamError::WrongKey)?;
    let decryptor = Decryptor::<Aes128>::new(&key.into(), iv.into());
    let length = decryptor.decrypt_padded::<Pkcs7>(data).map_err(|_| StreamError::WrongKey)?.len();
    data.truncate(length);
    Ok(())
}
