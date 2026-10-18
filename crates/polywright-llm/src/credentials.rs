//! Finding the Meta API key in the OS credential store and the environment.
//!
//! Two lookup orders, one per [`CredentialSource`]:
//!
//! - **Leviath** (the default): Leviath's own item (`dev.leviath.lev`,
//!   `provider/meta`), then `META_AI_API_KEY`, the variable Leviath reads.
//! - **PolyWright**: `POLYWRIGHT_META_AI_API_KEY`, then PolyWright's item
//!   (`dev.polywright.app`, `provider/meta`).
//!
//! A *missing* item and an *unreadable* store are different answers. A locked
//! keychain reported as "no key" would send the user to paste a key they
//! already have; it is reported as [`CredentialError::StoreUnavailable`]
//! instead, and the status detail says to unlock the store.
//!
//! Every read and write goes through the injected [`StoreOpener`] and
//! [`EnvReader`], so tests drive this module against keyring-core's in-memory
//! mock store and a fake environment, and never reach the OS store or the
//! process environment. [`KeyringCredentials::system`] wires in the real ones.

use std::sync::Arc;

use keyring_core::CredentialStore;
use polywright_backend::{CredentialError, CredentialProvider, CredentialStatus, KeyOrigin};
use polywright_core::Secret;
use polywright_core::settings::CredentialSource;

use crate::{LEVIATH_SERVICE, META_ACCOUNT, OWN_KEY_ENV, POLYWRIGHT_SERVICE, SHARED_KEY_ENV};

/// Reads one environment variable: its value, or `None` when it is unset.
pub type EnvReader = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Opens the credential store keys are read from and written to, or says why
/// it cannot. Called on every access, so a store that becomes available later
/// is picked up.
pub type StoreOpener = Box<dyn Fn() -> Result<Arc<CredentialStore>, String> + Send + Sync>;

/// What Leviath does with keys, for a user whose Leviath key PolyWright cannot see.
const LEVIATH_KEEPS_FILES: &str = "Leviath keeps its keys in its own config file unless \
     `[security] credential_store = \"keychain\"` is set in ~/.leviath/config.toml; \
     `lev auth migrate` moves them into the OS credential store, where PolyWright can share them.";

/// What Leviath does with the shared item, for a user who shares one.
const LEVIATH_READS_KEYCHAIN: &str = "Leviath itself reads this item only when its \
     `[security] credential_store = \"keychain\"`; `lev auth migrate` moves its keys there.";

/// Credentials from the OS credential store and the environment.
pub struct KeyringCredentials {
    open: StoreOpener,
    env: EnvReader,
}

impl KeyringCredentials {
    /// Credentials read from the OS store and the process environment.
    ///
    /// Nothing touches the OS store until a key is looked up or stored, so
    /// this is safe to build on any thread.
    pub fn system() -> Self {
        Self::new(Box::new(platform_store), Box::new(process_env))
    }

    /// Credentials kept in `store`, such as keyring-core's mock store, with
    /// environment variables read through `env`.
    pub fn with_store(store: Arc<CredentialStore>, env: EnvReader) -> Self {
        Self::new(Box::new(move || Ok(Arc::clone(&store))), env)
    }

    /// Credentials in whatever store `open` opens, with environment variables
    /// read through `env`.
    pub fn new(open: StoreOpener, env: EnvReader) -> Self {
        Self { open, env }
    }

    /// Look in each place `source` names, in order, stopping at the first key.
    fn lookup(&self, source: CredentialSource) -> Lookup {
        let mut store_error = None;
        for place in places(source) {
            match self.read(place) {
                Ok(Some(found)) => {
                    return Lookup {
                        found: Some(found),
                        store_error,
                    };
                }
                Ok(None) => {}
                Err(error) => store_error = Some(error),
            }
        }
        Lookup {
            found: None,
            store_error,
        }
    }

    /// The key at `place`, `None` when there is none, or why the store could
    /// not be read.
    fn read(&self, place: Place) -> Result<Option<(Secret, KeyOrigin)>, String> {
        match place {
            Place::Item(service, origin) => Ok(self.read_item(service)?.map(|key| (key, origin))),
            Place::Var(name) => {
                Ok(usable((self.env)(name))
                    .map(|key| (key, KeyOrigin::Environment(name.to_string()))))
            }
        }
    }

    /// The key filed under `service`, if there is one.
    fn read_item(&self, service: &str) -> Result<Option<Secret>, String> {
        let store = (self.open)()?;
        interpret_get(
            store
                .build(service, META_ACCOUNT, None)
                .and_then(|entry| entry.get_password()),
        )
    }

    /// File `key` under `service`, replacing what was there.
    fn write_item(&self, service: &str, key: &str) -> Result<(), CredentialError> {
        let saved = (self.open)().and_then(|store| set_password(store.as_ref(), service, key));
        saved.map_err(|error| {
            CredentialError::StoreUnavailable(format!(
                "could not save the key in the OS credential store ({service}, {META_ACCOUNT}): {error}"
            ))
        })
    }
}

impl CredentialProvider for KeyringCredentials {
    fn status(&self, source: CredentialSource) -> CredentialStatus {
        let lookup = self.lookup(source);
        let found = lookup.found.map(|(_, origin)| origin);
        let detail = describe(source, found.as_ref(), lookup.store_error.as_deref());
        CredentialStatus {
            source,
            found,
            detail,
        }
    }

