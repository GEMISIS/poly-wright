//! Finding the Meta API key in the OS credential store and the environment.
//!
//! Two lookup orders, one per [`CredentialSource`]:
//!
//! - **Leviath** (the default): Leviath's own item (`dev.leviath.lev`,
//!   `provider/meta`), then `META_AI_API_KEY`, the variable Leviath reads.
//! - **PolyWright**: `POLYWRIGHT_META_AI_API_KEY`, then PolyWright's item
//!   (`dev.polywright.app`, `provider/meta`).
//!
//! The sandbox ([`KeyScope::for_profile`]) never reads or writes
//! Leviath's item, keeps its own key under `dev.polywright.app.profile.sandbox`,
//! and ignores keys in the environment, so its first-run setup really starts
//! clean.
//!
//! A *missing* item and an *unreadable* store are different answers. A locked
//! keychain reported as "no key" would send the user to paste a key they
//! already have; it is reported as [`CredentialError::StoreUnavailable`]
//! instead, and the status detail says to unlock the store.
//!
//! The OS may ask the user before a read: macOS shows a keychain prompt
//! before PolyWright reads an item another app filed, and the read waits on
//! it. Once someone asks to hear of that
//! ([`CredentialProvider::announce_slow_reads`]), a read of an item that is
//! still waiting after [`SLOW_READ`] is announced, in words that say to
//! approve the prompt, so the wait never looks like a hang.
//!
//! Every read and write goes through the injected [`StoreOpener`] and
//! [`EnvReader`], so tests drive this module against keyring-core's in-memory
//! mock store and a fake environment, and never reach the OS store or the
//! process environment. [`KeyringCredentials::system`] wires in the real ones.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use keyring_core::CredentialStore;
use polywright_backend::{
    CredentialError, CredentialProvider, CredentialStatus, KeyOrigin, SlowRead,
};
use polywright_core::Secret;
use polywright_core::profile::{Profile, SANDBOX_NAME};
use polywright_core::settings::CredentialSource;

use crate::{LEVIATH_SERVICE, META_ACCOUNT, OWN_KEY_ENV, POLYWRIGHT_SERVICE, SHARED_KEY_ENV};

/// Reads one environment variable: its value, or `None` when it is unset.
pub type EnvReader = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Opens the credential store keys are read from and written to, or says why
/// it cannot. Called on every access, so a store that becomes available later
/// is picked up.
pub type StoreOpener = Box<dyn Fn() -> Result<Arc<CredentialStore>, String> + Send + Sync>;

/// How long a read from the OS credential store may take before it is
/// announced as possibly waiting on a prompt. A read the OS lets through
/// takes milliseconds; a prompt waits on a person.
pub const SLOW_READ: Duration = Duration::from_millis(300);

/// What Leviath does with keys, for a user whose Leviath key PolyWright cannot see.
const LEVIATH_KEEPS_FILES: &str = "Leviath keeps its keys in its own config file unless \
     `[security] credential_store = \"keychain\"` is set in ~/.leviath/config.toml; \
     `lev auth migrate` moves them into the OS credential store, where PolyWright can share them.";

/// What Leviath does with the shared item, for a user who shares one.
const LEVIATH_READS_KEYCHAIN: &str = "Leviath itself reads this item only when its \
     `[security] credential_store = \"keychain\"`; `lev auth migrate` moves its keys there.";

/// Which items and variables a lookup may use: the real installation's, or
/// the sandbox's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyScope {
    /// The service PolyWright's own item is filed under.
    own: String,
    /// Leviath's item, which only the real installation reads.
    leviath: Option<&'static str>,
    /// Whether keys in the environment count.
    env: bool,
}

impl KeyScope {
    /// The real installation: PolyWright's item, Leviath's item and the
    /// environment.
    pub fn real() -> Self {
        Self {
            own: POLYWRIGHT_SERVICE.to_string(),
            leviath: Some(LEVIATH_SERVICE),
            env: true,
        }
    }

    /// The places `profile` may use: [`KeyScope::real`] for the real
    /// installation; for the sandbox, its own item
    /// (`dev.polywright.app.profile.sandbox`), never Leviath's, and never the
    /// environment.
    pub fn for_profile(profile: &Profile) -> Self {
        match profile.as_sandbox() {
            None => Self::real(),
            Some(_) => Self {
                own: format!("{POLYWRIGHT_SERVICE}.profile.{SANDBOX_NAME}"),
                leviath: None,
                env: false,
            },
        }
    }

    /// The service PolyWright's own item is filed under.
    pub fn own_service(&self) -> &str {
        &self.own
    }

    /// Every service a lookup in this scope may read: the only items it can
    /// ever touch.
    pub fn services(&self) -> Vec<&str> {
        std::iter::once(self.own.as_str())
            .chain(self.leviath)
            .collect()
    }
}

