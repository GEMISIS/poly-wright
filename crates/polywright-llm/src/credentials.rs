//! The user's model provider credentials, in two layers.
//!
//! - **Leviath's own** (layer A): read the way `lev` reads them, by Leviath's
//!   own loader ([`load_user_creds`]): its `config.toml`, then the
//!   environment, then, when the config says `credential_store =
//!   "keychain"` and a key is still missing, Leviath's keychain. Sign-ins
//!   (ChatGPT through the `codex` provider) are Leviath's grants file, or its
//!   keychain in keychain mode.
//! - **PolyWright's own** (layer B): one item per provider in the OS
//!   credential store, under PolyWright's own service, filed under the
//!   account Leviath uses for that provider (`provider/openrouter`).
//!
//! Layer A wins; layer B fills the gaps. A key the user stores in PolyWright
//! goes to layer B only: sharing it with Leviath is the backend's to do,
//! through Leviath's own settings.
//!
//! The sandbox ([`CredsScope::for_profile`]) reads the sandbox's own Leviath
//! home, never the environment and never Leviath's keychain, and keeps its
//! own items under a service of its own, so its first-run setup really
//! starts clean.
//!
//! A *missing* item and an *unreadable* store are different answers: a
//! locked keychain is reported as [`CredentialError::StoreUnavailable`], so
//! the user is told to unlock it rather than to paste a key they have.
//!
//! The OS may ask the user before a read. Once someone asks to hear of that
//! ([`CredentialProvider::announce_slow_reads`]), a read still waiting after
//! [`SLOW_READ`] is announced, in words that say to approve the prompt.
//!
//! Every store, the environment and Leviath's keychain are injected, so tests
//! drive this module against keyring-core's mock store, Leviath's memory
//! store, a temporary Leviath home and a fake environment.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use keyring_core::CredentialStore;
use leviath_core::{CredentialStoreKind, provider_account};
use leviath_providers::ProviderAuthStore;
use leviath_runtime::user_creds::{
    KeyOrigin as LeviathOrigin, UserCreds, UserCredsSource, load_user_creds,
};
use polywright_backend::{
    CredentialError, CredentialProvider, KeyOrigin, ProviderSecret, ProviderSecrets,
    RoutingDefaults, SlowRead,
};
use polywright_core::capability::ProviderAuth;
use polywright_core::profile::{Profile, SANDBOX_NAME};
use polywright_core::setup::ProviderCredential;
use polywright_core::{Secret, providers};

use crate::POLYWRIGHT_SERVICE;

mod stores;

pub use stores::slow_read_text;
use stores::{Watch, WatchedStore, delete_password, get_password, set_password};

/// Reads one environment variable: its value, or `None` when it is unset.
pub type EnvReader = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Opens the OS credential store PolyWright's own keys are read from and
/// written to, or says why it cannot. Called on every access, so a store that
/// becomes available later is picked up.
pub type StoreOpener = Box<dyn Fn() -> Result<Arc<CredentialStore>, String> + Send + Sync>;

/// Opens Leviath's keychain, or says why it cannot. Called only when
/// Leviath's config keeps its secrets there and one is still missing.
pub type LeviathKeychain =
    Box<dyn Fn() -> Result<Arc<dyn leviath_core::CredentialStore>, String> + Send + Sync>;

/// How long a read from the OS credential store may take before it is
/// announced as possibly waiting on a prompt. A read the OS lets through
/// takes milliseconds; a prompt waits on a person.
pub const SLOW_READ: Duration = Duration::from_millis(300);

/// The providers that sign in through a browser rather than take a key.
const SIGN_INS: [&str; 2] = [
    leviath_providers::codex::PROVIDER_NAME,
    leviath_providers::grok::PROVIDER_NAME,
];

/// Whether `provider` signs in through a browser rather than taking a key.
pub(crate) fn signs_in(provider: &str) -> bool {
    SIGN_INS.contains(&provider)
}

