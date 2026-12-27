use std::collections::HashMap;

use url::Url;

use crate::{
    Choice, Fetch, Key, Menu, Part, Plan, Quality, Sound, StreamError, StreamResult, Track, best, chosen_sound,
};

const ONLY: &str = "only";

#[derive(Debug, Clone)]
pub(crate) struct Master {
    qualities: Vec<(Quality, Url)>,
    sounds: Vec<(Sound, Option<Url>)>,
    seconds: Option<f64>,
}

impl Master {
    pub(crate) fn menu(&self) -> Menu {
        Menu {
            qualities: self.qualities.iter().map(|(quality, _)| quality.clone()).collect(),
            sounds: self.sounds.iter().map(|(sound, _)| sound.clone()).collect(),
            seconds: self.seconds,
        }
    }
}

fn attributes(text: &str) -> HashMap<&str, &str> {
    let mut found = HashMap::new();
    let mut rest = text;
    while let Some((name, after)) = rest.split_once('=') {
        let (value, next) = if let Some(quoted) = after.strip_prefix('"') {
            let (value, next) = quoted.split_once('"').unwrap_or((quoted, ""));
            (value, next.strip_prefix(',').unwrap_or(next))
        } else {
            after.split_once(',').unwrap_or((after, ""))
        };
        found.insert(name.trim(), value.trim());
        rest = next;
    }
    found
}

fn joined(base: &Url, text: &str) -> StreamResult<Url> {
    let link = base.join(text).map_err(|_| StreamError::Unknown("a link in it is broken"))?;
    if matches!(link.scheme(), "http" | "https") {
        Ok(link)
    } else {
        Err(StreamError::Unknown("a link in it is broken"))
    }
}

pub(crate) fn open(base: &Url, text: &str) -> StreamResult<Master> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    if lines.iter().any(|line| line.starts_with("#EXT-X-SESSION-KEY") && is_protected(line)) {
        return Err(StreamError::Protected);
    }
    let mut master = Master { qualities: Vec::new(), sounds: Vec::new(), seconds: None };
    if !lines.iter().any(|line| line.starts_with("#EXT-X-STREAM-INF:")) {
        let track = read_parts(base, text)?;
        let quality = Quality {
            id: ONLY.into(),
            width: None,
            height: None,
            bandwidth: None,
            fps: None,
            codecs: String::new(),
            sounds: None,
        };
        master.seconds = Some(track.seconds());
        master.qualities.push((quality, base.clone()));
        return Ok(master);
    }
    let mut waiting: Option<HashMap<&str, &str>> = None;
    for line in lines {
        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA:") {
            let about = attributes(rest);
            if about.get("TYPE") != Some(&"AUDIO") {
                continue;
            }
            let (group, name) = (about.get("GROUP-ID").copied(), about.get("NAME").copied());
            let (group, name) = (group.unwrap_or_default(), name.unwrap_or("Sound"));
            let sound = Sound {
                id: format!("{group}/{name}"),
                name: name.to_owned(),
                language: about.get("LANGUAGE").map(|text| (*text).to_owned()),
                group: group.to_owned(),
                usual: about.get("DEFAULT") == Some(&"YES"),
            };
            let link = about.get("URI").map(|text| joined(base, text)).transpose()?;
            master.sounds.push((sound, link));
        } else if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            waiting = Some(attributes(rest));
        } else if !line.starts_with('#')
            && let Some(about) = waiting.take()
        {
            let size = about.get("RESOLUTION").and_then(|text| text.split_once('x'));
            let size = size.and_then(|(width, height)| Some((width.parse::<u32>().ok()?, height.parse::<u32>().ok()?)));
            let bandwidth = about.get("AVERAGE-BANDWIDTH").or_else(|| about.get("BANDWIDTH"));
            let bandwidth = bandwidth.and_then(|text| text.parse::<u64>().ok());
            let quality = Quality {
                id: match size {
                    Some((_, height)) => format!("{height}p{}", bandwidth.unwrap_or(0)),
                    None => format!("b{}", bandwidth.unwrap_or(master.qualities.len() as u64)),
                },
                width: size.map(|(width, _)| width),
                height: size.map(|(_, height)| height),
                bandwidth,
                fps: about.get("FRAME-RATE").and_then(|text| text.parse().ok()),
                codecs: about.get("CODECS").copied().unwrap_or_default().to_owned(),
                sounds: about.get("AUDIO").map(|text| (*text).to_owned()),
            };
            if !master.qualities.iter().any(|(known, _)| known.id == quality.id) {
                master.qualities.push((quality, joined(base, line)?));
            }
        }
    }
    if master.qualities.is_empty() { Err(StreamError::NotAStream) } else { Ok(master) }
}

fn is_protected(line: &str) -> bool {
    let about = attributes(line.split_once(':').map_or("", |(_, rest)| rest));
    let method = about.get("METHOD").copied().unwrap_or("NONE");
    let identity = about.get("KEYFORMAT").is_none_or(|format| *format == "identity");
    !matches!(method, "NONE" | "AES-128") || !identity
}

