//! Finding the model API key.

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
}

#[cfg(test)]
mod tests {
    use super::*;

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
