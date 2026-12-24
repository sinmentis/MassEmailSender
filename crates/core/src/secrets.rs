//! Passwords live in the system keychain and never in the database or a log.

use crate::{Error, Result};
use std::{collections::HashMap, sync::Mutex};

const SERVICE: &str = "MassEmailSender";

/// Some Linux systems have no keychain service. There, secrets are kept in memory
/// until the app closes, and callers learn that from `set` returning `false`.
pub struct Secrets {
    session: Mutex<HashMap<String, String>>,
    keychain: bool,
}

impl Secrets {
    pub fn system() -> Self {
        Self { session: Mutex::default(), keychain: true }
    }

    pub fn memory() -> Self {
        Self { session: Mutex::default(), keychain: false }
    }

    /// Returns whether the secret will still be there after a restart.
    pub fn set(&self, key: &str, value: &str) -> Result<bool> {
        let saved =
            self.keychain && keyring::Entry::new(SERVICE, key).and_then(|entry| entry.set_password(value)).is_ok();
        let mut session = self.lock();
        if saved {
            session.remove(key);
        } else {
            session.insert(key.into(), value.into());
        }
        Ok(saved)
    }

    pub fn get(&self, key: &str) -> Result<Option<String>> {
        if let Some(value) = self.lock().get(key) {
            return Ok(Some(value.clone()));
        }
        if !self.keychain {
            return Ok(None);
        }
        match keyring::Entry::new(SERVICE, key).and_then(|entry| entry.get_password()) {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(Error::new("keychain", e)),
        }
    }

    pub fn in_session(&self, key: &str) -> bool {
        self.lock().contains_key(key)
    }

    pub fn delete(&self, key: &str) -> Result<()> {
        self.lock().remove(key);
        if !self.keychain {
            return Ok(());
        }
        match keyring::Entry::new(SERVICE, key).and_then(|entry| entry.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry | keyring::Error::NoDefaultStore) => Ok(()),
            Err(e) => Err(Error::new("keychain", e)),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
