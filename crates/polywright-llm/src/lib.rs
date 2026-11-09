//! PolyWright's model client and credential store.
//!
//! [`LeviathReasoner`] runs the Project Agent's turns on Leviath's own
//! provider implementations, in process: the providers the user connected,
//! routed and failed over the way a Leviath run routes them.
//! [`LayeredCredentials`] finds the user's credentials: Leviath's own first,
//! as `lev` reads them, then PolyWright's own items in the OS credential
//! store.

mod credentials;
mod leviath;

pub use credentials::{
    CredsScope, EnvReader, LayeredCredentials, LeviathKeychain, SLOW_READ, StoreOpener,
    slow_read_text,
};
pub use leviath::LeviathReasoner;
pub use leviath_runtime::user_creds::UserCredsSource;

/// PolyWright's service name in the OS credential store.
pub const POLYWRIGHT_SERVICE: &str = "dev.polywright.app";
