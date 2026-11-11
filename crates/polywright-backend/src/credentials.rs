//! Finding the model API key.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use polywright_core::Secret;
use polywright_core::setup::{KeyOrigin, ProviderCredential};

/// Why a key could not be read or stored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CredentialError {
    /// No key is configured where PolyWright looked.
    #[error("no API key is configured: {0}")]
    Missing(String),
    /// The OS credential store refused or is locked.
    #[error("the OS credential store is unavailable: {0}")]
    StoreUnavailable(String),
}

/// One provider's stored credential, as Leviath's own provider code reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSecret {
    /// The provider's id.
    pub provider: String,
    /// Its API key, when it has one.
    pub api_key: Option<Secret>,
    /// The base URL it is pointed at, when not the default.
    pub base_url: Option<String>,
    /// Anything else it takes, by name.
    pub options: BTreeMap<String, String>,
}

/// The routing defaults Leviath keeps beside its credentials.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoutingDefaults {
    /// The providers a bare model name tries, best first. The first is the
    /// one Leviath asks the override and fallback models of.
    pub provider_order: Vec<String>,
    /// The providers tried when the first fails, best first.
    pub fallback_order: Vec<String>,
    /// A model that overrides every other choice.
    pub override_model: Option<String>,
    /// The model to fall back to.
    pub fallback_model: Option<String>,
}

/// Everything Leviath holds about providers, read in one go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderSecrets {
    /// Each provider's credential.
    pub entries: Vec<ProviderSecret>,
    /// The routing defaults.
    pub routing: RoutingDefaults,
    /// Whether reading this again is cheap (no consent prompt, no program
    /// started), so a caller may reread rather than cache.
    pub reread_cheaply: bool,
    /// Leviath's shared cache of what each provider's listing said about its
    /// models, when there is a Leviath data folder to hold one.
    pub capability_cache: Option<PathBuf>,
}

/// Hears, in a sentence the user can read, that a read from the OS
/// credential store is taking long enough that the OS may be asking the
/// user to allow it.
pub type SlowRead = Arc<dyn Fn(String) + Send + Sync>;

/// Finds and stores each model provider's credential. Every method may touch
/// the OS credential store, which can show a consent prompt, so call it only
/// from the worker, never the UI thread.
///
/// Every method has a default that knows nothing, so an implementor names
/// only what it can answer.
pub trait CredentialProvider: Send + Sync {
    /// What is set up for `provider`. Missing unless the implementor knows.
    fn provider_status(&self, provider: &str) -> ProviderCredential {
        ProviderCredential::Missing {
            detail: format!("nothing is set up for {provider}"),
        }
    }
    /// The API key for `provider`. Missing unless the implementor knows.
    fn provider_key(&self, provider: &str) -> Result<Secret, CredentialError> {
        Err(CredentialError::Missing(provider.to_string()))
    }
    /// Store `key` for `provider`, and say where it went.
    fn store_for(&self, provider: &str, key: &Secret) -> Result<KeyOrigin, CredentialError> {
        let _ = key;
        Err(CredentialError::StoreUnavailable(format!(
            "cannot store a key for {provider}"
        )))
    }
    /// Forget what is stored for `provider`; whether there was anything.
    fn forget(&self, provider: &str) -> Result<bool, CredentialError> {
        let _ = provider;
        Ok(false)
    }
    /// Everything Leviath holds about providers.
    fn secrets(&self) -> Result<ProviderSecrets, CredentialError> {
        Ok(ProviderSecrets::default())
    }
    /// Every key held, for scrubbing from anything that is logged or shown.
    fn all_keys(&self) -> Vec<Secret> {
        Vec::new()
    }
    /// Drop whatever is kept between reads, so the next read goes back to
    /// the stores: the user may have changed a key elsewhere. A provider that
    /// keeps nothing has nothing to drop, which is the default.
    fn refresh(&self) {}
    /// From now on, tell `announce` whenever a read from the OS credential
    /// store is slow enough that the OS may be asking the user to allow it
    /// (macOS asks before PolyWright reads an item another app filed), so a
    /// wait on that prompt never looks like a hang. A provider that never
    /// prompts has nothing to say, which is the default.
    fn announce_slow_reads(&self, announce: SlowRead) {
        let _ = announce;
    }
}

