//! The credential stores behind [`super::LayeredCredentials`]: PolyWright's
//! own items in the OS store, through keyring-core, and Leviath's keychain,
//! read through Leviath's own loader; each read watched, so one waiting on a
//! consent prompt is announced.

use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use keyring_core::CredentialStore;
use polywright_backend::SlowRead;
use polywright_core::Secret;

/// Who hears of a slow read, how long a read may take first, and the words
/// for which operating system.
#[derive(Clone)]
pub(crate) struct Watch {
    /// Who hears, once someone asked to.
    pub(crate) announce: Option<SlowRead>,
    /// How long a read takes before it is announced.
    pub(crate) after: Duration,
    /// The operating system, as [`std::env::consts::OS`] names it.
    pub(crate) os: &'static str,
}

impl Watch {
    /// Run `read` of the item `what` names, announcing it if it is still
    /// running after [`Watch::after`].
    pub(crate) fn read<T>(&self, what: &str, read: &dyn Fn() -> T) -> T {
        match &self.announce {
            Some(announce) => {
                let announce = Arc::clone(announce);
                let text = slow_read_text(what, self.os);
                watched(self.after, Box::new(move || announce(text)), read)
            }
            None => read(),
        }
    }
}

/// What a slow read of the item `what` names is announced with, in the
/// words for `os`.
pub fn slow_read_text(what: &str, os: &str) -> String {
    match os {
        "macos" => format!(
            "Reading a model provider's key from the keychain ({what}): approve the macOS \
             prompt if one appears."
        ),
        _ => format!(
            "Reading a model provider's key from the OS credential store ({what}): approve \
             the system prompt if one appears."
        ),
    }
}

/// What giving up on a read of the item `what` names is announced with, in
/// the words for `os`.
pub fn gave_up_text(what: &str, os: &str) -> String {
    match os {
        "macos" => format!(
            "The keychain did not answer for a model provider's key ({what}), so PolyWright is \
             going on without it. To use that key, approve the macOS prompt; your next message \
             picks it up."
        ),
        _ => format!(
            "The OS credential store did not answer for a model provider's key ({what}), so \
             PolyWright is going on without it. To use that key, approve the system prompt; \
             your next message picks it up."
        ),
    }
}

/// Run `read`, calling `announce` (on a thread of its own) if it is still
/// running after `after`.
pub(crate) fn watched<T>(
    after: Duration,
    announce: Box<dyn FnOnce() + Send>,
    read: &dyn Fn() -> T,
) -> T {
    let (done, finished) = mpsc::channel::<()>();
    let watcher = std::thread::spawn(move || {
        if finished.recv_timeout(after) == Err(RecvTimeoutError::Timeout) {
            announce();
        }
    });
    let value = read();
    drop(done);
    // The watcher returns as soon as `done` is dropped, unless it is
    // announcing, which takes no time.
    let _ = watcher.join();
    value
}

/// Leviath's keychain with every read watched.
pub(crate) struct WatchedStore {
    /// The store.
    pub(crate) inner: Arc<dyn leviath_core::CredentialStore>,
    /// How reads are watched.
    pub(crate) watch: Watch,
}

impl leviath_core::CredentialStore for WatchedStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let what = format!("{}, {account}", leviath_core::credentials::SERVICE);
        self.watch.read(&what, &|| self.inner.get(account))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.inner.set(account, secret)
    }

    fn delete(&self, account: &str) -> Result<bool, String> {
        self.inner.delete(account)
    }
}

/// A value worth using as a key: trimmed, and not empty.
pub(crate) fn usable(value: Option<String>) -> Option<Secret> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(Secret::new)
}

/// The key filed under `service` and `account` in `store`, `None` when there
/// is none, or why the store could not be read. "No such item" is an
/// answer; every other failure means the store could not be read.
pub(crate) fn get_password(
    store: &CredentialStore,
    service: &str,
    account: &str,
) -> Result<Option<Secret>, String> {
    let read = store
        .build(service, account, None)
        .and_then(|entry| entry.get_password());
    match read {
        Ok(value) => Ok(usable(Some(value))),
        Err(keyring_core::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Write `key` to the item `service` and `account` name in `store`.
pub(crate) fn set_password(
    store: &CredentialStore,
    service: &str,
    account: &str,
    key: &str,
) -> Result<(), String> {
    store
        .build(service, account, None)
        .and_then(|entry| entry.set_password(key))
        .map_err(|error| error.to_string())
}

/// Delete the item `service` and `account` name in `store`; whether there
/// was one.
pub(crate) fn delete_password(
    store: &CredentialStore,
    service: &str,
    account: &str,
) -> Result<bool, String> {
    let deleted = store
        .build(service, account, None)
        .and_then(|entry| entry.delete_credential());
    match deleted {
        Ok(()) => Ok(true),
        Err(keyring_core::Error::NoEntry) => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

/// The platform's credential store (Keychain, Credential Manager or the
/// Secret Service) for PolyWright's own items.
///
/// keyring 4 installs it as keyring-core's process default the first time it
/// is asked, which builds a handle and reads nothing. Branch-free, so it
/// covers the same on every OS whether or not the store is usable; what the
/// answer means is decided by [`opened`].
pub(crate) fn platform_store() -> Result<Arc<CredentialStore>, String> {
    let init_error = keyring::Entry::store_status()
        .as_ref()
        .err()
        .map(ToString::to_string);
    opened(init_error, keyring_core::get_default_store())
}

/// The installed store, or why there is none.
pub(crate) fn opened(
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
pub(crate) fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}
