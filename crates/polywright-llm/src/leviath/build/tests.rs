//! Building from the user's credentials: what is read, what is kept, and
//! when it is built again.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use polywright_backend::{ProviderSecret, Reasoner, RoutingDefaults, TurnItem, TurnRequest};
use polywright_core::Secret;

use super::*;
use crate::leviath::LeviathReasoner;
use crate::leviath::fake::FakeProvider;

/// Credentials that answer `secrets` from a script, counting the reads.
struct Scripted {
    secrets: Mutex<Result<ProviderSecrets, CredentialError>>,
    reads: AtomicUsize,
    panics: bool,
}

impl Scripted {
    fn new(secrets: Result<ProviderSecrets, CredentialError>) -> Arc<Self> {
        Arc::new(Self {
            secrets: Mutex::new(secrets),
            reads: AtomicUsize::new(0),
            panics: false,
        })
    }

    fn set(&self, secrets: ProviderSecrets) {
        *self.secrets.lock().unwrap() = Ok(secrets);
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl CredentialProvider for Scripted {
    fn secrets(&self) -> Result<ProviderSecrets, CredentialError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        assert!(!self.panics, "the credential store exploded");
        self.secrets.lock().unwrap().clone()
    }

    fn all_keys(&self) -> Vec<Secret> {
        vec![Secret::new("sk-secret".to_string())]
    }
}

fn entry(provider: &str, key: Option<&str>) -> ProviderSecret {
    ProviderSecret {
        provider: provider.to_string(),
        api_key: key.map(|key| Secret::new(key.to_string())),
        base_url: None,
        options: BTreeMap::from([("header:0:X-Tenant".to_string(), "t".to_string())]),
    }
}

fn secrets(entries: Vec<ProviderSecret>, cheap: bool) -> ProviderSecrets {
    ProviderSecrets {
        entries,
        routing: RoutingDefaults::default(),
        reread_cheaply: cheap,
        capability_cache: None,
    }
}

/// A builder over `credentials` that makes fake providers, counting how
/// often it makes a registry. A provider named `broken` fails the build.
fn live(credentials: Arc<Scripted>) -> (Live, Arc<AtomicUsize>) {
    let made = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&made);
    let make: MakeRegistry = Box::new(move |creds: &[ProviderCreds]| {
        counted.fetch_add(1, Ordering::SeqCst);
        let mut registry = ProviderRegistry::new();
        for creds in creds {
            assert!(creds.name != "exploding", "the registry exploded");
            if creds.name == "broken" {
                return Err(ProviderError::Other("bad key sk-secret".to_string()));
            }
            assert!(creds.options.contains_key("header:0:X-Tenant"));
            let provider = FakeProvider::new(&creds.name, &["model-a"]);
            registry.register(creds.name.clone(), Arc::new(provider));
        }
        Ok(registry)
    });
    (
        Live::with(credentials, make, Duration::from_millis(10)),
        made,
    )
}

#[tokio::test]
async fn a_build_reads_the_credentials_and_orders_every_provider() {
    let mut read = secrets(
        vec![
            entry("meta", Some("m")),
            entry("openrouter", None),
            entry("codex", None),
        ],
        true,
    );
    read.routing = RoutingDefaults {
        provider: Some("anthropic".to_string()),
        provider_order: vec!["meta".to_string()],
        fallback_order: vec!["openrouter/model-b".to_string(), "/nameless".to_string()],
        override_model: Some("o".to_string()),
        fallback_model: Some("f".to_string()),
    };
    read.capability_cache = Some(std::env::temp_dir().join("polywright-no-such-cache.json"));
    let (live, _) = live(Scripted::new(Ok(read)));
    let built = live.built().await.unwrap();
    assert!(built.connected);
    assert_eq!(built.defaults.provider, "anthropic");
    assert_eq!(
        built.defaults.provider_order,
        ["meta", "openrouter", "codex"]
    );
    assert_eq!(built.defaults.fallback_order.len(), 1);
    assert_eq!(built.defaults.override_model.as_deref(), Some("o"));
    assert_eq!(built.defaults.fallback_model.as_deref(), Some("f"));
    assert_eq!(built.secrets, [Secret::new("sk-secret".to_string())]);
    assert!(built.registry.has("codex"));
}

