//! Building what a turn runs on from the user's credentials.
//!
//! The credentials are read on the blocking pool ([`CredentialProvider::secrets`]
//! may open the OS credential store), turned into Leviath's
//! [`ProviderCreds`] and built into a registry the way a Leviath daemon
//! builds one: its catalogs filled from Leviath's shared capability cache,
//! and the ones still unread primed over the network within
//! [`PRIME_TIMEOUT`] (a provider that cannot be reached answers from its
//! compiled table instead).
//!
//! What is built is kept. The credentials are read again each turn when
//! that is cheap, and the registry is built again only when they changed;
//! when reading them is not cheap (a keychain), the kept registry stands
//! until [`Build::forget`]. A kept registry whose catalogs are still unread
//! asks for them again, at most every [`REPRIME_AFTER`], so a provider that
//! was offline is read once it is back without slowing every turn while it
//! is not.
//!
//! [`Build::forget`] bumps a generation: a build already under way when it
//! is called still runs its turn, but is not kept.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use leviath_core::names::ModelRef;
use leviath_providers::ProviderError;
use leviath_runtime::{ModelDefaults, ProviderCreds, ProviderRegistry};
use polywright_backend::{
    BoxFuture, CredentialError, CredentialProvider, ProviderSecrets, ReasonerError,
};
use polywright_core::Secret;

use super::{Build, Built, joined, ordered, redacted};
use crate::credentials::signs_in;

/// How long priming the catalogs a turn may route to can take.
pub(crate) const PRIME_TIMEOUT: Duration = Duration::from_secs(3);

/// How long a kept registry waits before asking again for catalogs it
/// could not read.
pub(crate) const REPRIME_AFTER: Duration = Duration::from_secs(30);

/// Builds a registry from provider credentials.
pub(crate) type MakeRegistry =
    Box<dyn Fn(&[ProviderCreds]) -> Result<ProviderRegistry, ProviderError> + Send + Sync>;

/// What was built, with the credentials it was built from.
struct Kept {
    /// The credentials.
    secrets: ProviderSecrets,
    /// What they built.
    built: Arc<Built>,
    /// When its unread catalogs were last asked for.
    primed: Instant,
}

/// How a builder primes: within how long, and how often again.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Priming {
    /// How long one round of priming may take.
    pub(crate) timeout: Duration,
    /// How long a kept registry waits before asking again.
    pub(crate) again_after: Duration,
}

/// Builds from the user's credentials, keeping what it built.
pub(crate) struct Live {
    credentials: Arc<dyn CredentialProvider>,
    make: Arc<MakeRegistry>,
    priming: Priming,
    kept: Mutex<Option<Kept>>,
    /// Bumped by every [`Build::forget`].
    generation: AtomicU64,
}

impl Live {
    /// A builder reading `credentials`, building with Leviath's own
    /// [`leviath_runtime::build_provider_registry`].
    pub(crate) fn new(credentials: Arc<dyn CredentialProvider>) -> Self {
        Self::with(
            credentials,
            Box::new(|creds: &[ProviderCreds]| leviath_runtime::build_provider_registry(creds)),
            Priming {
                timeout: PRIME_TIMEOUT,
                again_after: REPRIME_AFTER,
            },
        )
    }

    /// A builder reading `credentials`, building with `make`, priming as
    /// `priming` says.
    pub(crate) fn with(
        credentials: Arc<dyn CredentialProvider>,
        make: MakeRegistry,
        priming: Priming,
    ) -> Self {
        Self {
            credentials,
            make: Arc::new(make),
            priming,
            kept: Mutex::new(None),
            generation: AtomicU64::new(0),
        }
    }

    /// What is kept, locked.
    fn kept(&self) -> std::sync::MutexGuard<'_, Option<Kept>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The kept build, when `keep` says it still stands, with its unread
    /// catalogs asked for again when that is due.
    async fn kept_if(&self, keep: impl Fn(&ProviderSecrets) -> bool) -> Option<Arc<Built>> {
        let (built, due) = {
            let mut kept = self.kept();
            let kept = kept.as_mut().filter(|kept| keep(&kept.secrets))?;
            let due = kept.primed.elapsed() >= self.priming.again_after;
            if due {
                kept.primed = Instant::now();
            }
            (Arc::clone(&kept.built), due)
        };
        let unread = built.registry.unread_catalogs();
        if due && !unread.is_empty() {
            built
                .registry
                .prime_named(self.priming.timeout, &unread)
                .await;
        }
        Some(built)
    }

