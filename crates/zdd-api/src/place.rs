use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

const NAME: &str = "eu.zsync.zdownloaddock";
const NOTE: &str = "link.json";
const PORTABLE: &str = "portable.txt";
const PROGRAM: &str = if cfg!(windows) { "zdownloaddock.exe" } else { "zdownloaddock" };

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Note {
    pub(crate) address: String,
    pub(crate) program: Option<PathBuf>,
}

fn portable_folder() -> Option<PathBuf> {
    let own = std::env::current_exe().ok()?;
    let folder = own.parent()?;
    folder.join(PORTABLE).is_file().then(|| folder.join("data"))
}

fn launcher_in(info: &str, id: &str) -> Option<PathBuf> {
    let place = info.lines().find_map(|line| line.strip_prefix("app-path="))?;
    let (base, _) = place.split_once(&format!("/app/{id}/"))?;
    Some(Path::new(base).join("exports").join("bin").join(id))
}

pub fn flatpak_launcher() -> Option<PathBuf> {
    let id = std::env::var("FLATPAK_ID").ok()?;
    launcher_in(&fs::read_to_string("/.flatpak-info").ok()?, &id)
}

pub fn is_portable() -> bool {
    portable_folder().is_some()
}

pub fn data_folder() -> Option<PathBuf> {
    if let Some(folder) = portable_folder() {
        return Some(folder);
    }
    Some(directories::BaseDirs::new()?.data_local_dir().join(NAME))
}

pub(crate) fn read_note(data: &Path) -> io::Result<Note> {
    serde_json::from_slice(&fs::read(data.join(NOTE))?).map_err(io::Error::from)
}

pub(crate) fn write_note(data: &Path, note: &Note) -> io::Result<()> {
    let fresh = data.join(format!("{NOTE}.new"));
    fs::write(&fresh, serde_json::to_vec(note)?)?;
    fs::rename(fresh, data.join(NOTE))
}

pub(crate) fn wrapped_program() -> Option<PathBuf> {
    flatpak_launcher().or_else(|| std::env::var_os("APPIMAGE").map(PathBuf::from))
}

pub(crate) fn own_program() -> Option<PathBuf> {
    wrapped_program().or_else(|| std::env::current_exe().ok())
}

fn is_app(path: &Path) -> bool {
    path.is_file()
}

fn find_app(data: &Path) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|own| Some(own.parent()?.join(PROGRAM)));
    let noted = read_note(data).ok().and_then(|note| note.program);
    beside.into_iter().chain(noted).find(|path| is_app(path))
}

pub fn start_app(data: &Path) -> io::Result<()> {
    let program = find_app(data)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "ZDownloadDock was not found on this computer"))?;
    let mut command = Command::new(program);
    command.arg("--quietly").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200;
        const OUT_OF_THE_JOB: u32 = 0x0100_0000;
        if command.creation_flags(DETACHED | OUT_OF_THE_JOB).spawn().is_ok() {
            return Ok(());
        }
        command.creation_flags(DETACHED);
    }
    command.spawn().map(|_| ())
}
