use roxmltree::{Document, Node};
use url::Url;

use crate::{Choice, Menu, Part, Plan, Quality, Sound, StreamError, StreamResult, Track, best, chosen_sound};

const GROUP: &str = "sound";
const MOST_REPEATS: u64 = 100_000;
const WIDEST: usize = 20;

#[derive(Debug, Clone)]
pub(crate) struct Manifest {
    qualities: Vec<(Quality, Track)>,
    sounds: Vec<(Sound, Track)>,
    seconds: Option<f64>,
}

impl Manifest {
    pub(crate) fn menu(&self) -> Menu {
        Menu {
            qualities: self.qualities.iter().map(|(quality, _)| quality.clone()).collect(),
            sounds: self.sounds.iter().map(|(sound, _)| sound.clone()).collect(),
            seconds: self.seconds,
        }
    }
}

fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|child| child.tag_name().name() == name)
}

fn all<'a, 'b: 'a>(node: Node<'a, 'b>, name: &'static str) -> impl Iterator<Item = Node<'a, 'b>> {
    node.children().filter(move |child| child.tag_name().name() == name)
}

fn number<T: std::str::FromStr>(node: Node<'_, '_>, name: &str) -> Option<T> {
    node.attribute(name)?.trim().parse().ok()
}

fn seconds_of(text: &str) -> Option<f64> {
    let rest = text.trim().strip_prefix('P')?;
    let (days, time) = rest.split_once('T').unwrap_or((rest, ""));
    let mut total = days.strip_suffix('D').and_then(|days| days.parse::<f64>().ok()).unwrap_or(0.0) * 86_400.0;
    let mut digits = String::new();
    for letter in time.chars() {
        let factor = match letter {
            'H' => 3600.0,
            'M' => 60.0,
            'S' => 1.0,
            other => {
                digits.push(other);
                continue;
            }
        };
        total += digits.parse::<f64>().ok()? * factor;
        digits.clear();
    }
    Some(total)
}

fn based(base: &Url, node: Node<'_, '_>) -> StreamResult<Url> {
    match child(node, "BaseURL").and_then(|node| node.text()) {
        Some(text) => joined(base, text.trim()),
        None => Ok(base.clone()),
    }
}

fn joined(base: &Url, text: &str) -> StreamResult<Url> {
    let link = base.join(text).map_err(|_| StreamError::Unknown("a link in it is broken"))?;
    if matches!(link.scheme(), "http" | "https") {
        Ok(link)
    } else {
        Err(StreamError::Unknown("a link in it is broken"))
    }
}

fn filled(template: &str, id: &str, bandwidth: u64, number: u64, time: u64) -> String {
    let mut out = String::new();
    for (at, piece) in template.split('$').enumerate() {
        if at % 2 == 0 {
            out.push_str(piece);
            continue;
        }
        let (name, format) = piece.split_once('%').unwrap_or((piece, ""));
        let width: usize = format.trim_start_matches('0').trim_end_matches('d').parse().unwrap_or(0).min(WIDEST);
        match name {
            "" => out.push('$'),
            "RepresentationID" => out.push_str(id),
            "Number" => out.push_str(&format!("{number:0width$}")),
            "Time" => out.push_str(&format!("{time:0width$}")),
            "Bandwidth" => out.push_str(&format!("{bandwidth:0width$}")),
            _ => {}
        }
    }
    out
}

fn usable(scale: Option<f64>) -> f64 {
    scale.filter(|scale| scale.is_finite() && *scale > 0.0).unwrap_or(1.0)
}

fn span(text: &str) -> Option<(u64, u64)> {
    let (first, last) = text.split_once('-')?;
    Some((first.trim().parse().ok()?, last.trim().parse::<u64>().ok()?.checked_add(1)?))
}

fn timeline(node: Node<'_, '_>, scale: f64, period: Option<f64>) -> StreamResult<Vec<(u64, f64)>> {
    let mut found = Vec::new();
    let mut time = 0u64;
    let entries: Vec<Node<'_, '_>> = all(node, "S").collect();
    for (at, entry) in entries.iter().enumerate() {
        time = number(*entry, "t").unwrap_or(time);
        let length: u64 = number(*entry, "d").filter(|length| *length > 0).ok_or(StreamError::NotAStream)?;
        let repeats: i64 = number(*entry, "r").unwrap_or(0);
        let count = if repeats >= 0 {
            repeats as u64 + 1
        } else {
            let next = entries.get(at + 1).and_then(|next| number::<u64>(*next, "t"));
            let end = next.or_else(|| period.map(|seconds| (seconds * scale) as u64)).ok_or(StreamError::Live)?;
            end.saturating_sub(time).div_ceil(length)
        };
        for _ in 0..count.min(MOST_REPEATS) {
            if found.len() as u64 >= MOST_REPEATS {
                return Err(StreamError::Unknown("it has too many parts"));
            }
            found.push((time, length as f64 / scale));
            time = time.saturating_add(length);
        }
    }
    Ok(found)
}

