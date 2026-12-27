use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::host::{CHROMIUM_IDS, FIREFOX_ID, HOST_NAME};
use crate::place::wrapped_program;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Browser {
    pub name: String,
    pub firefox: bool,
    pub connected: bool,
}

struct Known {
    name: &'static str,
    home: &'static str,
    place: &'static str,
    firefox: bool,
}

const fn chromium(name: &'static str, home: &'static str, place: &'static str) -> Known {
    Known { name, home, place, firefox: false }
}

#[cfg(not(windows))]
const KNOWN: [Known; 10] = [
    Known { name: "Firefox", home: ".mozilla/firefox", place: ".mozilla/native-messaging-hosts", firefox: true },
    Known { name: "Firefox", home: ".config/mozilla/firefox", place: ".mozilla/native-messaging-hosts", firefox: true },
    Known { name: "LibreWolf", home: ".librewolf", place: ".librewolf/native-messaging-hosts", firefox: true },
    chromium("Google Chrome", ".config/google-chrome", ".config/google-chrome/NativeMessagingHosts"),
    chromium("Chromium", ".config/chromium", ".config/chromium/NativeMessagingHosts"),
    chromium(
        "Brave",
        ".config/BraveSoftware/Brave-Browser",
        ".config/BraveSoftware/Brave-Browser/NativeMessagingHosts",
    ),
    chromium("Microsoft Edge", ".config/microsoft-edge", ".config/microsoft-edge/NativeMessagingHosts"),
    chromium("Vivaldi", ".config/vivaldi", ".config/vivaldi/NativeMessagingHosts"),
    chromium("Opera", ".config/opera", ".config/opera/NativeMessagingHosts"),
    chromium("Helium", ".config/net.imput.helium", ".config/net.imput.helium/NativeMessagingHosts"),
];

#[cfg(windows)]
const KNOWN: [Known; 6] = [
    Known { name: "Firefox", home: r"Mozilla\Firefox", place: r"Software\Mozilla\NativeMessagingHosts", firefox: true },
    chromium("Google Chrome", r"Google\Chrome\User Data", r"Software\Google\Chrome\NativeMessagingHosts"),
    chromium("Microsoft Edge", r"Microsoft\Edge\User Data", r"Software\Microsoft\Edge\NativeMessagingHosts"),
    chromium("Brave", r"BraveSoftware\Brave-Browser\User Data", r"Software\Google\Chrome\NativeMessagingHosts"),
    chromium("Vivaldi", r"Vivaldi\User Data", r"Software\Google\Chrome\NativeMessagingHosts"),
    chromium("Chromium", r"Chromium\User Data", r"Software\Chromium\NativeMessagingHosts"),
];

fn manifest(program: &Path, firefox: bool) -> serde_json::Value {
    let mut manifest = json!({
        "name": HOST_NAME,
        "description": "Hands downloads to ZDownloadDock",
        "path": program,
        "type": "stdio",
    });
    let list = if firefox {
        ("allowed_extensions", json!([FIREFOX_ID]))
    } else {
        ("allowed_origins", CHROMIUM_IDS.iter().map(|id| json!(format!("chrome-extension://{id}/"))).collect())
    };
    manifest[list.0] = list.1;
    manifest
}

fn write(path: &Path, program: &Path, firefox: bool) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, serde_json::to_vec_pretty(&manifest(program, firefox))?)
}

fn leads_to(path: &Path, program: &Path) -> bool {
    let text = fs::read(path).unwrap_or_default();
    let found = serde_json::from_slice::<serde_json::Value>(&text).ok();
    found.and_then(|found| Some(PathBuf::from(found.get("path")?.as_str()?))).is_some_and(|path| path == program)
}

pub struct Browsers {
    home: PathBuf,
    program: PathBuf,
    #[cfg(windows)]
    data: PathBuf,
}

impl Browsers {
    #[cfg(not(windows))]
    pub fn of_this_user(_data: &Path) -> Option<Self> {
        let home = directories::BaseDirs::new()?.home_dir().to_owned();
        Some(Self { home, program: host_program()? })
    }

    #[cfg(windows)]
    pub fn of_this_user(data: &Path) -> Option<Self> {
        let home = directories::BaseDirs::new()?.data_local_dir().to_owned();
        Some(Self { home, program: host_program()?, data: data.to_owned() })
    }

