use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use zdd_archive::Unpacker;
use zdd_http::SshSetup;
use zdd_sources::Sites;

use crate::clock::Clock;
use crate::networks::{AdapterSource, system_adapters};
use crate::passwords::{SystemVault, Vault};
use crate::removal::{Trash, no_trash};

const UNDO_FOR: Duration = Duration::from_secs(12);
const SSH_KEYS: [&str; 3] = ["id_ed25519", "id_ecdsa", "id_rsa"];

pub struct Setup {
    pub data: PathBuf,
    pub downloads: PathBuf,
    pub ssh: SshSetup,
    pub vault: Option<Arc<dyn Vault>>,
    pub clock: Clock,
    pub adapters: AdapterSource,
    pub unpacker: Unpacker,
    pub trash: Trash,
    pub undo_for: Duration,
    pub sites: Sites,
}

impl Setup {
    pub fn new(data: PathBuf, downloads: PathBuf) -> Self {
        Self {
            data,
            downloads,
            ssh: SshSetup::default(),
            vault: None,
            clock: Clock::system(),
            adapters: system_adapters(),
            trash: no_trash(),
            undo_for: UNDO_FOR,
            sites: Sites::default(),
            unpacker: Unpacker::this_program().unwrap_or_else(|_| Unpacker::new(PathBuf::new())),
        }
    }

    pub fn with_system_access(mut self, home: &Path) -> Self {
        let folder = home.join(".ssh");
        self.ssh = SshSetup {
            known_hosts: Some(folder.join("known_hosts")),
            keys: SSH_KEYS.iter().map(|name| folder.join(name)).collect(),
            agent: true,
            user: std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok(),
            trusted: Vec::new(),
        };
        self.vault = Some(Arc::new(SystemVault::default()));
        self
    }
}
