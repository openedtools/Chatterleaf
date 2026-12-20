//! API keys in the system's credential store (the Keychain on the Mac, Credential Manager on
//! Windows), under the names the earlier app uses: service `com.openedtools.notes`, account
//! `summary:<provider>` (`summary:claude`, `summary:openai`, `summary:custom-openai`...). A key
//! saved in either app works in the other.
//!
//! Keys are write-only from the window's side: it can save, replace or remove one and ask whether
//! one is saved, never read it back. Nothing here logs a key or falls back to plain text.
//!
//! Development builds use their own service name (`com.openedtools.notes.development`), so trying
//! the new app never changes, or asks the system for, the keys the real app uses. The switch (AE6)
//! turns on the real name with the `shipped` feature.

use std::collections::HashMap;
use std::sync::Mutex;

/// The app identifier, which never changes with the app's name
pub const SERVICE: &str = "com.openedtools.notes";
/// The service development builds use instead
pub const DEVELOPMENT_SERVICE: &str = "com.openedtools.notes.development";

/// The account a provider's key is kept under
pub fn account(provider: &str) -> String {
    format!("summary:{provider}")
}

/// Where keys are kept
pub trait KeyStore: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    fn set(&self, account: &str, key: &str) -> Result<(), String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// The system's credential store
pub struct SystemKeys {
    service: &'static str,
}

impl SystemKeys {
    /// The real store in the shipped app, the development one otherwise
    pub fn for_this_build() -> SystemKeys {
        SystemKeys {
            service: if cfg!(feature = "shipped") { SERVICE } else { DEVELOPMENT_SERVICE },
        }
    }

    fn entry(&self, account: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(self.service, account).map_err(unavailable)
    }
}

fn unavailable(e: keyring::Error) -> String {
    // The error's own text names the store's problem, never the key
    format!("The system's credential store is not available ({e}), so no key was saved. Keys are never kept as plain text.")
}

impl KeyStore for SystemKeys {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        match self.entry(account)?.get_password() {
            Ok(key) => Ok(Some(key).filter(|k| !k.trim().is_empty())),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(unavailable(e)),
        }
    }

    fn set(&self, account: &str, key: &str) -> Result<(), String> {
        let entry = self.entry(account)?;
        entry.set_password(key).map_err(unavailable)?;
        // Read it back: a store that silently dropped it must not look saved
        match entry.get_password() {
            Ok(stored) if stored == key => Ok(()),
            _ => Err("The key could not be read back from the system's credential store, so it was not saved.".into()),
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        match self.entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(unavailable(e)),
        }
    }
}

/// Keys in memory, for tests
#[derive(Default)]
pub struct MemoryKeys(Mutex<HashMap<String, String>>);

impl KeyStore for MemoryKeys {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn set(&self, account: &str, key: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(account.to_string(), key.to_string());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

/// Saves a key, trimmed; an empty one removes the saved key
pub fn save(store: &dyn KeyStore, provider: &str, key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        store.delete(&account(provider))
    } else {
        store.set(&account(provider), key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_earlier_apps_account_names() {
        assert_eq!(account("claude"), "summary:claude");
        assert_eq!(account("custom-openai"), "summary:custom-openai");
        assert_eq!(SERVICE, "com.openedtools.notes");
    }

    #[cfg(not(feature = "shipped"))]
    #[test]
    fn this_build_never_uses_the_real_service_before_the_switch() {
        assert_ne!(SystemKeys::for_this_build().service, SERVICE);
    }

    #[test]
    fn saving_trims_and_an_empty_key_removes() {
        let store = MemoryKeys::default();
        save(&store, "groq", "  test-key-not-real \n").unwrap();
        assert_eq!(store.get("summary:groq").unwrap().as_deref(), Some("test-key-not-real"));
        save(&store, "groq", " ").unwrap();
        assert_eq!(store.get("summary:groq").unwrap(), None);
    }
}