    /// Build, or hand back what is kept.
    async fn build(&self) -> Result<Arc<Built>, ReasonerError> {
        if let Some(built) = self.kept_if(|secrets| !secrets.reread_cheaply).await {
            return Ok(built);
        }
        let generation = self.generation.load(Ordering::SeqCst);
        let credentials = Arc::clone(&self.credentials);
        let read = tokio::task::spawn_blocking(move || credentials.secrets());
        let secrets = joined(read.await)?.map_err(unreadable)?;
        if let Some(built) = self.kept_if(|kept| *kept == secrets).await {
            return Ok(built);
        }
        let credentials = Arc::clone(&self.credentials);
        let keys = joined(tokio::task::spawn_blocking(move || credentials.all_keys()).await)?;
        let make = Arc::clone(&self.make);
        let owned = secrets.clone();
        let registry = joined(tokio::task::spawn_blocking(move || registry(&owned, &make)).await)?
            .map_err(|error| {
                redacted(
                    ReasonerError::Unavailable(format!(
                        "the model providers could not be set up: {error}"
                    )),
                    &keys,
                )
            })?;
        let defaults = ordered(defaults(&secrets), &registry);
        let order: Vec<&str> = defaults.provider_order.iter().map(String::as_str).collect();
        registry.prime_unread(self.priming.timeout, &order).await;
        let connected = secrets
            .entries
            .iter()
            .any(|entry| entry.api_key.is_some() || signs_in(&entry.provider));
        let built = Arc::new(Built {
            registry: Arc::new(registry),
            defaults,
            secrets: keys,
            connected,
        });
        // Forgotten while it was being built: it runs this turn, and the
        // next one builds afresh.
        if self.generation.load(Ordering::SeqCst) == generation {
            *self.kept() = Some(Kept {
                secrets,
                built: Arc::clone(&built),
                primed: Instant::now(),
            });
        }
        Ok(built)
    }
}

impl Build for Live {
    fn built(&self) -> BoxFuture<'_, Result<Arc<Built>, ReasonerError>> {
        Box::pin(self.build())
    }

    /// Drop the kept registry, and whatever the credentials keep, so the
    /// next turn reads them from the stores again.
    fn forget(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        *self.kept() = None;
        self.credentials.refresh();
    }

    /// Every key and token the credentials hold now, read on the blocking
    /// pool: a sign-in's tokens change as they refresh.
    fn keys(&self) -> BoxFuture<'_, Vec<Secret>> {
        let credentials = Arc::clone(&self.credentials);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || credentials.all_keys())
                .await
                .unwrap_or_default()
        })
    }
}

/// The registry `secrets` build with `make`, its catalogs filled from
/// Leviath's capability cache where it has one.
fn registry(
    secrets: &ProviderSecrets,
    make: &MakeRegistry,
) -> Result<ProviderRegistry, ProviderError> {
    let creds: Vec<ProviderCreds> = secrets.entries.iter().map(provider_creds).collect();
    let registry = make(&creds)?;
    if let Some(cache) = &secrets.capability_cache {
        registry.load_capability_cache(cache);
    }
    Ok(registry)
}

/// One provider's credential as Leviath's registry takes it.
fn provider_creds(entry: &polywright_backend::ProviderSecret) -> ProviderCreds {
    ProviderCreds {
        name: entry.provider.clone(),
        api_key: entry.api_key.as_ref().map(|key| key.expose().to_string()),
        base_url: entry.base_url.clone(),
        model_capabilities: Default::default(),
        request_timeout_secs: None,
        rate_limit: None,
        options: entry.options.clone().into_iter().collect(),
    }
}

/// Leviath's model defaults from the routing the credentials carry. A
/// fallback entry Leviath could not name is left out.
fn defaults(secrets: &ProviderSecrets) -> ModelDefaults {
    let routing = &secrets.routing;
    ModelDefaults {
        provider: routing.provider.clone().unwrap_or_default(),
        override_model: routing.override_model.clone(),
        fallback_model: routing.fallback_model.clone(),
        fallback_order: routing
            .fallback_order
            .iter()
            .filter_map(|entry| ModelRef::parse(entry).ok())
            .collect(),
        provider_order: routing.provider_order.clone(),
        ..ModelDefaults::default()
    }
}

/// Credentials that could not be read, as the reasoner reports them.
fn unreadable(error: CredentialError) -> ReasonerError {
    match error {
        CredentialError::Missing(detail) => ReasonerError::NoCredentials(detail),
        CredentialError::StoreUnavailable(detail) => {
            ReasonerError::Unavailable(format!("the OS credential store is unavailable: {detail}"))
        }
    }
}

#[cfg(test)]
mod tests;