struct Place<'a, 'b> {
    base: Url,
    nodes: [Node<'a, 'b>; 3],
    period: Option<f64>,
}

impl<'a, 'b> Place<'a, 'b> {
    fn nearest(&self, name: &str) -> Option<Node<'a, 'b>> {
        self.nodes.iter().rev().find_map(|node| child(*node, name))
    }

    fn setting<'c>(&'c self, tag: &str, name: &str) -> Option<&'a str> {
        self.nodes.iter().rev().find_map(|node| child(*node, tag)?.attribute(name))
    }
}

fn track(place: &Place<'_, '_>, id: &str, bandwidth: u64) -> StreamResult<Track> {
    const TEMPLATE: &str = "SegmentTemplate";
    let mut track = Track { parts: Vec::new(), has_head: false, whole_file: false };
    if place.nearest(TEMPLATE).is_some() {
        let setting = |name: &str| place.setting(TEMPLATE, name);
        let scale = usable(setting("timescale").and_then(|text| text.parse().ok()));
        let first: u64 = setting("startNumber").and_then(|text| text.parse().ok()).unwrap_or(1);
        let media = setting("media").ok_or(StreamError::NotAStream)?;
        let times = place.nodes.iter().rev().find_map(|node| child(child(*node, TEMPLATE)?, "SegmentTimeline"));
        let list = match times {
            Some(times) => timeline(times, scale, place.period)?,
            None => {
                let length: f64 =
                    setting("duration").and_then(|text| text.parse().ok()).ok_or(StreamError::NotAStream)?;
                let seconds = (length / scale).max(0.001);
                let count = (place.period.ok_or(StreamError::Live)? / seconds - 0.001).ceil().max(1.0) as u64;
                (0..count.min(MOST_REPEATS)).map(|at| ((at as f64 * length) as u64, seconds)).collect()
            }
        };
        if let Some(head) = setting("initialization") {
            let link = joined(&place.base, &filled(head, id, bandwidth, first, 0))?;
            track.parts.push(Part { link, range: None, seconds: 0.0, key: None });
            track.has_head = true;
        }
        for (at, (time, seconds)) in list.into_iter().enumerate() {
            let link = joined(&place.base, &filled(media, id, bandwidth, first.saturating_add(at as u64), time))?;
            track.parts.push(Part { link, range: None, seconds, key: None });
        }
        return Ok(track);
    }
    if let Some(list) = place.nearest("SegmentList") {
        let scale = usable(number(list, "timescale"));
        let seconds = number::<f64>(list, "duration").unwrap_or(0.0) / scale;
        if let Some(head) = child(list, "Initialization") {
            let link = head.attribute("sourceURL").map_or(Ok(place.base.clone()), |text| joined(&place.base, text))?;
            track.parts.push(Part { link, range: head.attribute("range").and_then(span), seconds: 0.0, key: None });
            track.has_head = true;
        }
        for part in all(list, "SegmentURL") {
            let link = part.attribute("media").map_or(Ok(place.base.clone()), |text| joined(&place.base, text))?;
            track.parts.push(Part { link, range: part.attribute("mediaRange").and_then(span), seconds, key: None });
        }
        return Ok(track);
    }
    track.whole_file = true;
    let seconds = place.period.unwrap_or(0.0);
    track.parts.push(Part { link: place.base.clone(), range: None, seconds, key: None });
    Ok(track)
}

