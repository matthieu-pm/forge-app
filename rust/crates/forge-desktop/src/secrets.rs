//! Encrypted local storage for desktop credentials. Electron encrypts them with
//! `safeStorage`, whose key lives in the login Keychain; the Tauri host stores
//! each value as a Keychain generic password instead.

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct SecretError(pub String);

pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError>;
    fn set(&self, name: &str, value: &str) -> Result<(), SecretError>;
}

/// Volatile storage, used when no secure backend is available and in tests.
#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        Ok(self.0.lock().expect("secrets lock").get(name).cloned())
    }
    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.0
            .lock()
            .expect("secrets lock")
            .insert(name.into(), value.into());
        Ok(())
    }
}

/// Keychain generic passwords under one service name (the bundle identifier).
#[cfg(target_os = "macos")]
pub struct KeychainSecrets {
    service: String,
}

#[cfg(target_os = "macos")]
impl KeychainSecrets {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }
}

#[cfg(target_os = "macos")]
impl SecretStore for KeychainSecrets {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        const ITEM_NOT_FOUND: i32 = -25300;
        match security_framework::passwords::get_generic_password(&self.service, name) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| SecretError("A stored credential is not valid text.".into())),
            Err(error) if error.code() == ITEM_NOT_FOUND => Ok(None),
            Err(error) => Err(SecretError(error.to_string())),
        }
    }
    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        security_framework::passwords::set_generic_password(&self.service, name, value.as_bytes())
            .map_err(|error| SecretError(error.to_string()))
    }
}
