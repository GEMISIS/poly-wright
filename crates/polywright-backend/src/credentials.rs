//! Finding the model API key.

use std::collections::BTreeMap;
use std::sync::Arc;

use polywright_core::Secret;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{CredentialStatus, KeyOrigin, ProviderCredential};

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
    /// Leviath's default provider.
    pub provider: Option<String>,
    /// The providers a bare model name tries, best first.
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
}

/// Hears, in a sentence the user can read, that a read from the OS
/// credential store is taking long enough that the OS may be asking the
/// user to allow it.
pub type SlowRead = Arc<dyn Fn(String) + Send + Sync>;

/// Finds and stores the model API key. Every method may touch the OS
/// credential store, which can show a consent prompt, so call it only from
/// the worker, never the UI thread.
///
/// The single-account methods ([`status`](Self::status), [`key`](Self::key),
/// [`store`](Self::store)) are deprecated for removal: the per-provider
/// methods below replace them. The new methods have defaults, so an
/// implementor keeps compiling while it moves over.
pub trait CredentialProvider: Send + Sync {
    /// Where the key is, or what is missing, for `source`.
    fn status(&self, source: CredentialSource) -> CredentialStatus;
    /// The key for `source`.
    fn key(&self, source: CredentialSource) -> Result<Secret, CredentialError>;
    /// Store `key` as PolyWright's own. Sharing it with specialists is
    /// Leviath's to keep: it goes through Leviath's own settings, never here.
    fn store(&self, key: &Secret) -> Result<(), CredentialError>;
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
    /// From now on, tell `announce` whenever a read from the OS credential
    /// store is slow enough that the OS may be asking the user to allow it
    /// (macOS asks before PolyWright reads an item another app filed), so a
    /// wait on that prompt never looks like a hang. A provider that never
    /// prompts has nothing to say, which is the default.
    fn announce_slow_reads(&self, announce: SlowRead) {
        let _ = announce;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Quiet;

    impl CredentialProvider for Quiet {
        fn status(&self, source: CredentialSource) -> CredentialStatus {
            CredentialStatus {
                source,
                found: None,
                detail: String::new(),
            }
        }
        fn key(&self, _: CredentialSource) -> Result<Secret, CredentialError> {
            Err(CredentialError::Missing(String::new()))
        }
        fn store(&self, _: &Secret) -> Result<(), CredentialError> {
            Ok(())
        }
    }

    #[test]
    fn a_provider_that_never_prompts_announces_nothing() {
        let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&heard);
        let announce: SlowRead = Arc::new(move |text| sink.lock().unwrap().push(text));
        Quiet.announce_slow_reads(Arc::clone(&announce));
        let _ = Quiet.status(CredentialSource::Leviath);
        let _ = Quiet.key(CredentialSource::Leviath);
        let _ = Quiet.store(&Secret::new("k".to_string()));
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
        assert!(!ProviderSecrets::default().reread_cheaply);
        assert_eq!(RoutingDefaults::default().provider, None);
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