    fn exists(&self, known: &Known) -> bool {
        #[cfg(windows)]
        if known.firefox {
            return directories::BaseDirs::new().is_some_and(|dirs| dirs.data_dir().join(known.home).is_dir());
        }
        self.home.join(known.home).is_dir()
    }

    fn installed(&self) -> impl Iterator<Item = &'static Known> {
        let mut seen: Vec<&str> = Vec::new();
        KNOWN.iter().filter(move |known| {
            let fresh = self.exists(known) && !seen.contains(&known.name);
            if fresh {
                seen.push(known.name);
            }
            fresh
        })
    }

    pub fn list(&self) -> Vec<Browser> {
        self.installed()
            .map(|known| Browser {
                name: known.name.to_owned(),
                firefox: known.firefox,
                connected: self.is_connected(known),
            })
            .collect()
    }

    pub fn connect(&self, name: &str, connected: bool) -> io::Result<()> {
        let known = self.installed().find(|known| known.name == name);
        let known = known.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} was not found")))?;
        if connected { self.add(known) } else { self.remove(known) }
    }

    pub fn refresh(&self) {
        for known in self.installed() {
            if self.is_noted(known)
                && !self.is_connected(known)
                && let Err(error) = self.add(known)
            {
                tracing::warn!(%error, browser = known.name, "a browser could not be connected again");
            }
        }
    }
}

#[cfg(not(windows))]
impl Browsers {
    fn path(&self, known: &Known) -> PathBuf {
        self.home.join(known.place).join(format!("{HOST_NAME}.json"))
    }

    fn is_noted(&self, known: &Known) -> bool {
        self.path(known).exists()
    }

    fn is_connected(&self, known: &Known) -> bool {
        leads_to(&self.path(known), &self.program)
    }

    fn add(&self, known: &Known) -> io::Result<()> {
        write(&self.path(known), &self.program, known.firefox)
    }

    fn remove(&self, known: &Known) -> io::Result<()> {
        match fs::remove_file(self.path(known)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
impl Browsers {
    fn path(&self, known: &Known) -> PathBuf {
        self.data.join(if known.firefox { "browser-firefox.json" } else { "browser-chromium.json" })
    }

    fn key(known: &Known) -> String {
        format!(r"{}\{HOST_NAME}", known.place)
    }

    fn is_noted(&self, known: &Known) -> bool {
        registry::read(&Self::key(known)).is_some()
    }

    fn is_connected(&self, known: &Known) -> bool {
        registry::read(&Self::key(known)).is_some_and(|path| leads_to(Path::new(&path), &self.program))
    }

    fn add(&self, known: &Known) -> io::Result<()> {
        let path = self.path(known);
        write(&path, &self.program, known.firefox)?;
        registry::write(&Self::key(known), &path.to_string_lossy())
    }

    fn remove(&self, known: &Known) -> io::Result<()> {
        registry::remove(&Self::key(known))
    }
}

#[cfg(windows)]
mod registry {
    use std::io;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub(super) fn read(key: &str) -> Option<String> {
        let key = wide(key);
        let mut buffer = [0u16; 1024];
        let mut size = u32::try_from(std::mem::size_of_val(&buffer)).ok()?;
        let answer = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                std::ptr::null(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        let units = (size as usize / 2).saturating_sub(1);
        (answer == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buffer[..units]))
    }

    pub(super) fn write(key: &str, value: &str) -> io::Result<()> {
        let (key, value) = (wide(key), wide(value));
        let size = u32::try_from(value.len() * 2).map_err(io::Error::other)?;
        let answer = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), std::ptr::null(), REG_SZ, value.as_ptr().cast(), size)
        };
        done(answer)
    }

    pub(super) fn remove(key: &str) -> io::Result<()> {
        let key = wide(key);
        match unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            answer => done(answer),
        }
    }

    fn done(answer: u32) -> io::Result<()> {
        if answer == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(answer as i32)) }
    }
}

fn host_program() -> Option<PathBuf> {
    if let Some(program) = wrapped_program() {
        return Some(program);
    }
    let own = std::env::current_exe().ok()?;
    let tool = own.parent()?.join(if cfg!(windows) { "zdd.exe" } else { "zdd" });
    Some(if tool.is_file() { tool } else { own })
}