pub(crate) fn open(link: &Url, text: &str) -> StreamResult<Manifest> {
    let document = Document::parse(text).map_err(|_| StreamError::NotAStream)?;
    let root = document.root_element();
    if root.attribute("type") == Some("dynamic") {
        return Err(StreamError::Live);
    }
    let whole = root.attribute("mediaPresentationDuration").and_then(seconds_of);
    let periods: Vec<Node<'_, '_>> = all(root, "Period").collect();
    let [period] = periods.as_slice() else {
        return Err(StreamError::Unknown("it is made of several programmes"));
    };
    let seconds = period.attribute("duration").and_then(seconds_of).or(whole);
    let base = based(&based(link, root)?, *period)?;
    let mut manifest = Manifest { qualities: Vec::new(), sounds: Vec::new(), seconds };
    let mut protected = false;
    for set in all(*period, "AdaptationSet") {
        let set_base = based(&base, set)?;
        for one in all(set, "Representation") {
            if child(set, "ContentProtection").or_else(|| child(one, "ContentProtection")).is_some() {
                protected = true;
                continue;
            }
            let either = |name: &str| one.attribute(name).or_else(|| set.attribute(name));
            let kind = either("mimeType").or_else(|| either("contentType")).unwrap_or_default();
            let id = one.attribute("id").unwrap_or_default();
            let bandwidth: u64 = number(one, "bandwidth").unwrap_or(0);
            let place = Place { base: based(&set_base, one)?, nodes: [*period, set, one], period: seconds };
            if kind.starts_with("video") {
                let height: Option<u32> = either("height").and_then(|text| text.parse().ok());
                let fps = either("frameRate").and_then(|text| match text.split_once('/') {
                    Some((a, b)) => Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?),
                    None => text.parse().ok(),
                });
                let quality = Quality {
                    id: format!("{}p{bandwidth}", height.unwrap_or(0)),
                    width: either("width").and_then(|text| text.parse().ok()),
                    height,
                    bandwidth: Some(bandwidth).filter(|bandwidth| *bandwidth > 0),
                    fps,
                    codecs: either("codecs").unwrap_or_default().to_owned(),
                    sounds: Some(GROUP.into()),
                };
                if !manifest.qualities.iter().any(|(known, _)| known.id == quality.id) {
                    manifest.qualities.push((quality, track(&place, id, bandwidth)?));
                }
            } else if kind.starts_with("audio") {
                let language = set.attribute("lang").map(ToOwned::to_owned);
                let label = child(set, "Label").and_then(|label| label.text()).map(|text| text.trim().to_owned());
                let role = child(set, "Role").and_then(|role| role.attribute("value"));
                let sound = Sound {
                    id: format!("{}/{id}/{bandwidth}", language.as_deref().unwrap_or_default()),
                    name: label.or_else(|| language.clone()).unwrap_or_else(|| "Sound".into()),
                    language,
                    group: GROUP.into(),
                    usual: role == Some("main"),
                };
                manifest.sounds.push((sound, track(&place, id, bandwidth)?));
            }
        }
    }
    let loudness = |sound: &Sound| sound.id.rsplit('/').next().and_then(|text| text.parse::<u64>().ok()).unwrap_or(0);
    manifest.sounds.sort_by_key(|(sound, _)| (!sound.usual, std::cmp::Reverse(loudness(sound))));
    manifest.sounds.dedup_by(|(other, _), (kept, _)| other.name == kept.name && other.language == kept.language);
    if manifest.qualities.is_empty() {
        for (sound, track) in std::mem::take(&mut manifest.sounds) {
            let quality = Quality {
                id: sound.id.clone(),
                width: None,
                height: None,
                bandwidth: Some(loudness(&sound)),
                fps: None,
                codecs: String::new(),
                sounds: None,
            };
            manifest.qualities.push((quality, track));
        }
    }
    match (manifest.qualities.is_empty(), protected) {
        (true, true) => Err(StreamError::Protected),
        (true, false) => Err(StreamError::NotAStream),
        _ => Ok(manifest),
    }
}

pub(crate) fn plan(manifest: &Manifest, choice: &Choice) -> StreamResult<Plan> {
    let menu = manifest.menu();
    let quality = best(&menu.qualities, choice.quality.as_deref()).ok_or(StreamError::NotAStream)?;
    let picture = manifest.qualities.iter().find(|(known, _)| known.id == quality.id).map(|(_, track)| track.clone());
    let sound = chosen_sound(&menu.sounds, quality.sounds.as_deref(), choice.sound.as_deref());
    let sound = sound.and_then(|sound| manifest.sounds.iter().find(|(known, _)| known.id == sound.id));
    let tracks = picture.into_iter().chain(sound.map(|(_, track)| track.clone())).collect();
    Ok(Plan { tracks, bandwidth: quality.bandwidth })
}