/// Where credentials may be read from: the real installation's places, or
/// the sandbox's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredsScope {
    /// Leviath's data folder, whose `config.toml` and grants file are layer
    /// A; `None` when there is no home folder to find it in.
    pub leviath_data_dir: Option<PathBuf>,
    /// Whether keys in the environment count.
    pub env: bool,
    /// The service PolyWright's own items are filed under.
    pub own_service: String,
}

impl CredsScope {
    /// The real installation: Leviath's own data folder (`LEVIATH_HOME`
    /// honoured), the environment, and PolyWright's own items.
    pub fn real() -> Self {
        Self {
            leviath_data_dir: leviath_core::data_dir(),
            env: true,
            own_service: POLYWRIGHT_SERVICE.to_string(),
        }
    }

    /// The places `profile` may use on the operating system named `os`:
    /// [`CredsScope::real`] for the real installation; for the sandbox, the
    /// sandbox's own Leviath home, never the environment, and items of its
    /// own (`dev.polywright.app.profile.sandbox`).
    pub fn for_profile(profile: &Profile, os: &str) -> Self {
        match profile.as_sandbox() {
            None => Self::real(),
            Some(sandbox) => Self {
                leviath_data_dir: Some(sandbox.leviath_home(os).home.join(".leviath")),
                env: false,
                own_service: format!("{POLYWRIGHT_SERVICE}.profile.{SANDBOX_NAME}"),
            },
        }
    }

    /// The service PolyWright's own items are filed under.
    pub fn own_service(&self) -> &str {
        &self.own_service
    }
}

/// Credentials from Leviath's own settings, and PolyWright's own items in
/// the OS credential store.
pub struct LayeredCredentials {
    scope: CredsScope,
    open: StoreOpener,
    env: EnvReader,
    leviath_keychain: Option<LeviathKeychain>,
    /// Who hears of a slow read, once someone asked to.
    announce: Mutex<Option<SlowRead>>,
    /// PolyWright's own keys as last read, by provider: `None` for one known
    /// to have none.
    own: Mutex<BTreeMap<String, Option<Secret>>>,
    /// How long a read takes before it is announced.
    slow_after: Duration,
    /// The operating system, as [`std::env::consts::OS`] names it, for what
    /// an announcement calls the store.
    os: &'static str,
}

/// What Leviath's own settings said, or why they could not be read.
type LayerA = Result<UserCreds, String>;

impl LayeredCredentials {
    /// Credentials in `scope`, with PolyWright's items in the OS store, the
    /// process environment, and Leviath's keychain opened by
    /// `leviath_keychain` (`None` never opens it).
    ///
    /// Nothing is read until a credential is asked for, so this is safe to
    /// build on any thread.
    pub fn system_in(scope: CredsScope, leviath_keychain: Option<LeviathKeychain>) -> Self {
        Self::new(
            scope,
            Box::new(stores::platform_store),
            Box::new(stores::process_env),
            leviath_keychain,
        )
    }