#[tokio::test]
async fn only_a_key_or_a_sign_in_counts_as_connected() {
    let (keyless, _) = live(Scripted::new(Ok(secrets(
        vec![entry("ollama", None)],
        true,
    ))));
    assert!(!keyless.built().await.unwrap().connected);
    let (signed_in, _) = live(Scripted::new(Ok(secrets(vec![entry("codex", None)], true))));
    assert!(signed_in.built().await.unwrap().connected);
}

#[tokio::test]
async fn unchanged_credentials_keep_what_was_built_and_changed_ones_build_again() {
    let credentials = Scripted::new(Ok(secrets(vec![entry("openrouter", Some("a"))], true)));
    let (live, made) = live(Arc::clone(&credentials));
    let first = live.built().await.unwrap();
    let again = live.built().await.unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!((credentials.reads(), made.load(Ordering::SeqCst)), (2, 1));

    credentials.set(secrets(vec![entry("openrouter", Some("b"))], true));
    let changed = live.built().await.unwrap();
    assert!(!Arc::ptr_eq(&first, &changed));
    assert_eq!(made.load(Ordering::SeqCst), 2);

    live.forget();
    let forgotten = live.built().await.unwrap();
    assert!(!Arc::ptr_eq(&changed, &forgotten));
    assert_eq!(made.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn credentials_costly_to_read_are_read_once_until_forgotten() {
    let credentials = Scripted::new(Ok(secrets(vec![entry("openrouter", Some("a"))], false)));
    let (live, _) = live(Arc::clone(&credentials));
    live.built().await.unwrap();
    live.built().await.unwrap();
    assert_eq!(credentials.reads(), 1);
    live.forget();
    live.built().await.unwrap();
    assert_eq!(credentials.reads(), 2);
}

#[tokio::test]
async fn credentials_that_cannot_be_read_fail_the_build() {
    let (missing, _) = live(Scripted::new(Err(CredentialError::Missing(
        "none".to_string(),
    ))));
    assert_eq!(
        missing.built().await.err(),
        Some(ReasonerError::NoCredentials("none".to_string()))
    );
    let (locked, _) = live(Scripted::new(Err(CredentialError::StoreUnavailable(
        "locked".to_string(),
    ))));
    assert_eq!(
        locked.built().await.err(),
        Some(ReasonerError::Unavailable(
            "the OS credential store is unavailable: locked".to_string()
        ))
    );
    let exploding = Scripted {
        secrets: Mutex::new(Ok(ProviderSecrets::default())),
        reads: AtomicUsize::new(0),
        panics: true,
    };
    let (panicked, _) = live(Arc::new(exploding));
    assert!(matches!(
        panicked.built().await.err(),
        Some(ReasonerError::Bug(_))
    ));
}

#[tokio::test]
async fn a_registry_build_that_panics_is_a_bug() {
    let (live, _) = live(Scripted::new(Ok(secrets(
        vec![entry("exploding", Some("k"))],
        true,
    ))));
    assert!(matches!(
        live.built().await.err(),
        Some(ReasonerError::Bug(_))
    ));
}

#[tokio::test]
async fn a_registry_that_cannot_be_built_says_why_without_the_key() {
    let (live, _) = live(Scripted::new(Ok(secrets(
        vec![entry("broken", Some("sk-secret"))],
        true,
    ))));
    let error = live.built().await.err().unwrap();
    assert_eq!(
        error,
        ReasonerError::Unavailable(
            "the model providers could not be set up: bad key [redacted]".to_string()
        )
    );
}

#[tokio::test]
async fn the_real_builder_runs_a_turn_on_leviaths_own_registry() {
    let credentials = Scripted::new(Ok(ProviderSecrets::default()));
    let reasoner = LeviathReasoner::new(credentials);
    let request = TurnRequest {
        instructions: String::new(),
        context: Vec::new(),
        history: vec![TurnItem::user("hi")],
        tools: Vec::new(),
        models: vec!["model-a".to_string()],
        blobs: Default::default(),
        effort: None,
        max_output_tokens: None,
        cancel: Default::default(),
    };
    let error = reasoner.turn(request, Arc::new(|_| {})).await.unwrap_err();
    assert_eq!(
        error,
        ReasonerError::NoCredentials(crate::leviath::NOT_CONNECTED.to_string())
    );
}
