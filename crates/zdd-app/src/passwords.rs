use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use keyring_core::{CredentialStore, Entry, Error};

const SERVICE: &str = "ZDownloadDock";

pub trait Vault: Send + Sync {
    fn read(&self, key: &str) -> Result<Option<String>, String>;
    fn write(&self, key: &str, secret: &str) -> Result<(), String>;
    fn forget(&self, key: &str) -> Result<(), String>;
}

#[derive(Default)]
pub struct SystemVault {
    store: Mutex<Option<Arc<CredentialStore>>>,
}

impl SystemVault {
    fn entry(&self, key: &str) -> Result<Entry, String> {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        if store.is_none() {
            *store = Some(connect().map_err(|error| error.to_string())?);
        }
        let store = store.as_ref().ok_or("there is no password store")?;
        Entry::new_in_store(store, SERVICE, key).map_err(|error| error.to_string())
    }
}

#[cfg(target_os = "linux")]
fn connect() -> keyring_core::Result<Arc<CredentialStore>> {
    Ok(zbus_secret_service_keyring_store::Store::new()?)
}

#[cfg(windows)]
fn connect() -> keyring_core::Result<Arc<CredentialStore>> {
    Ok(windows_native_keyring_store::Store::new()?)
}

impl Vault for SystemVault {
    fn read(&self, key: &str) -> Result<Option<String>, String> {
        match self.entry(key)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn write(&self, key: &str, secret: &str) -> Result<(), String> {
        self.entry(key)?.set_password(secret).map_err(|error| error.to_string())
    }

    fn forget(&self, key: &str) -> Result<(), String> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

pub(crate) struct Passwords {
    vault: Option<Arc<dyn Vault>>,
    session: Mutex<HashMap<String, String>>,
}

impl Passwords {
    pub(crate) fn new(vault: Option<Arc<dyn Vault>>) -> Self {
        Self { vault, session: Mutex::default() }
    }

    pub(crate) fn hold(&self, key: &str, secret: &str) {
        self.session().insert(key.to_owned(), secret.to_owned());
    }

    pub(crate) fn keep(&self, key: &str, secret: &str) -> bool {
        self.hold(key, secret);
        let Some(vault) = &self.vault else {
            return false;
        };
        let result = if secret.is_empty() { vault.forget(key) } else { vault.write(key, secret) };
        if let Err(error) = &result {
            tracing::warn!(error, "the system's password store could not be used");
        }
        result.is_ok()
    }

    pub(crate) fn read(&self, key: &str) -> Option<String> {
        if let Some(secret) = self.session().get(key) {
            return Some(secret.clone());
        }
        let secret = match self.vault.as_ref()?.read(key) {
            Ok(secret) => secret?,
            Err(error) => {
                tracing::warn!(error, "the system's password store could not be read");
                return None;
            }
        };
        self.hold(key, &secret);
        Some(secret)
    }

    pub(crate) fn forget(&self, key: &str) {
        self.session().remove(key);
        if let Some(Err(error)) = self.vault.as_ref().map(|vault| vault.forget(key)) {
            tracing::warn!(error, "a password could not be removed from the system's password store");
        }
    }

    fn session(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
