use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Archives,
    Video,
    Music,
    Images,
    Documents,
    Programs,
    Other,
}

pub const KIND_ENDINGS: [(FileKind, &str); 6] = [
    (
        FileKind::Archives,
        "zip rar 7z tar gz tgz xz txz bz2 tbz tbz2 zst tzst lz tlz lz4 lzma cab arj ace lzh 001 z01 r00",
    ),
    (FileKind::Video, "mkv mp4 avi mov webm m4v mpg mpeg wmv flv ts m2ts ogv 3gp"),
    (FileKind::Music, "mp3 flac ogg opus wav m4a aac wma aiff alac mid mka"),
    (FileKind::Images, "jpg jpeg png gif webp avif svg bmp tif tiff heic psd xcf raw cr2 nef ico"),
    (
        FileKind::Documents,
        "pdf doc docx odt rtf txt md epub mobi azw3 xls xlsx ods csv ppt pptx odp tex json xml html srt",
    ),
    (FileKind::Programs, "exe msi appimage deb rpm flatpak snap apk dmg pkg jar iso img vhd vhdx qcow2 wim bin"),
];

impl FileKind {
    pub fn of(name: &str) -> Self {
        let Some((_, ending)) = name.rsplit_once('.') else { return Self::Other };
        let part = ending.len() > 1 && ending[1..].bytes().all(|byte| byte.is_ascii_digit());
        if ending.len() == 3 && part && ending.starts_with(['0', '1', '2', 'r', 'R', 's', 'S', 'z', 'Z']) {
            return Self::Archives;
        }
        let ending = ending.to_ascii_lowercase();
        KIND_ENDINGS
            .iter()
            .find(|(_, endings)| endings.split(' ').any(|known| known == ending))
            .map_or(Self::Other, |(kind, _)| *kind)
    }
}
