//! PolyWright's model client and credential store.
//!
//! [`MetaReasoner`] runs the Project Agent's turns on Meta's Model API through
//! the Responses protocol, streaming reply text as it arrives.
//! [`KeyringCredentials`] finds the API key: by default it shares Leviath's
//! item in the OS credential store, with a separate PolyWright item as an option.

use std::sync::Arc;

use polywright_backend::{
    BoxFuture, CredentialError, CredentialProvider, CredentialStatus, Reasoner, ReasonerError,
    TurnOutcome, TurnRequest, TurnSink,
};
use polywright_core::Secret;
use polywright_core::settings::{CredentialSource, SettingsStore};

/// Meta's Model API.
pub const DEFAULT_BASE_URL: &str = "https://api.meta.ai/v1";
/// Overrides [`DEFAULT_BASE_URL`], as it does for Leviath.
pub const BASE_URL_ENV: &str = "META_AI_BASE_URL";
/// The environment variable Leviath reads the key from, also read when sharing.
pub const SHARED_KEY_ENV: &str = "META_AI_API_KEY";
/// The environment variable for a PolyWright-only key.
pub const OWN_KEY_ENV: &str = "POLYWRIGHT_META_AI_API_KEY";
/// Leviath's service name in the OS credential store.
pub const LEVIATH_SERVICE: &str = "dev.leviath.lev";
/// PolyWright's service name in the OS credential store.
pub const POLYWRIGHT_SERVICE: &str = "dev.polywright.app";
/// The account both services file the Meta key under.
pub const META_ACCOUNT: &str = "provider/meta";

/// Credentials from the OS credential store and the environment.
pub struct KeyringCredentials {
    _private: (),
}

impl KeyringCredentials {
    /// Credentials read from the OS store and the process environment.
    pub fn system() -> Self {
        unimplemented!("work package C implements credentials")
    }
}

impl CredentialProvider for KeyringCredentials {
    fn status(&self, source: CredentialSource) -> CredentialStatus {
        let _ = source;
        unimplemented!("work package C implements credentials")
    }
    fn key(&self, source: CredentialSource) -> Result<Secret, CredentialError> {
        let _ = source;
        unimplemented!("work package C implements credentials")
    }
    fn store(&self, key: &Secret, share_with_leviath: bool) -> Result<(), CredentialError> {
        let _ = (key, share_with_leviath);
        unimplemented!("work package C implements credentials")
    }
}

/// The [`Reasoner`] on Meta's Model API.
pub struct MetaReasoner {
    _private: (),
}

impl MetaReasoner {
    /// A reasoner that reads its key from `credentials` and its credential
    /// source from `settings`, calling `base_url`.
    pub fn new(
        credentials: Arc<dyn CredentialProvider>,
        settings: Arc<dyn SettingsStore>,
        base_url: String,
    ) -> Self {
        let _ = (credentials, settings, base_url);
        unimplemented!("work package C implements the Meta client")
    }
}

impl Reasoner for MetaReasoner {
    fn turn(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> BoxFuture<'_, Result<TurnOutcome, ReasonerError>> {
        let _ = (request, sink);
        unimplemented!("work package C implements the Meta client")
    }
}