    fn key(&self, source: CredentialSource) -> Result<Secret, CredentialError> {
        let Lookup { found, store_error } = self.lookup(source);
        if let Some((key, _)) = found {
            return Ok(key);
        }
        let detail = describe(source, None, store_error.as_deref());
        Err(match store_error {
            Some(_) => CredentialError::StoreUnavailable(detail),
            None => CredentialError::Missing(detail),
        })
    }

    fn store(&self, key: &Secret, share_with_leviath: bool) -> Result<(), CredentialError> {
        let value = key.expose().trim();
        if value.is_empty() {
            return Err(CredentialError::Missing(
                "the key is empty, so nothing was saved".to_string(),
            ));
        }
        self.write_item(POLYWRIGHT_SERVICE, value)?;
        if share_with_leviath {
            self.write_item(LEVIATH_SERVICE, value)?;
        }
        Ok(())
    }
}

/// Where a key may be.
enum Place {
    /// An item in the OS credential store, under this service.
    Item(&'static str, KeyOrigin),
    /// An environment variable.
    Var(&'static str),
}

/// What a lookup found.
struct Lookup {
    /// The key and where it was, when one was found.
    found: Option<(Secret, KeyOrigin)>,
    /// Why the OS store could not be read, when it could not.
    store_error: Option<String>,
}

/// Where `source` looks, in order.
fn places(source: CredentialSource) -> [Place; 2] {
    match source {
        CredentialSource::Leviath => [
            Place::Item(LEVIATH_SERVICE, KeyOrigin::LeviathKeychain),
            Place::Var(SHARED_KEY_ENV),
        ],
        CredentialSource::PolyWright => [
            Place::Var(OWN_KEY_ENV),
            Place::Item(POLYWRIGHT_SERVICE, KeyOrigin::PolyWrightKeychain),
        ],
    }
}

/// A value worth using as a key: trimmed, and not empty.
fn usable(value: Option<String>) -> Option<Secret> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(Secret::new)
}

/// "No such item" is an answer; every other failure means the store could not
/// be read.
fn interpret_get(result: keyring_core::Result<String>) -> Result<Option<Secret>, String> {
    match result {
        Ok(value) => Ok(usable(Some(value))),
        Err(keyring_core::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Write `key` to the item `service` names in `store`.
fn set_password(store: &CredentialStore, service: &str, key: &str) -> Result<(), String> {
    store
        .build(service, META_ACCOUNT, None)
        .and_then(|entry| entry.set_password(key))
        .map_err(|error| error.to_string())
}

/// What the Setup panel says about the key.
fn describe(
    source: CredentialSource,
    found: Option<&KeyOrigin>,
    store_error: Option<&str>,
) -> String {
    match (found, store_error) {
        (Some(KeyOrigin::LeviathKeychain), _) => format!(
            "Using Leviath's key from the OS credential store ({LEVIATH_SERVICE}, {META_ACCOUNT}). \
             {LEVIATH_READS_KEYCHAIN}"
        ),
        (Some(KeyOrigin::PolyWrightKeychain), _) => format!(
            "Using PolyWright's own key from the OS credential store \
             ({POLYWRIGHT_SERVICE}, {META_ACCOUNT})."
        ),
        (Some(KeyOrigin::Environment(name)), None) => format!("Using the key in {name}."),
        (Some(KeyOrigin::Environment(name)), Some(error)) => {
            format!("Using the key in {name}. The OS credential store could not be read ({error}).")
        }
        (None, error) => missing(source, error),
    }
}

/// What to say when no key was found for `source`.
fn missing(source: CredentialSource, store_error: Option<&str>) -> String {
    match (source, store_error) {
        (CredentialSource::Leviath, None) => format!(
            "No API key found: there is no Leviath item in the OS credential store \
             ({LEVIATH_SERVICE}, {META_ACCOUNT}) and {SHARED_KEY_ENV} is not set. \
             {LEVIATH_KEEPS_FILES} Or enter a key in Settings."
        ),
        (CredentialSource::Leviath, Some(error)) => format!(
            "The OS credential store could not be read ({error}), and {SHARED_KEY_ENV} is not \
             set. Unlock the credential store, or set {SHARED_KEY_ENV}."
        ),
        (CredentialSource::PolyWright, None) => format!(
            "No API key found: {OWN_KEY_ENV} is not set and there is no PolyWright item in the \
             OS credential store ({POLYWRIGHT_SERVICE}, {META_ACCOUNT}). Enter a key in \
             Settings, or set {OWN_KEY_ENV}."
        ),
        (CredentialSource::PolyWright, Some(error)) => format!(
            "{OWN_KEY_ENV} is not set, and the OS credential store could not be read ({error}). \
             Unlock the credential store, or set {OWN_KEY_ENV}."
        ),
    }
}

/// The platform's credential store (Keychain, Credential Manager or the
/// Secret Service), the one Leviath uses.
///
/// keyring 4 installs it as keyring-core's process default the first time it
/// is asked, which builds a handle and reads nothing. Branch-free, so it
/// covers the same on every OS whether or not the store is usable; what the
/// answer means is decided by [`opened`].
fn platform_store() -> Result<Arc<CredentialStore>, String> {
    let init_error = keyring::Entry::store_status()
        .as_ref()
        .err()
        .map(ToString::to_string);
    opened(init_error, keyring_core::get_default_store())
}

/// The installed store, or why there is none.
fn opened(
    init_error: Option<String>,
    store: Option<Arc<CredentialStore>>,
) -> Result<Arc<CredentialStore>, String> {
    match (store, init_error) {
        (Some(store), _) => Ok(store),
        (None, Some(error)) => Err(error),
        (None, None) => Err("this system has no OS credential store".to_string()),
    }
}

/// The process environment's value for `name`.
fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[cfg(test)]
mod tests;
