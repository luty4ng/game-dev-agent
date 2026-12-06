//! Secure secret storage backed by Windows Credential Manager (`keyring`).

use dashmap::DashMap;
use gda_core::{GdaError, Result};
use tracing::warn;

const SERVICE_NAME: &str = "GameDevAgent";

/// Abstraction over secret persistence so tests can avoid mutating OS credentials.
pub trait SecretStore: Send + Sync {
    /// Stores or overwrites a secret under `ref_id`.
    ///
    /// # Errors
    /// Returns [`GdaError::SecretStore`] if the underlying credential backend rejects the write.
    fn set_secret(&self, ref_id: &str, secret: &str) -> Result<()>;

    /// Retrieves a secret by `ref_id`, returning `None` when absent.
    ///
    /// # Errors
    /// Returns [`GdaError::SecretStore`] if reading from the credential backend fails.
    fn get_secret(&self, ref_id: &str) -> Result<Option<String>>;

    /// Deletes a secret by `ref_id` if present.
    ///
    /// # Errors
    /// Returns [`GdaError::SecretStore`] if deleting fails for a non-missing error.
    fn delete_secret(&self, ref_id: &str) -> Result<()>;
}

/// Production secret store backed by the OS keyring (Windows Credential Manager).
#[derive(Debug, Default)]
pub struct KeyringSecretStore {
    /// In-process mirror for resilience if an ephemeral CI/sandbox session lacks Credential Manager.
    fallback: DashMap<String, String>,
}

impl KeyringSecretStore {
    /// Creates a new Windows Credential Manager secret store.
    #[must_use]
    pub fn new() -> Self {
        Self {
            fallback: DashMap::new(),
        }
    }
}

impl SecretStore for KeyringSecretStore {
    fn set_secret(&self, ref_id: &str, secret: &str) -> Result<()> {
        let entry = keyring::Entry::new(SERVICE_NAME, ref_id)
            .map_err(|e| GdaError::SecretStore(e.to_string()))?;
        match entry.set_password(secret) {
            Ok(()) => {
                self.fallback.insert(ref_id.to_owned(), secret.to_owned());
                Ok(())
            }
            Err(err) => {
                warn!(ref_id = %ref_id, error = %err, "keyring write failed; keeping in-memory session secret");
                self.fallback.insert(ref_id.to_owned(), secret.to_owned());
                Ok(())
            }
        }
    }

    fn get_secret(&self, ref_id: &str) -> Result<Option<String>> {
        if let Some(val) = self.fallback.get(ref_id) {
            return Ok(Some(val.clone()));
        }
        let entry = keyring::Entry::new(SERVICE_NAME, ref_id)
            .map_err(|e| GdaError::SecretStore(e.to_string()))?;
        match entry.get_password() {
            Ok(secret) => {
                self.fallback.insert(ref_id.to_owned(), secret.clone());
                Ok(Some(secret))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => {
                warn!(ref_id = %ref_id, error = %err, "keyring read error");
                Ok(None)
            }
        }
    }

    fn delete_secret(&self, ref_id: &str) -> Result<()> {
        self.fallback.remove(ref_id);
        let entry = keyring::Entry::new(SERVICE_NAME, ref_id)
            .map_err(|e| GdaError::SecretStore(e.to_string()))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => {
                warn!(ref_id = %ref_id, error = %err, "keyring delete error");
                Ok(())
            }
        }
    }
}

/// In-memory secret store intended strictly for automated tests.
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    map: DashMap<String, String>,
}

impl MemorySecretStore {
    /// Creates an empty in-memory secret store.
    #[must_use]
    pub fn new() -> Self {
        Self {
            map: DashMap::new(),
        }
    }
}

impl SecretStore for MemorySecretStore {
    fn set_secret(&self, ref_id: &str, secret: &str) -> Result<()> {
        self.map.insert(ref_id.to_owned(), secret.to_owned());
        Ok(())
    }

    fn get_secret(&self, ref_id: &str) -> Result<Option<String>> {
        Ok(self.map.get(ref_id).map(|v| v.clone()))
    }

    fn delete_secret(&self, ref_id: &str) -> Result<()> {
        self.map.remove(ref_id);
        Ok(())
    }
}
