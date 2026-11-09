//! PolyWright's model client and credential store.
//!
//! [`MetaReasoner`] runs the Project Agent's turns on Meta's Model API through
//! the Responses protocol, streaming reply text as it arrives.
//! [`KeyringCredentials`] finds the API key: by default it shares Leviath's
//! item in the OS credential store, with a separate PolyWright item as an option.

mod credentials;
mod leviath;
mod meta;
mod request;
mod stream;

pub use credentials::{EnvReader, KeyScope, KeyringCredentials, StoreOpener};
pub use leviath::LeviathReasoner;
pub use meta::MetaReasoner;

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
