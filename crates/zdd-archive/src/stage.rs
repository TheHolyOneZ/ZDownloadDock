use std::cell::Cell;
use std::collections::HashMap;
use std::fs::{self, File, FileTimes, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use zdd_core::file_name::{component, numbered};
use zdd_core::{ArchiveProblem, ArchiveTrouble};

use crate::{Outcome, disk, trouble};

const MOST_ENTRIES: u64 = 250_000;
const MOST_DEPTH: usize = 64;
const LONGEST_PATH: usize = 3000;
const HARMLESS: u64 = 512 * 1024 * 1024;
const MOST_GROWTH: u64 = 200;
const TELL_EVERY: Duration = Duration::from_millis(150);
const BUFFER: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub(crate) struct Limits {
    pub(crate) room: u64,
    pub(crate) packed: u64,
    pub(crate) bold: bool,
    pub(crate) durable: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Meta {
    #[cfg_attr(windows, expect(dead_code))]
    pub(crate) runs: bool,
    pub(crate) time: Option<SystemTime>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Report {
    pub(crate) files: u64,
    pub(crate) bytes: u64,
    pub(crate) skipped: u64,
    pub(crate) password: Option<usize>,
}

enum Bond {
    Symbolic(String),
    Same(PathBuf),
}

type Tell = Box<dyn FnMut(u64, Option<u64>, &str)>;

pub(crate) struct Stage {
    root: PathBuf,
    limits: Limits,
    report: Report,
    entries: u64,
    bonds: Vec<(PathBuf, Bond)>,
    folders: Vec<(PathBuf, SystemTime)>,
    moved: HashMap<PathBuf, PathBuf>,
    total: Option<u64>,
    input: Option<Rc<Cell<u64>>>,
    current: String,
    told: Option<Instant>,
    tell: Tell,
    pub(crate) problem: Option<ArchiveProblem>,
}

impl Stage {
    pub(crate) fn new(root: PathBuf, limits: Limits, tell: Tell) -> Self {
        Self {
            root,
            limits,
            report: Report::default(),
            entries: 0,
            bonds: Vec::new(),
            folders: Vec::new(),
            moved: HashMap::new(),
            total: None,
            input: None,
            current: String::new(),
            told: None,
            tell,
            problem: None,
        }
    }

    pub(crate) fn clear(&mut self) -> Outcome<()> {
        for entry in fs::read_dir(&self.root).map_err(|error| disk(&error))?.flatten() {
            let path = entry.path();
            let gone = if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            gone.map_err(|error| disk(&error))?;
        }
        self.report = Report::default();
        self.entries = 0;
        self.bonds.clear();
        self.folders.clear();
        self.moved.clear();
        self.total = None;
        self.input = None;
        self.problem = None;
        Ok(())
    }

    pub(crate) fn expect(&mut self, bytes: Option<u64>, entries: u64) -> Outcome<()> {
        self.total = bytes;
        self.check_entries(entries)?;
        if let Some(bytes) = bytes {
            self.check_size(bytes)?;
        }
        Ok(())
    }

    pub(crate) fn follow_input(&mut self, read: Rc<Cell<u64>>) {
        self.total = Some(self.limits.packed);
        self.input = Some(read);
    }

    fn check_entries(&self, entries: u64) -> Outcome<()> {
        if entries > MOST_ENTRIES && !self.limits.bold {
            return Err(trouble(ArchiveTrouble::Suspicious, format!("It contains more than {MOST_ENTRIES} files.")));
        }
        Ok(())
    }

    fn check_size(&self, bytes: u64) -> Outcome<()> {
        if bytes > self.limits.room {
            return Err(trouble(ArchiveTrouble::NoRoom, "The unpacked files need more space than the disk has left."));
        }
        if !self.limits.bold && bytes > HARMLESS && bytes / MOST_GROWTH > self.limits.packed {
            return Err(trouble(
                ArchiveTrouble::Suspicious,
                format!("It grows to more than {MOST_GROWTH} times its size, like an archive bomb."),
            ));
        }
        Ok(())
    }

    fn count(&mut self, bytes: usize) -> Outcome<()> {
        self.report.bytes = self.report.bytes.saturating_add(bytes as u64);
        self.check_size(self.report.bytes)?;
        if self.told.is_none_or(|told| told.elapsed() >= TELL_EVERY) {
            self.told = Some(Instant::now());
            let done = self.input.as_ref().map_or(self.report.bytes, |read| read.get().min(self.limits.packed));
            (self.tell)(done, self.total, &self.current);
        }
        Ok(())
    }

    fn locate(&self, name: &str, backslashes: bool) -> Outcome<PathBuf> {
        let name = match name.as_bytes() {
            [letter, b':', ..] if letter.is_ascii_alphabetic() && backslashes => &name[2..],
            _ => name,
        };
        let mut parts: Vec<String> = Vec::new();
        for part in name.split(|c| c == '/' || (backslashes && c == '\\')) {
            match part {
                "" | "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return Err(trouble(
                            ArchiveTrouble::Dangerous,
                            "It contains a file that tries to leave its folder.",
                        ));
                    }
                }
                other => parts.push(component(other)),
            }
        }
        let length: usize = parts.iter().map(|part| part.len() + 1).sum();
        if parts.len() > MOST_DEPTH || length > LONGEST_PATH {
            return Err(trouble(ArchiveTrouble::Dangerous, "It contains folders nested too deeply."));
        }
        Ok(parts.iter().collect())
    }

    fn make_folder(&mut self, inside: &Path) -> Outcome<()> {
        let mut path = self.root.clone();
        for part in inside.components() {
            path.push(part);
            match fs::create_dir(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    if !fs::symlink_metadata(&path).is_ok_and(|found| found.is_dir()) {
                        return Err(trouble(ArchiveTrouble::Damaged, "A file and a folder in it share one name."));
                    }
                }
                Err(error) => return Err(disk(&error)),
            }
        }
        Ok(())
    }

    fn enter(&mut self) -> Outcome<()> {
        self.entries += 1;
        self.check_entries(self.entries)
    }

    pub(crate) fn folder(&mut self, name: &str, backslashes: bool, meta: Meta) -> Outcome<()> {
        self.enter()?;
        let inside = self.locate(name, backslashes)?;
        self.make_folder(&inside)?;
        if let Some(time) = meta.time.filter(|_| !inside.as_os_str().is_empty()) {
            self.folders.push((inside, time));
        }
        Ok(())
    }

    fn create(&mut self, inside: &Path) -> Outcome<(PathBuf, File)> {
        if let Some(parent) = inside.parent() {
            self.make_folder(parent)?;
        }
        let name = inside.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let mut number = 0;
        loop {
            let place = if number == 0 { inside.to_owned() } else { inside.with_file_name(numbered(&name, number)) };
            match OpenOptions::new().write(true).create_new(true).open(self.root.join(&place)) {
                Ok(file) => {
                    self.moved.insert(inside.to_owned(), place.clone());
                    return Ok((place, file));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && number < 10_000 => number += 1,
                Err(error) => return Err(disk(&error)),
            }
        }
    }

    pub(crate) fn begin(&mut self, name: &str, backslashes: bool, meta: Meta) -> Outcome<Slot> {
        self.enter()?;
        let mut inside = self.locate(name, backslashes)?;
        if inside.as_os_str().is_empty() {
            inside.push("file");
        }
        self.current = inside.to_string_lossy().into_owned();
        let (inside, file) = self.create(&inside)?;
        self.report.files += 1;
        Ok(Slot { path: self.root.join(inside), file, meta })
    }

    pub(crate) fn put(&mut self, slot: &mut Slot, data: &[u8]) -> Outcome<()> {
        self.count(data.len())?;
        slot.file.write_all(data).map_err(|error| disk(&error))
    }

    pub(crate) fn end(&mut self, slot: Slot) -> Outcome<()> {
        let Slot { path, file, meta } = slot;
        if self.limits.durable {
            file.sync_all().map_err(|error| disk(&error))?;
        }
        #[cfg(unix)]
        if meta.runs {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o755)).map_err(|error| disk(&error))?;
        }
        if let Some(time) = meta.time {
            let _ = file.set_times(FileTimes::new().set_modified(time));
        }
        drop(file);
        if cfg!(windows) {
            mark(&path);
        }
        Ok(())
    }

    pub(crate) fn copy(
        &mut self,
        name: &str,
        backslashes: bool,
        meta: Meta,
        reader: &mut dyn Read,
        broken: &dyn Fn(io::Error) -> ArchiveProblem,
    ) -> Outcome<()> {
        let mut slot = self.begin(name, backslashes, meta)?;
        let mut buffer = vec![0; BUFFER];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => self.put(&mut slot, &buffer[..read])?,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(broken(error)),
            }
        }
        self.end(slot)
    }

    pub(crate) fn skip(&mut self) -> Outcome<()> {
        self.report.skipped += 1;
        self.enter()
    }

    pub(crate) fn symlink(&mut self, name: &str, backslashes: bool, target: &str) -> Outcome<()> {
        let inside = self.locate(name, backslashes)?;
        if inside.as_os_str().is_empty() || !stays_inside(&inside, target) {
            return self.skip();
        }
        self.enter()?;
        self.bonds.push((inside, Bond::Symbolic(target.to_owned())));
        Ok(())
    }

    pub(crate) fn same_as(&mut self, name: &str, backslashes: bool, target: &str) -> Outcome<()> {
        let (inside, other) = (self.locate(name, backslashes)?, self.locate(target, backslashes)?);
        if inside.as_os_str().is_empty() {
            return self.skip();
        }
        self.enter()?;
        self.bonds.push((inside, Bond::Same(other)));
        Ok(())
    }

    pub(crate) fn finish(&mut self) -> Outcome<Report> {
        for (inside, bond) in std::mem::take(&mut self.bonds) {
            if let Some(parent) = inside.parent() {
                self.make_folder(parent)?;
            }
            let made = match bond {
                Bond::Symbolic(target) => link(&target, &self.root.join(&inside)),
                Bond::Same(other) => {
                    let other = self.root.join(self.moved.get(&other).unwrap_or(&other));
                    self.duplicate(&other, &inside)?
                }
            };
            if made { self.report.files += 1 } else { self.report.skipped += 1 }
        }
        for (inside, time) in self.folders.iter().rev() {
            let _ = fs::set_times(self.root.join(inside), FileTimes::new().set_modified(*time));
        }
        Ok(std::mem::take(&mut self.report))
    }

    fn duplicate(&mut self, other: &Path, inside: &Path) -> Outcome<bool> {
        let Ok(found) = fs::symlink_metadata(other) else {
            return Ok(false);
        };
        let target = self.root.join(inside);
        if other == target {
            return Ok(true);
        }
        if !found.is_file() || fs::symlink_metadata(&target).is_ok() {
            return Ok(false);
        }
        if fs::hard_link(other, &target).is_ok() {
            return Ok(true);
        }
        self.check_size(self.report.bytes.saturating_add(found.len()))?;
        self.report.bytes += found.len();
        fs::copy(other, &target).map_err(|error| disk(&error))?;
        Ok(true)
    }
}

pub(crate) struct Slot {
    path: PathBuf,
    file: File,
    meta: Meta,
}

pub(crate) fn stays_inside(link: &Path, target: &str) -> bool {
    if target.is_empty() || target.contains(['\0', '\\']) || target.as_bytes().get(1) == Some(&b':') {
        return false;
    }
    let depth = link.components().count().saturating_sub(1);
    let mut up = 0;
    let mut down = false;
    for part in Path::new(target).components() {
        match part {
            Component::ParentDir if down => return false,
            Component::ParentDir => up += 1,
            Component::Normal(_) => down = true,
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    up <= depth
}

#[cfg(unix)]
fn link(target: &str, place: &Path) -> bool {
    std::os::unix::fs::symlink(target, place).is_ok()
}

#[cfg(windows)]
fn link(target: &str, place: &Path) -> bool {
    let target = target.replace('/', "\\");
    let directory = place.parent().is_some_and(|parent| parent.join(&target).is_dir());
    if directory {
        std::os::windows::fs::symlink_dir(&target, place).is_ok()
    } else {
        std::os::windows::fs::symlink_file(&target, place).is_ok()
    }
}

fn mark(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let _ = fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
}