/// The key PolyWright's own item keeps for `provider` when Leviath holds
/// none for it: what `credentials` finds is PolyWright's own item, so
/// Leviath's settings had nothing. `None` otherwise.
pub fn own_only_key(credentials: &dyn CredentialProvider, provider: &str) -> Option<Secret> {
    let own = matches!(
        credentials.provider_status(provider),
        ProviderCredential::Key {
            origin: KeyOrigin::PolyWrightKeychain
        }
    );
    own.then(|| credentials.provider_key(provider).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Quiet;

    /// Holds one key, found where `origin` says.
    struct Holding(KeyOrigin, bool);

    impl CredentialProvider for Holding {
        fn provider_status(&self, _provider: &str) -> ProviderCredential {
            ProviderCredential::Key {
                origin: self.0.clone(),
            }
        }
        fn provider_key(&self, provider: &str) -> Result<Secret, CredentialError> {
            match self.1 {
                true => Ok(Secret::new("sk-own".to_string())),
                false => Err(CredentialError::Missing(provider.to_string())),
            }
        }
    }

    #[test]
    fn only_a_key_polywright_alone_keeps_is_its_own_only() {
        let own = Holding(KeyOrigin::PolyWrightKeychain, true);
        assert_eq!(
            own_only_key(&own, "openrouter").map(|key| key.expose().to_string()),
            Some("sk-own".to_string())
        );
        let unreadable = Holding(KeyOrigin::PolyWrightKeychain, false);
        assert_eq!(own_only_key(&unreadable, "openrouter"), None);
        let leviath = Holding(KeyOrigin::LeviathKeychain, true);
        assert_eq!(own_only_key(&leviath, "openrouter"), None);
        assert_eq!(own_only_key(&Quiet, "openrouter"), None);
    }

    impl CredentialProvider for Quiet {}

    #[test]
    fn a_provider_that_never_prompts_announces_nothing() {
        let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&heard);
        let announce: SlowRead = Arc::new(move |text| sink.lock().unwrap().push(text));
        Quiet.announce_slow_reads(Arc::clone(&announce));
        let _ = Quiet.provider_status("openrouter");
        let _ = Quiet.provider_key("openrouter");
        assert!(heard.lock().unwrap().is_empty());
        // What it was handed still hears what is said to it.
        announce("reading".to_string());
        assert_eq!(heard.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_per_provider_methods_default_to_nothing_set_up() {
        let quiet = Quiet;
        assert!(matches!(
            quiet.provider_status("openrouter"),
            ProviderCredential::Missing { detail } if detail.contains("openrouter")
        ));
        assert_eq!(
            quiet.provider_key("openrouter"),
            Err(CredentialError::Missing("openrouter".to_string()))
        );
        assert!(matches!(
            quiet.store_for("openrouter", &Secret::new("k".to_string())),
            Err(CredentialError::StoreUnavailable(detail)) if detail.contains("openrouter")
        ));
        assert_eq!(quiet.forget("openrouter"), Ok(false));
        assert_eq!(quiet.secrets(), Ok(ProviderSecrets::default()));
        assert!(quiet.all_keys().is_empty());
        quiet.refresh();
        assert!(!ProviderSecrets::default().reread_cheaply);
        assert!(RoutingDefaults::default().provider_order.is_empty());
    }

    #[test]
    fn errors_say_what_went_wrong() {
        assert_eq!(
            CredentialError::Missing("add one in Settings".to_string()).to_string(),
            "no API key is configured: add one in Settings"
        );
        assert_eq!(
            CredentialError::StoreUnavailable("locked".to_string()).to_string(),
            "the OS credential store is unavailable: locked"
        );
    }
}