    /// Credentials in `scope`, with PolyWright's items in whatever store
    /// `open` opens, environment variables read through `env`, and Leviath's
    /// keychain opened by `leviath_keychain`.
    pub fn new(
        scope: CredsScope,
        open: StoreOpener,
        env: EnvReader,
        leviath_keychain: Option<LeviathKeychain>,
    ) -> Self {
        Self {
            scope,
            open,
            env,
            leviath_keychain,
            announce: Mutex::new(None),
            own: Mutex::new(BTreeMap::new()),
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

    /// The scope these credentials read in.
    pub fn scope(&self) -> &CredsScope {
        &self.scope
    }

    /// Delete every one of PolyWright's own items in this scope, for
    /// resetting a sandbox. Answers whether there were any.
    pub fn forget_own(&self) -> Result<bool, CredentialError> {
        let mut any = false;
        for provider in own_providers() {
            any |= self.forget(provider)?;
        }
        Ok(any)
    }

    /// How reads are watched just now.
    fn watch(&self) -> Watch {
        Watch {
            announce: self
                .announce
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
            after: self.slow_after,
            os: self.os,
        }
    }

    /// Leviath's keychain, its reads watched, or why it cannot be opened.
    fn leviath_store(&self) -> Result<Arc<dyn leviath_core::CredentialStore>, String> {
        let open = self
            .leviath_keychain
            .as_ref()
            .ok_or_else(|| "this scope never reads Leviath's keychain".to_string())?;
        let inner = open()?;
        Ok(Arc::new(WatchedStore {
            inner,
            watch: self.watch(),
        }))
    }

    /// Layer A: what Leviath's own settings say, as `lev` reads them.
    fn layer_a(&self) -> LayerA {
        let Some(data_dir) = self.scope.leviath_data_dir.clone() else {
            return Err("there is no home folder to find Leviath's settings in".to_string());
        };
        let env = |name: &str| (self.env)(name);
        let keychain = || self.leviath_store();
        let source = UserCredsSource {
            data_dir,
            config_path: None,
            env: self
                .scope
                .env
                .then_some(&env as &dyn Fn(&str) -> Option<String>),
            keychain: self.leviath_keychain.as_ref().map(|_| {
                &keychain as &dyn Fn() -> Result<Arc<dyn leviath_core::CredentialStore>, String>
            }),
        };
        load_user_creds(&source).map_err(|error| error.to_string())
    }

    /// The sign-ins layer A holds, from Leviath's grants file, or its
    /// keychain in keychain mode. Empty when none can be read.
    fn grants(&self, a: &UserCreds) -> ProviderAuthStore {
        let keychain = match a.credential_store {
            CredentialStoreKind::Keychain => self.leviath_store().ok(),
            CredentialStoreKind::File => None,
        };
        ProviderAuthStore::load_with(&a.grants_path, keychain.as_deref()).unwrap_or_else(|error| {
            tracing::warn!(%error, "Leviath's sign-ins could not be read");
            ProviderAuthStore::default()
        })
    }

    /// PolyWright's own key for `provider`, `None` when there is none, or
    /// why the store could not be read. Read from the OS store once and kept
    /// until [`CredentialProvider::refresh`]; a store or forget through these
    /// credentials keeps the kept copy right. A failed read is not kept.
    fn own(&self, provider: &str) -> Result<Option<Secret>, String> {
        if let Some(kept) = self.own_kept().get(provider) {
            return Ok(kept.clone());
        }
        let service = self.scope.own_service();
        let account = provider_account(provider);
        let what = format!("{service}, {account}");
        let read = self.watch().read(&what, &|| {
            let store = (self.open)()?;
            get_password(store.as_ref(), service, &account)
        });
        if let Ok(found) = &read {
            self.own_kept().insert(provider.to_string(), found.clone());
        }
        read
    }

    /// PolyWright's own keys as last read, locked.
    fn own_kept(&self) -> MutexGuard<'_, BTreeMap<String, Option<Secret>>> {
        self.own.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is set up for `provider`, given layer A as `a`.
    fn status_in(&self, a: &LayerA, provider: &str) -> ProviderCredential {
        if let Ok(a) = a {
            if let Some(origin) = a.origins.get(provider) {
                return ProviderCredential::Key {
                    origin: origin_of(origin),
                };
            }
            if signs_in(provider) {
                return self.sign_in_status(a, provider);
            }
        }
        match self.own(provider) {
            Ok(Some(_)) => ProviderCredential::Key {
                origin: KeyOrigin::PolyWrightKeychain,
            },
            Ok(None) => ProviderCredential::Missing {
                detail: self.missing(a, provider),
            },
            Err(error) => ProviderCredential::StoreUnavailable {
                detail: format!(
                    "The OS credential store could not be read ({error}). Unlock it, then try \
                     again."
                ),
            },
        }
    }

    /// Whether `provider`, a sign-in, is signed in, by layer A.
    fn sign_in_status(&self, a: &UserCreds, provider: &str) -> ProviderCredential {
        let grant = a
            .creds
            .iter()
            .any(|creds| creds.name == provider)
            .then(|| self.grants(a).get(provider).cloned())
            .flatten();
        match grant {
            Some(grant) => ProviderCredential::Grant {
                account: grant.email.or(grant.account_id),
                plan: grant.plan_type,
            },
            None => ProviderCredential::Missing {
                detail: format!("Not signed in to {}.", name_of(provider)),
            },
        }
    }

    /// What to say when nothing is set up for `provider`.
    fn missing(&self, a: &LayerA, provider: &str) -> String {
        let name = name_of(provider);
        let env = providers::entry(provider)
            .and_then(|entry| entry.env_var)
            .filter(|_| self.scope.env)
            .map(|var| format!(", {var} is not set"))
            .unwrap_or_default();
        match a {
            Ok(_) => format!(
                "No {name} key found: none in Leviath's settings{env}, and none saved in \
                 PolyWright."
            ),
            Err(error) => format!(
                "No {name} key found: Leviath's settings could not be read ({error}){env}, and \
                 none is saved in PolyWright."
            ),
        }
    }

    /// The key for `provider`: layer A's, else PolyWright's own.
    fn key_in(&self, a: &LayerA, provider: &str) -> Result<Secret, CredentialError> {
        let from_a = a.as_ref().ok().and_then(|a| {
            a.creds
                .iter()
                .find(|creds| creds.name == provider)
                .and_then(|creds| stores::usable(creds.api_key.clone()))
        });
        if let Some(key) = from_a {
            return Ok(key);
        }
        match self.own(provider) {
            Ok(Some(key)) => Ok(key),
            Ok(None) => Err(CredentialError::Missing(self.missing(a, provider))),
            Err(error) => Err(CredentialError::StoreUnavailable(error)),
        }
    }
}

impl CredentialProvider for LayeredCredentials {
    fn provider_status(&self, provider: &str) -> ProviderCredential {
        self.status_in(&self.layer_a(), provider)
    }

    fn provider_key(&self, provider: &str) -> Result<Secret, CredentialError> {
        self.key_in(&self.layer_a(), provider)
    }

    /// Store `key` as PolyWright's own for `provider` (layer B).
    fn store_for(&self, provider: &str, key: &Secret) -> Result<KeyOrigin, CredentialError> {
        let value = key.expose().trim();
        if value.is_empty() {
            return Err(CredentialError::Missing(
                "the key is empty, so nothing was saved".to_string(),
            ));
        }
        let service = self.scope.own_service();
        let account = provider_account(provider);
        let saved =
            (self.open)().and_then(|store| set_password(store.as_ref(), service, &account, value));
        // Whatever happened, the next read asks the store what it now holds.
        self.own_kept().remove(provider);
        saved.map(|()| KeyOrigin::PolyWrightKeychain).map_err(|error| {
            CredentialError::StoreUnavailable(format!(
                "could not save the key in the OS credential store ({service}, {account}): {error}"
            ))
        })
    }

    /// Forget PolyWright's own key for `provider` (layer B).
    fn forget(&self, provider: &str) -> Result<bool, CredentialError> {
        let service = self.scope.own_service();
        let account = provider_account(provider);
        let deleted =
            (self.open)().and_then(|store| delete_password(store.as_ref(), service, &account));
        self.own_kept().remove(provider);
        deleted.map_err(|error| {
            CredentialError::StoreUnavailable(format!(
                "could not delete the key in the OS credential store ({service}, {account}): \
                 {error}"
            ))
        })
    }

    /// Read PolyWright's own keys from the OS store again on the next read.
    fn refresh(&self) {
        self.own_kept().clear();
    }

    /// Layer A's providers (a sign-in only while signed in), with
    /// PolyWright's own keys filling the gaps, and Leviath's routing.
    fn secrets(&self) -> Result<ProviderSecrets, CredentialError> {
        let a = self.layer_a();
        let mut secrets = ProviderSecrets {
            reread_cheaply: true,
            ..ProviderSecrets::default()
        };
        match &a {
            Ok(a) => {
                let grants = a
                    .creds
                    .iter()
                    .any(|creds| signs_in(&creds.name))
                    .then(|| self.grants(a));
                secrets.entries = a
                    .creds
                    .iter()
                    .filter(|creds| {
                        !signs_in(&creds.name)
                            || grants
                                .as_ref()
                                .is_some_and(|g| g.get(&creds.name).is_some())
                    })
                    .map(|creds| ProviderSecret {
                        provider: creds.name.clone(),
                        api_key: stores::usable(creds.api_key.clone()),
                        base_url: creds.base_url.clone(),
                        options: creds.options.clone().into_iter().collect(),
                    })
                    .collect();
                secrets.routing = routing(a);
                secrets.reread_cheaply = a.credential_store == CredentialStoreKind::File;
                secrets.capability_cache = Some(a.capability_cache.clone());
            }
            Err(error) => tracing::warn!(%error, "Leviath's settings could not be read"),
        }
        let mut unreadable = None;
        for provider in own_providers() {
            if secrets
                .entries
                .iter()
                .any(|entry| entry.provider == provider)
            {
                continue;
            }
            match self.own(provider) {
                Ok(Some(key)) => secrets.entries.push(ProviderSecret {
                    provider: provider.to_string(),
                    api_key: Some(key),
                    base_url: None,
                    options: BTreeMap::new(),
                }),
                Ok(None) => {}
                Err(error) => unreadable = Some(error),
            }
        }
        match (secrets.entries.is_empty(), unreadable) {
            (true, Some(error)) => Err(CredentialError::StoreUnavailable(error)),
            _ => Ok(secrets),
        }
    }

    /// Every key in either layer and every sign-in's tokens, hidden
    /// providers included.
    fn all_keys(&self) -> Vec<Secret> {
        let a = self.layer_a();
        let mut keys: Vec<Secret> = Vec::new();
        if let Ok(a) = &a {
            keys.extend(
                a.creds
                    .iter()
                    .filter_map(|creds| stores::usable(creds.api_key.clone())),
            );
            if a.creds.iter().any(|creds| signs_in(&creds.name)) {
                for (_, grant) in self.grants(a).entries() {
                    let tokens = [grant.access_token, grant.refresh_token, grant.id_token];
                    keys.extend(tokens.into_iter().filter_map(|t| stores::usable(Some(t))));
                }
            }
        }
        keys.extend(
            own_providers()
                .into_iter()
                .filter_map(|provider| self.own(provider).ok().flatten()),
        );
        keys
    }

    fn announce_slow_reads(&self, announce: SlowRead) {
        *self.announce.lock().unwrap_or_else(PoisonError::into_inner) = Some(announce);
    }
}

/// The providers PolyWright keeps a key of its own for: every catalog
/// provider that takes one, shown or not.
fn own_providers() -> Vec<&'static str> {
    providers::CATALOG
        .iter()
        .filter(|entry| entry.auth == ProviderAuth::ApiKey)
        .map(|entry| entry.id)
        .collect()
}

/// The name to say for `provider`: its catalog name, or its id.
fn name_of(provider: &str) -> &str {
    providers::entry(provider).map_or(provider, |entry| entry.name)
}

/// Where a layer A key came from, as PolyWright says it.
fn origin_of(origin: &LeviathOrigin) -> KeyOrigin {
    match origin {
        LeviathOrigin::File => KeyOrigin::LeviathFile,
        LeviathOrigin::Env(name) => KeyOrigin::Environment(name.clone()),
        LeviathOrigin::Keychain => KeyOrigin::LeviathKeychain,
    }
}

/// Leviath's routing defaults, as the backend carries them.
fn routing(a: &UserCreds) -> RoutingDefaults {
    let defaults = &a.defaults;
    RoutingDefaults {
        provider: Some(defaults.provider.clone()).filter(|p| !p.is_empty()),
        provider_order: defaults.provider_order.clone(),
        fallback_order: defaults
            .fallback_order
            .iter()
            .map(ToString::to_string)
            .collect(),
        override_model: defaults.override_model.clone(),
        fallback_model: defaults.fallback_model.clone(),
    }
}

#[cfg(test)]
mod tests;