fn span(text: &str, after: u64) -> Option<(u64, u64)> {
    let (length, start) = match text.split_once('@') {
        Some((length, start)) => (length, start.trim().parse().ok()?),
        None => (text, after),
    };
    Some((start, start.checked_add(length.trim().parse().ok()?)?))
}

fn iv_of(text: Option<&&str>, sequence: u64) -> StreamResult<[u8; 16]> {
    let Some(text) = text else { return Ok(u128::from(sequence).to_be_bytes()) };
    let hex = text.trim_start_matches("0x").trim_start_matches("0X");
    u128::from_str_radix(hex, 16).map(u128::to_be_bytes).map_err(|_| StreamError::WrongKey)
}

struct Locked<'a> {
    link: Url,
    iv: Option<&'a str>,
}

fn read_parts(base: &Url, text: &str) -> StreamResult<Track> {
    let mut track = Track { parts: Vec::new(), has_head: false, whole_file: false };
    let (mut sequence, mut seconds, mut range, mut last_end) = (0u64, 0.0, None, 0u64);
    let mut locked: Option<Locked<'_>> = None;
    let mut head: Option<(Url, Option<(u64, u64)>)> = None;
    let mut ended = false;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let value = |name: &str| line.strip_prefix(name).and_then(|rest| rest.strip_prefix(':'));
        if let Some(rest) = value("#EXT-X-MEDIA-SEQUENCE") {
            sequence = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = value("#EXTINF") {
            seconds = rest.split(',').next().and_then(|text| text.trim().parse().ok()).unwrap_or(0.0);
        } else if let Some(rest) = value("#EXT-X-BYTERANGE") {
            range = Some(span(rest, last_end).ok_or(StreamError::Unknown("a part has no valid place"))?);
        } else if value("#EXT-X-KEY").is_some() {
            if is_protected(line) {
                return Err(StreamError::Protected);
            }
            let about = attributes(line.split_once(':').map_or("", |(_, rest)| rest));
            locked = match (about.get("METHOD"), about.get("URI")) {
                (Some(&"AES-128"), Some(link)) => {
                    Some(Locked { link: joined(base, link)?, iv: about.get("IV").copied() })
                }
                _ => None,
            };
        } else if let Some(rest) = value("#EXT-X-MAP") {
            let about = attributes(rest);
            let link = joined(base, about.get("URI").copied().unwrap_or_default())?;
            let place = (link, about.get("BYTERANGE").and_then(|text| span(text, 0)));
            if head.as_ref().is_some_and(|known| *known != place) {
                return Err(StreamError::Unknown("its format changes in the middle"));
            }
            if head.is_none() {
                let key = locked.as_ref().map(|locked| {
                    Ok::<_, StreamError>(Key { link: locked.link.clone(), iv: iv_of(locked.iv.as_ref(), sequence)? })
                });
                let (link, range) = place.clone();
                track.parts.push(Part { link, range, seconds: 0.0, key: key.transpose()? });
                track.has_head = true;
                head = Some(place);
            }
        } else if line == "#EXT-X-ENDLIST" || value("#EXT-X-PLAYLIST-TYPE").is_some_and(|kind| kind.trim() == "VOD") {
            ended = true;
        } else if !line.starts_with('#') {
            let link = joined(base, line)?;
            let key = match &locked {
                Some(locked) => Some(Key { link: locked.link.clone(), iv: iv_of(locked.iv.as_ref(), sequence)? }),
                None => None,
            };
            last_end = range.map_or(0, |(_, end)| end);
            track.parts.push(Part { link, range: range.take(), seconds, key });
            sequence += 1;
            seconds = 0.0;
        }
    }
    if track.parts.is_empty() {
        return Err(StreamError::NotAStream);
    }
    if ended { Ok(track) } else { Err(StreamError::Live) }
}

pub(crate) async fn plan(master: &Master, choice: &Choice, fetch: &impl Fetch) -> StreamResult<Plan> {
    let menu = master.menu();
    let quality = best(&menu.qualities, choice.quality.as_deref()).ok_or(StreamError::NotAStream)?;
    let link = master.qualities.iter().find(|(known, _)| known.id == quality.id).map(|(_, link)| link);
    let mut links: Vec<&Url> = link.into_iter().collect();
    let sound = chosen_sound(&menu.sounds, quality.sounds.as_deref(), choice.sound.as_deref());
    let own = sound.and_then(|sound| master.sounds.iter().find(|(known, _)| known.id == sound.id)?.1.as_ref());
    links.extend(own.filter(|own| links.first() != Some(own)));
    let mut tracks = Vec::new();
    for link in links {
        let (base, body) = fetch.get(link).await.map_err(StreamError::Network)?;
        tracks.push(read_parts(&base, &String::from_utf8_lossy(&body))?);
    }
    Ok(Plan { tracks, bandwidth: quality.bandwidth })
}