/// Credentials from the OS credential store and the environment.
pub struct KeyringCredentials {
    open: StoreOpener,
    env: EnvReader,
    scope: KeyScope,
    /// Who hears of a slow read, once someone asked to.
    announce: Mutex<Option<SlowRead>>,
    /// How long a read takes before it is announced.
    slow_after: Duration,
    /// The operating system, as [`std::env::consts::OS`] names it, for
    /// what the announcement calls the store.
    os: &'static str,
}

impl KeyringCredentials {
    /// Credentials read from the OS store and the process environment, as
    /// the real installation reads them.
    ///
    /// Nothing touches the OS store until a key is looked up or stored, so
    /// this is safe to build on any thread.
    pub fn system() -> Self {
        Self::system_in(KeyScope::real())
    }

    /// [`KeyringCredentials::system`], limited to `scope`.
    pub fn system_in(scope: KeyScope) -> Self {
        Self::new(Box::new(platform_store), Box::new(process_env)).in_scope(scope)
    }

    /// Credentials kept in `store`, such as keyring-core's mock store, with
    /// environment variables read through `env`.
    pub fn with_store(store: Arc<CredentialStore>, env: EnvReader) -> Self {
        Self::new(Box::new(move || Ok(Arc::clone(&store))), env)
    }

    /// Credentials in whatever store `open` opens, with environment variables
    /// read through `env`, as the real installation reads them.
    pub fn new(open: StoreOpener, env: EnvReader) -> Self {
        Self {
            open,
            env,
            scope: KeyScope::real(),
            announce: Mutex::new(None),
            slow_after: SLOW_READ,
            os: std::env::consts::OS,
        }
    }

    /// These credentials, announcing a read that takes longer than `after`,
    /// in the words for `os`; for tests.
    pub fn slow_after(self, after: Duration, os: &'static str) -> Self {
        Self {
            slow_after: after,
            os,
            ..self
        }
    }

    /// These credentials, using only what `scope` allows.
    pub fn in_scope(self, scope: KeyScope) -> Self {
        Self { scope, ..self }
    }

    /// Delete PolyWright's own item in this scope, for resetting a sandbox.
    /// Answers whether there was one.
    pub fn forget(&self) -> Result<bool, CredentialError> {
        let service = self.scope.own_service();
        let deleted = (self.open)().and_then(|store| delete_password(store.as_ref(), service));
        deleted.map_err(|error| {
            CredentialError::StoreUnavailable(format!(
                "could not delete the key in the OS credential store ({service}, {META_ACCOUNT}): {error}"
            ))
        })
    }

