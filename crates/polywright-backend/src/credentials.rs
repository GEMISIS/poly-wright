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
    /// Store `key` for PolyWright, and where Leviath reads it too when
    /// `share_with_leviath` is set.
    fn store(&self, key: &Secret, share_with_leviath: bool) -> Result<(), CredentialError>;
}
