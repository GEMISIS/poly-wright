//! Finding the model API key.

use std::sync::Arc;

use polywright_core::Secret;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::CredentialStatus;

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

/// Hears, in a sentence the user can read, that a read from the OS
/// credential store is taking long enough that the OS may be asking the
/// user to allow it.
pub type SlowRead = Arc<dyn Fn(String) + Send + Sync>;

/// Finds and stores the model API key. Every method may touch the OS
/// credential store, which can show a consent prompt, so call it only from
/// the worker, never the UI thread.
pub trait CredentialProvider: Send + Sync {
    /// Where the key is, or what is missing, for `source`.
    fn status(&self, source: CredentialSource) -> CredentialStatus;
    /// The key for `source`.
    fn key(&self, source: CredentialSource) -> Result<Secret, CredentialError>;
    /// Store `key` as PolyWright's own. Sharing it with specialists is
    /// Leviath's to keep: it goes through Leviath's own settings, never here.
    fn store(&self, key: &Secret) -> Result<(), CredentialError>;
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