    /// Look in each place `source` names, in order, stopping at the first key.
    fn lookup(&self, source: CredentialSource) -> Lookup {
        let mut store_error = None;
        for place in places(&self.scope, source) {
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
    fn read(&self, place: Place<'_>) -> Result<Option<(Secret, KeyOrigin)>, String> {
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
        let read = || {
            let store = (self.open)()?;
            interpret_get(
                store
                    .build(service, META_ACCOUNT, None)
                    .and_then(|entry| entry.get_password()),
            )
        };
        let announce = self
            .announce
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match announce {
            Some(announce) => {
                let text = slow_read_text(service, self.os);
                watched(self.slow_after, Box::new(move || announce(text)), &read)
            }
            None => read(),
        }
    }

    /// What the Setup panel says about the key.
    fn describe(
        &self,
        source: CredentialSource,
        found: Option<&KeyOrigin>,
        store_error: Option<&str>,
    ) -> String {
        let own = self.scope.own_service();
        match (found, store_error) {
            (Some(KeyOrigin::LeviathKeychain), _) => format!(
                "Using Leviath's key from the OS credential store ({LEVIATH_SERVICE}, \
                 {META_ACCOUNT}). {LEVIATH_READS_KEYCHAIN}"
            ),
            (Some(KeyOrigin::LeviathFile), _) => {
                "Using the key in Leviath's own credentials file.".to_string()
            }
            (Some(KeyOrigin::PolyWrightKeychain), _) => format!(
                "Using PolyWright's own key from the OS credential store ({own}, {META_ACCOUNT})."
            ),
            (Some(KeyOrigin::Environment(name)), None) => format!("Using the key in {name}."),
            (Some(KeyOrigin::Environment(name)), Some(error)) => format!(
                "Using the key in {name}. The OS credential store could not be read ({error})."
            ),
            (None, error) => self.missing(source, error),
        }
    }

    /// What to say when no key was found for `source`.
    fn missing(&self, source: CredentialSource, store_error: Option<&str>) -> String {
        let own = self.scope.own_service();
        match (source, store_error, self.scope.leviath, self.scope.env) {
            (CredentialSource::Leviath, None, Some(leviath), _) => format!(
                "No API key found: there is no Leviath item in the OS credential store \
                 ({leviath}, {META_ACCOUNT}) and {SHARED_KEY_ENV} is not set. \
                 {LEVIATH_KEEPS_FILES} Or enter a key in Settings."
            ),
            (CredentialSource::Leviath, None, None, _) => {
                "No API key found: the sandbox doesn't read Leviath's item in the OS \
                 credential store or keys in the environment. Enter a key in Settings."
                    .to_string()
            }
            (CredentialSource::Leviath, Some(error), _, _) => format!(
                "The OS credential store could not be read ({error}), and {SHARED_KEY_ENV} is \
                 not set. Unlock the credential store, or set {SHARED_KEY_ENV}."
            ),
            (CredentialSource::PolyWright, None, _, true) => format!(
                "No API key found: {OWN_KEY_ENV} is not set and there is no PolyWright item in \
                 the OS credential store ({own}, {META_ACCOUNT}). Enter a key in Settings, or \
                 set {OWN_KEY_ENV}."
            ),
            (CredentialSource::PolyWright, None, _, false) => format!(
                "No API key found: there is no PolyWright item for the sandbox in the \
                 OS credential store ({own}, {META_ACCOUNT}). Enter a key in Settings."
            ),
            (CredentialSource::PolyWright, Some(error), _, true) => format!(
                "{OWN_KEY_ENV} is not set, and the OS credential store could not be read \
                 ({error}). Unlock the credential store, or set {OWN_KEY_ENV}."
            ),
            (CredentialSource::PolyWright, Some(error), _, false) => format!(
                "The OS credential store could not be read ({error}). Unlock the credential \
                 store."
            ),
        }
    }
}

impl CredentialProvider for KeyringCredentials {
    fn status(&self, source: CredentialSource) -> CredentialStatus {
        let lookup = self.lookup(source);
        let found = lookup.found.map(|(_, origin)| origin);
        let detail = self.describe(source, found.as_ref(), lookup.store_error.as_deref());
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
        let detail = self.describe(source, None, store_error.as_deref());
        Err(match store_error {
            Some(_) => CredentialError::StoreUnavailable(detail),
            None => CredentialError::Missing(detail),
        })
    }

    fn announce_slow_reads(&self, announce: SlowRead) {
        *self.announce.lock().unwrap_or_else(PoisonError::into_inner) = Some(announce);
    }

    fn store(&self, key: &Secret) -> Result<(), CredentialError> {
        let value = key.expose().trim();
        if value.is_empty() {
            return Err(CredentialError::Missing(
                "the key is empty, so nothing was saved".to_string(),
            ));
        }
        let service = self.scope.own_service();
        let saved = (self.open)().and_then(|store| set_password(store.as_ref(), service, value));
        saved.map_err(|error| {
            CredentialError::StoreUnavailable(format!(
                "could not save the key in the OS credential store ({service}, {META_ACCOUNT}): {error}"
            ))
        })
    }
}

/// What a slow read of the item filed under `service` is announced with, in
/// the words for `os`.
pub fn slow_read_text(service: &str, os: &str) -> String {
    match os {
        "macos" => format!(
            "Reading the Meta key from the keychain ({service}): approve the macOS prompt if \
             one appears."
        ),
        _ => format!(
            "Reading the Meta key from the OS credential store ({service}): approve the \
             system prompt if one appears."
        ),
    }
}

/// Run `read`, calling `announce` (on a thread of its own) if it is still
/// running after `after`.
fn watched<T>(after: Duration, announce: Box<dyn FnOnce() + Send>, read: &dyn Fn() -> T) -> T {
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

/// Where a key may be.
enum Place<'a> {
    /// An item in the OS credential store, under this service.
    Item(&'a str, KeyOrigin),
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

/// Where `source` looks in `scope`, in order.
fn places(scope: &KeyScope, source: CredentialSource) -> Vec<Place<'_>> {
    let var = |name| scope.env.then_some(Place::Var(name));
    match source {
        CredentialSource::Leviath => scope
            .leviath
            .map(|service| Place::Item(service, KeyOrigin::LeviathKeychain))
            .into_iter()
            .chain(var(SHARED_KEY_ENV))
            .collect(),
        CredentialSource::PolyWright => var(OWN_KEY_ENV)
            .into_iter()
            .chain([Place::Item(&scope.own, KeyOrigin::PolyWrightKeychain)])
            .collect(),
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

/// Delete the item `service` names in `store`; whether there was one.
fn delete_password(store: &CredentialStore, service: &str) -> Result<bool, String> {
    let deleted = store
        .build(service, META_ACCOUNT, None)
        .and_then(|entry| entry.delete_credential());
    match deleted {
        Ok(()) => Ok(true),
        Err(keyring_core::Error::NoEntry) => Ok(false),
        Err(error) => Err(error.to_string()),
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
