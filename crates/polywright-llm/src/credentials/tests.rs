//! Both layers, against a temporary Leviath home, Leviath's in-memory
//! keychain, keyring-core's mock store and a fake environment. Nothing here
//! reads the OS credential store, the real Leviath home or the process
//! environment's keys.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use keyring_core::{Error, mock};
use leviath_core::MemoryStore;
use polywright_core::profile::BaseDirs;

use super::*;

/// A fake environment holding `vars`.
fn env(vars: &[(&str, &str)]) -> EnvReader {
    let vars: BTreeMap<String, String> = vars
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Box::new(move |name| vars.get(name).cloned())
}

/// A fresh, empty mock store.
fn store() -> Arc<CredentialStore> {
    mock::Store::new().expect("a mock store")
}

/// PolyWright's own items are filed under this service in the tests.
const OWN: &str = "dev.polywright.app.test";

/// Put `value` in `store` as PolyWright's own key for `provider`.
fn put(store: &Arc<CredentialStore>, provider: &str, value: &str) {
    set_password(store.as_ref(), OWN, &provider_account(provider), value).expect("set a mock item");
}

/// Make the next operation on `provider`'s own item fail as a locked store
/// would.
fn lock(store: &Arc<CredentialStore>, provider: &str) {
    let entry = store
        .build(OWN, &provider_account(provider), None)
        .expect("an entry");
    let cred: &mock::Cred = entry.as_any().downcast_ref().expect("a mock credential");
    cred.set_error(Error::NoStorageAccess(Box::new(std::io::Error::other(
        "the keychain is locked",
    ))));
}

/// A Leviath home holding `config` (when given) and `grants`.
fn home(config: Option<&str>, grants: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    if let Some(config) = config {
        std::fs::write(dir.path().join("config.toml"), config).unwrap();
    }
    if let Some(grants) = grants {
        std::fs::write(dir.path().join("provider-auth.json"), grants).unwrap();
    }
    dir
}

/// The scope of a test: `home` as Leviath's data folder.
fn scope(home: &tempfile::TempDir, env: bool) -> CredsScope {
    CredsScope {
        leviath_data_dir: Some(home.path().to_path_buf()),
        env,
        own_service: OWN.to_string(),
    }
}

/// Credentials over `home`, `store`, `vars`, and Leviath's keychain `keychain`.
fn creds(
    home: &tempfile::TempDir,
    store: &Arc<CredentialStore>,
    vars: &[(&str, &str)],
    keychain: Option<Arc<MemoryStore>>,
) -> LayeredCredentials {
    let store = Arc::clone(store);
    let keychain = keychain.map(|keychain| {
        Box::new(move || Ok(Arc::clone(&keychain) as Arc<dyn leviath_core::CredentialStore>))
            as LeviathKeychain
    });
    LayeredCredentials::new(
        scope(home, true),
        Box::new(move || Ok(Arc::clone(&store))),
        env(vars),
        keychain,
    )
}

/// Credentials whose own store can never be opened.
fn unopenable(home: &tempfile::TempDir) -> LayeredCredentials {
    LayeredCredentials::new(
        scope(home, true),
        Box::new(|| Err("no Secret Service is running".to_string())),
        env(&[]),
        None,
    )
}

/// A grant as Leviath's grants file holds it.
fn grant(email: Option<&str>) -> String {
    let email = email.map_or("null".to_string(), |email| format!("\"{email}\""));
    format!(
        "{{\"access_token\":\"acc-tok\",\"refresh_token\":\"ref-tok\",\"id_token\":\"id-tok\",\
         \"account_id\":\"acct\",\"plan_type\":\"plus\",\"email\":{email}}}"
    )
}

/// What `secrets` lists, by provider.
fn listed(secrets: &ProviderSecrets) -> Vec<(String, Option<String>)> {
    secrets
        .entries
        .iter()
        .map(|entry| {
            (
                entry.provider.clone(),
                entry.api_key.as_ref().map(|key| key.expose().to_string()),
            )
        })
        .collect()
}

#[test]
fn leviaths_file_wins_and_polywrights_own_fills_the_gaps() {
    // The order names the hidden provider: the user chose it.
    let config = "openrouter_api_key = \"or-file\"\n[providers]\n\
                  provider_order = [\"openrouter\", \"meta\"]\n";
    let home = home(Some(config), None);
    let store = store();
    put(&store, "openrouter", "or-own");
    put(&store, "meta", "  meta-own\n");
    let creds = creds(&home, &store, &[], None);
    assert_eq!(
        creds.provider_status("openrouter"),
        ProviderCredential::Key {
            origin: KeyOrigin::LeviathFile
        }
    );
    assert_eq!(
        creds.provider_status("meta"),
        ProviderCredential::Key {
            origin: KeyOrigin::PolyWrightKeychain
        }
    );
    assert_eq!(
        creds.provider_key("openrouter").unwrap().expose(),
        "or-file"
    );
    assert_eq!(creds.provider_key("meta").unwrap().expose(), "meta-own");
    let secrets = creds.secrets().unwrap();
    assert_eq!(
        listed(&secrets),
        [
            ("openrouter".to_string(), Some("or-file".to_string())),
            ("meta".to_string(), Some("meta-own".to_string())),
        ]
    );
    assert!(secrets.reread_cheaply, "file mode is cheap to read again");
    assert_eq!(
        secrets.capability_cache,
        Some(home.path().join("model_capabilities.json"))
    );
    assert_eq!(secrets.routing.provider_order, ["openrouter", "meta"]);
    // Leviath's key for OpenRouter serves: PolyWright's own was never read.
    let keys: Vec<String> = creds
        .all_keys()
        .iter()
        .map(|key| key.expose().to_string())
        .collect();
    assert_eq!(keys, ["or-file", "meta-own"]);
}

/// Credentials over `home` and `store` that count each time the store is
/// opened, which every read of one of PolyWright's own items does once.
fn counting(
    home: &tempfile::TempDir,
    store: &Arc<CredentialStore>,
    vars: &[(&str, &str)],
) -> (LayeredCredentials, Arc<AtomicUsize>) {
    let opens = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&opens);
    let held = Arc::clone(store);
    let creds = LayeredCredentials::new(
        scope(home, true),
        Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::clone(&held))
        }),
        env(vars),
        None,
    );
    (creds, opens)
}

#[test]
fn a_provider_leviath_serves_leaves_polywrights_own_items_unread() {
    let home = home(Some("openrouter_api_key = \"or-file\"\n"), None);
    let store = store();
    put(&store, "openrouter", "or-own");
    put(&store, "meta", "meta-own");
    let (creds, opens) = counting(&home, &store, &[]);
    let secrets = creds.secrets().unwrap();
    assert_eq!(
        listed(&secrets),
        [("openrouter".to_string(), Some("or-file".to_string()))]
    );
    assert!(
        secrets.routing.provider_order.is_empty(),
        "no provider is assumed when the config names none"
    );
    let keys: Vec<String> = creds
        .all_keys()
        .iter()
        .map(|key| key.expose().to_string())
        .collect();
    assert_eq!(keys, ["or-file"]);
    // The hidden provider nobody chose is not read for a report either.
    assert_eq!(
        creds.provider_status("meta"),
        ProviderCredential::Missing {
            detail: "No Meta key found: none in Leviath's settings, META_AI_API_KEY is not set, \
                     and none saved in PolyWright."
                .to_string()
        }
    );
    assert_eq!(
        opens.load(Ordering::SeqCst),
        0,
        "the store was never opened"
    );
    // Asked for by name, its key is read.
    assert_eq!(creds.provider_key("meta").unwrap().expose(), "meta-own");
    assert_eq!(opens.load(Ordering::SeqCst), 1);
}

#[test]
fn a_shown_provider_leviath_lacks_is_read_only_when_the_order_names_it() {
    // Leviath serves from another provider's key, and names no order.
    let vars = [("META_AI_API_KEY", "meta-env")];
    let home_plain = home(None, None);
    let store = store();
    put(&store, "openrouter", "or-own");
    let (creds, opens) = counting(&home_plain, &store, &vars);
    assert_eq!(
        listed(&creds.secrets().unwrap()),
        [("meta".to_string(), Some("meta-env".to_string()))]
    );
    assert_eq!(opens.load(Ordering::SeqCst), 0);

    // The order names it: it can serve the turn, so its own key is read.
    let ordered = home(
        Some("[providers]\nprovider_order = [\"openrouter\"]\n"),
        None,
    );
    let (creds, opens) = counting(&ordered, &store, &vars);
    assert_eq!(
        listed(&creds.secrets().unwrap()),
        [
            ("meta".to_string(), Some("meta-env".to_string())),
            ("openrouter".to_string(), Some("or-own".to_string())),
        ]
    );
    assert_eq!(opens.load(Ordering::SeqCst), 1);
}

#[test]
fn a_read_the_store_refused_is_kept_until_refreshed() {
    let home = home(None, None);
    let store = store();
    put(&store, "openrouter", "or-own");
    lock(&store, "openrouter");
    let (creds, opens) = counting(&home, &store, &[]);
    for _ in 0..2 {
        assert!(matches!(
            creds.provider_status("openrouter"),
            ProviderCredential::StoreUnavailable { detail } if detail.contains("the keychain is locked")
        ));
        assert!(creds.secrets().is_err());
    }
    assert_eq!(opens.load(Ordering::SeqCst), 1, "asked once");
    // The user's own Check again reads it afresh.
    creds.refresh();
    assert_eq!(creds.provider_key("openrouter").unwrap().expose(), "or-own");
    assert_eq!(opens.load(Ordering::SeqCst), 2);
}

/// Credentials whose first read of the store waits until the sender it
/// comes with is sent to, as a consent prompt nobody answers would; reads
/// after it answer at once. Reads are given up on after 10 ms.
fn stuck(
    home: &tempfile::TempDir,
    store: &Arc<CredentialStore>,
) -> (
    LayeredCredentials,
    Arc<AtomicUsize>,
    std::sync::mpsc::Sender<()>,
) {
    let (release, released) = std::sync::mpsc::channel::<()>();
    let released = Mutex::new(released);
    let opens = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&opens);
    let held = Arc::clone(store);
    let creds = LayeredCredentials::new(
        scope(home, false),
        Box::new(move || {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                let _ = released.lock().unwrap().recv();
            }
            Ok(Arc::clone(&held))
        }),
        env(&[]),
        None,
    )
    .giving_up_after(Duration::from_millis(10))
    .slow_after(Duration::from_millis(1), "macos");
    (creds, opens, release)
}

/// Wait until the thread of a read that was given up on has ended: it
/// holds the only other handle on what is kept.
fn read_ended(creds: &LayeredCredentials) {
    polywright_testkit::wait_until("the read's thread to end", &mut || {
        Arc::strong_count(&creds.own) == 1
    });
}

#[test]
fn a_read_that_does_not_return_is_given_up_on_and_said_once() {
    let _t = polywright_testkit::tracing_guard();
    let home = home(None, None);
    let store = store();
    put(&store, "openrouter", "or-own");
    let (creds, opens, release) = stuck(&home, &store);
    let (heard, announce) = listener();
    creds.announce_slow_reads(announce);
    let gave_up = gave_up_text(&format!("{OWN}, provider/openrouter"), "macos");
    // The turn is not held: with nothing else to run on, it is told why.
    for _ in 0..2 {
        assert_eq!(
            creds.secrets(),
            Err(CredentialError::StoreUnavailable(format!(
                "the read of {OWN}, provider/openrouter was not answered within 0 seconds"
            )))
        );
    }
    let said = |heard: &Arc<Mutex<Vec<String>>>| {
        let heard = heard.lock().unwrap();
        heard.iter().filter(|text| **text == gave_up).count()
    };
    assert_eq!(said(&heard), 1, "said once, and not waited for again");
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    // The prompt is answered at last: what it read serves the next turn.
    release.send(()).unwrap();
    read_ended(&creds);
    assert_eq!(creds.provider_key("openrouter").unwrap().expose(), "or-own");
    assert_eq!(opens.load(Ordering::SeqCst), 1, "not read again");
    assert_eq!(said(&heard), 1);
}

#[test]
fn a_late_answer_does_not_undo_a_refresh() {
    let _t = polywright_testkit::tracing_guard();
    let home = home(None, None);
    let store = store();
    put(&store, "openrouter", "or-old");
    let (creds, opens, release) = stuck(&home, &store);
    // Nobody listens: giving up is still an answer.
    assert!(matches!(
        creds.provider_key("openrouter"),
        Err(CredentialError::StoreUnavailable(_))
    ));
    creds.refresh();
    release.send(()).unwrap();
    read_ended(&creds);
    assert!(creds.own_kept().kept.is_empty(), "what it read is not kept");
    put(&store, "openrouter", "or-new");
    assert_eq!(creds.provider_key("openrouter").unwrap().expose(), "or-new");
    assert_eq!(opens.load(Ordering::SeqCst), 2);
}

#[test]
fn giving_up_is_said_in_the_words_for_the_system() {
    assert_eq!(
        gave_up_text("dev.polywright.app, provider/openrouter", "macos"),
        "The keychain did not answer for a model provider's key (dev.polywright.app, \
         provider/openrouter), so PolyWright is going on without it. To use that key, approve \
         the macOS prompt; your next message picks it up."
    );
    assert_eq!(
        gave_up_text("item", "linux"),
        "The OS credential store did not answer for a model provider's key (item), so \
         PolyWright is going on without it. To use that key, approve the system prompt; your \
         next message picks it up."
    );
}

#[test]
fn a_key_in_the_environment_counts_only_where_the_scope_allows() {
    let home = home(None, None);
    let store = store();
    let vars = [("OPENROUTER_API_KEY", "or-env")];
    let creds = creds(&home, &store, &vars, None);
    assert_eq!(
        creds.provider_status("openrouter"),
        ProviderCredential::Key {
            origin: KeyOrigin::Environment("OPENROUTER_API_KEY".to_string())
        }
    );
    let sandboxed = LayeredCredentials::new(
        scope(&home, false),
        Box::new(move || Ok(Arc::clone(&store))),
        env(&vars),
        None,
    );
    let ProviderCredential::Missing { detail } = sandboxed.provider_status("openrouter") else {
        panic!("the sandbox ignores the environment");
    };
    assert_eq!(
        detail,
        "No OpenRouter key found: none in Leviath's settings, and none saved in PolyWright."
    );
}

#[test]
fn leviaths_keychain_is_read_only_in_keychain_mode_and_only_for_a_missing_key() {
    let config = "openrouter_api_key = \"or-file\"\n[security]\ncredential_store = \"keychain\"\n";
    let home = home(Some(config), None);
    let keychain = Arc::new(MemoryStore::new());
    leviath_core::CredentialStore::set(keychain.as_ref(), "provider/meta", "meta-chain").unwrap();
    let creds = creds(&home, &store(), &[], Some(keychain));
    assert_eq!(
        creds.provider_status("meta"),
        ProviderCredential::Key {
            origin: KeyOrigin::LeviathKeychain
        }
    );
    let secrets = creds.secrets().unwrap();
    assert!(!secrets.reread_cheaply, "a keychain may prompt");
    assert_eq!(listed(&secrets).len(), 2);
}

#[test]
fn a_keychain_that_cannot_be_opened_still_loads_the_file() {
    let config = "openrouter_api_key = \"or-file\"\n[security]\ncredential_store = \"keychain\"\n";
    let home = home(Some(config), None);
    let store = store();
    let creds = LayeredCredentials::new(
        scope(&home, true),
        Box::new(move || Ok(Arc::clone(&store))),
        env(&[]),
        Some(Box::new(|| Err("the keychain is locked".to_string()))),
    );
    assert_eq!(listed(&creds.secrets().unwrap()).len(), 1);
    // A scope that never reads Leviath's keychain says so if asked.
    let never = creds_without_keychain(&home);
    assert!(never.leviath_store().is_err());
}

fn creds_without_keychain(home: &tempfile::TempDir) -> LayeredCredentials {
    creds(home, &store(), &[], None)
}

#[test]
fn a_chatgpt_sign_in_is_a_grant_and_lists_only_while_signed_in() {
    let config = "[providers]\ncodex_enabled = true\n";
    let signed_in = home(
        Some(config),
        Some(&format!(
            "{{\"providers\":{{\"codex\":{}}}}}",
            grant(Some("sam@example.com"))
        )),
    );
    let creds = creds(&signed_in, &store(), &[], None);
    assert_eq!(
        creds.provider_status("codex"),
        ProviderCredential::Grant {
            account: Some("sam@example.com".to_string()),
            plan: Some("plus".to_string()),
        }
    );
    let secrets = creds.secrets().unwrap();
    assert_eq!(listed(&secrets), [("codex".to_string(), None)]);
    assert!(secrets.entries[0].options.contains_key("auth_store_path"));
    let keys: Vec<String> = creds
        .all_keys()
        .iter()
        .map(|key| key.expose().to_string())
        .collect();
    assert_eq!(keys, ["acc-tok", "ref-tok", "id-tok"]);

    // No address: the account id stands in.
    let no_email = home(
        Some(config),
        Some(&format!("{{\"providers\":{{\"codex\":{}}}}}", grant(None))),
    );
    assert!(matches!(
        creds_without_keychain(&no_email).provider_status("codex"),
        ProviderCredential::Grant { account: Some(account), .. } if account == "acct"
    ));

    // Enabled but never signed in: not listed, and not signed in.
    let signed_out = home(Some(config), None);
    let creds = creds_without_keychain(&signed_out);
    assert_eq!(
        creds.provider_status("codex"),
        ProviderCredential::Missing {
            detail: "Not signed in to ChatGPT (OpenAI).".to_string()
        }
    );
    assert!(creds.secrets().unwrap().entries.is_empty());

    // Not enabled at all: not signed in either.
    let disabled = home(None, None);
    assert!(matches!(
        creds_without_keychain(&disabled).provider_status("codex"),
        ProviderCredential::Missing { .. }
    ));
}

#[test]
fn a_sign_in_kept_in_leviaths_keychain_is_read_from_it() {
    let config = "[security]\ncredential_store = \"keychain\"\n[providers]\ncodex_enabled = true\n";
    let home = home(Some(config), Some("{\"keychain_providers\":[\"codex\"]}"));
    let keychain = Arc::new(MemoryStore::new());
    leviath_core::CredentialStore::set(
        keychain.as_ref(),
        "provider-oauth/codex",
        &grant(Some("sam@example.com")),
    )
    .unwrap();
    let creds = creds(&home, &store(), &[], Some(keychain));
    assert!(matches!(
        creds.provider_status("codex"),
        ProviderCredential::Grant { .. }
    ));
}

#[test]
fn an_unreadable_grants_file_is_no_sign_in() {
    let home = home(
        Some("[providers]\ncodex_enabled = true\n"),
        Some("{not json"),
    );
    assert!(matches!(
        creds_without_keychain(&home).provider_status("codex"),
        ProviderCredential::Missing { .. }
    ));
}

#[test]
fn settings_leviath_cannot_read_leave_polywrights_own_keys() {
    let home = home(Some("this is = not [toml"), None);
    let store = store();
    put(&store, "openrouter", "or-own");
    let creds = creds(&home, &store, &[], None);
    assert_eq!(
        creds.provider_status("openrouter"),
        ProviderCredential::Key {
            origin: KeyOrigin::PolyWrightKeychain
        }
    );
    let ProviderCredential::Missing { detail } = creds.provider_status("meta") else {
        panic!("meta has no key");
    };
    assert!(
        detail.starts_with(
            "No Meta key found: Leviath's settings could not be read (could not parse"
        ),
        "{detail}"
    );
    assert!(detail.ends_with(", META_AI_API_KEY is not set, and none is saved in PolyWright."));
    // Missing for a provider with no variable, and for a sign-in, alike.
    let ProviderCredential::Missing { detail } = creds.provider_status("codex") else {
        panic!("codex is not signed in");
    };
    assert!(!detail.contains("is not set"), "{detail}");
    let secrets = creds.secrets().unwrap();
    assert_eq!(listed(&secrets).len(), 1);
    assert!(secrets.reread_cheaply);
    assert_eq!(secrets.capability_cache, None);
    assert_eq!(creds.all_keys().len(), 1);
}

#[test]
fn no_home_folder_is_polywrights_own_keys_alone() {
    let store = store();
    put(&store, "openrouter", "or-own");
    let creds = LayeredCredentials::new(
        CredsScope {
            leviath_data_dir: None,
            env: true,
            own_service: OWN.to_string(),
        },
        Box::new(move || Ok(Arc::clone(&store))),
        env(&[]),
        None,
    );
    assert_eq!(creds.provider_key("openrouter").unwrap().expose(), "or-own");
}

#[test]
fn a_locked_store_is_unavailable_never_missing() {
    let home = home(None, None);
    let store = store();
    lock(&store, "openrouter");
    let creds = creds(&home, &store, &[], None);
    assert!(matches!(
        creds.provider_status("openrouter"),
        ProviderCredential::StoreUnavailable { detail } if detail.contains("the keychain is locked")
    ));
    lock(&store, "openrouter");
    assert!(matches!(
        creds.provider_key("openrouter"),
        Err(CredentialError::StoreUnavailable(_))
    ));
    // Nothing else to list: the locked store is the answer.
    lock(&store, "openrouter");
    assert!(matches!(
        creds.secrets(),
        Err(CredentialError::StoreUnavailable(_))
    ));
    // With something else listed, it is not.
    let listed_home = self::home(Some("openrouter_api_key = \"f\"\n"), None);
    let creds = self::creds(&listed_home, &store, &[], None);
    lock(&store, "meta");
    assert_eq!(listed(&creds.secrets().unwrap()).len(), 1);
    // A store that cannot be opened at all.
    let unopenable = unopenable(&home);
    assert!(matches!(
        unopenable.provider_key("openrouter"),
        Err(CredentialError::StoreUnavailable(_))
    ));
    assert!(matches!(
        unopenable.provider_key("nobody"),
        Err(CredentialError::StoreUnavailable(_))
    ));
}

#[test]
fn a_missing_key_is_missing() {
    let home = home(None, None);
    let creds = creds(&home, &store(), &[], None);
    assert!(matches!(
        creds.provider_key("openrouter"),
        Err(CredentialError::Missing(detail))
            if detail == "No OpenRouter key found: none in Leviath's settings, \
                          OPENROUTER_API_KEY is not set, and none saved in PolyWright."
    ));
    assert!(creds.secrets().unwrap().entries.is_empty());
}

#[test]
fn storing_writes_polywrights_own_item_and_forgetting_removes_it() {
    let home = home(None, None);
    let store = store();
    let creds = creds(&home, &store, &[], None);
    assert_eq!(
        creds.store_for("openrouter", &Secret::new(" or-new \n".to_string())),
        Ok(KeyOrigin::PolyWrightKeychain)
    );
    assert_eq!(
        get_password(store.as_ref(), OWN, "provider/openrouter").unwrap(),
        Some(Secret::new("or-new".to_string()))
    );
    assert!(matches!(
        creds.store_for("openrouter", &Secret::new("  ".to_string())),
        Err(CredentialError::Missing(_))
    ));
    assert_eq!(creds.forget("openrouter"), Ok(true));
    assert_eq!(creds.forget("openrouter"), Ok(false));
    put(&store, "meta", "m");
    assert_eq!(creds.forget_own(), Ok(true));
    assert_eq!(creds.forget_own(), Ok(false));

    let unopenable = unopenable(&home);
    assert!(matches!(
        unopenable.store_for("openrouter", &Secret::new("k".to_string())),
        Err(CredentialError::StoreUnavailable(detail))
            if detail.contains("(dev.polywright.app.test, provider/openrouter)")
    ));
    assert!(matches!(
        unopenable.forget("openrouter"),
        Err(CredentialError::StoreUnavailable(_))
    ));
    assert!(unopenable.forget_own().is_err());
    lock(&store, "openrouter");
    assert!(matches!(
        creds.store_for("openrouter", &Secret::new("k".to_string())),
        Err(CredentialError::StoreUnavailable(detail)) if detail.contains("the keychain is locked")
    ));
}

#[test]
fn every_key_and_token_is_listed_for_scrubbing() {
    let config = "openrouter_api_key = \"or-file\"\n[providers]\ncodex_enabled = true\n\
                  provider_order = [\"meta\"]\n";
    let home = home(
        Some(config),
        Some(&format!("{{\"providers\":{{\"codex\":{}}}}}", grant(None))),
    );
    let store = store();
    put(&store, "meta", "meta-own");
    let creds = creds(&home, &store, &[], None);
    let keys: Vec<String> = creds
        .all_keys()
        .iter()
        .map(|key| key.expose().to_string())
        .collect();
    assert_eq!(
        keys,
        ["or-file", "acc-tok", "ref-tok", "id-tok", "meta-own"]
    );
}

#[test]
fn the_routing_preferences_come_from_leviath() {
    let config = "default_provider = \"openai\"\noverride_model = \"o\"\n[providers]\n\
                  provider_order = [\"codex\", \"openrouter\"]\n\
                  fallback_order = [\"openrouter/a/b\"]\n";
    let home = home(Some(config), None);
    let routing = creds_without_keychain(&home).secrets().unwrap().routing;
    assert_eq!(
        routing,
        RoutingDefaults {
            provider_order: vec![
                "openai".to_string(),
                "codex".to_string(),
                "openrouter".to_string()
            ],
            fallback_order: vec!["openrouter/a/b".to_string()],
            override_model: Some("o".to_string()),
            fallback_model: None,
        }
    );
}

#[test]
fn the_sandbox_reads_its_own_leviath_home_and_items_and_never_the_environment() {
    let base = tempfile::tempdir().unwrap();
    let dirs = BaseDirs {
        home: Some(base.path().join("home")),
        data: Some(base.path().join("data")),
        cache: Some(base.path().join("cache")),
        ..BaseDirs::default()
    };
    let sandbox = Profile::sandbox(dirs.clone()).unwrap();
    let scope = CredsScope::for_profile(&sandbox, "linux");
    let leviath = sandbox.as_sandbox().unwrap().leviath_home("linux").home;
    assert_eq!(scope.leviath_data_dir, Some(leviath.join(".leviath")));
    assert!(!scope.env);
    assert_eq!(scope.own_service(), "dev.polywright.app.profile.sandbox");
    let real = CredsScope::for_profile(&Profile::real(dirs), "linux");
    assert_eq!(real, CredsScope::real());
    assert!(real.env);
    assert_eq!(real.own_service(), POLYWRIGHT_SERVICE);
    let system = LayeredCredentials::system_in(scope.clone(), None);
    assert_eq!(system.scope(), &scope);
}

/// Collects what a slow read announces.
fn listener() -> (Arc<Mutex<Vec<String>>>, SlowRead) {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&heard);
    (heard, Arc::new(move |text| sink.lock().unwrap().push(text)))
}

#[test]
fn a_slow_read_of_either_store_is_announced() {
    let config = "[security]\ncredential_store = \"keychain\"\n";
    let home = home(Some(config), None);
    let store = store();
    put(&store, "meta", "m");
    let slow = Arc::clone(&store);
    let keychain = Arc::new(MemoryStore::new());
    let creds = LayeredCredentials::new(
        scope(&home, false),
        Box::new(move || {
            std::thread::sleep(Duration::from_millis(100));
            Ok(Arc::clone(&slow))
        }),
        env(&[]),
        Some(Box::new(move || {
            Ok(Arc::clone(&keychain) as Arc<dyn leviath_core::CredentialStore>)
        })),
    )
    .slow_after(Duration::from_millis(5), "macos");
    let (heard, announce) = listener();
    creds.announce_slow_reads(announce);
    assert!(creds.provider_key("meta").is_ok());
    let heard = heard.lock().unwrap();
    assert!(
        heard.contains(&slow_read_text(&format!("{OWN}, provider/meta"), "macos")),
        "{heard:?}"
    );
}

#[test]
fn announcing_survives_a_poisoned_lock() {
    let home = home(None, None);
    let creds = creds_without_keychain(&home);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = creds.announce.lock().unwrap();
        panic!("poison the lock");
    }));
    let (_heard, announce) = listener();
    creds.announce_slow_reads(announce);
    assert!(creds.provider_key("openrouter").is_err());
}

#[test]
fn the_helpers_answer_for_every_case() {
    assert!(signs_in("codex"));
    assert!(signs_in("grok"));
    assert!(!signs_in("openrouter"));
    assert_eq!(own_providers(), ["openrouter", "meta"]);
    assert_eq!(name_of("openrouter"), "OpenRouter");
    assert_eq!(name_of("ollama"), "ollama");
    assert_eq!(origin_of(&LeviathOrigin::File), KeyOrigin::LeviathFile);
    assert_eq!(
        origin_of(&LeviathOrigin::Env("X".to_string())),
        KeyOrigin::Environment("X".to_string())
    );
    assert_eq!(
        origin_of(&LeviathOrigin::Keychain),
        KeyOrigin::LeviathKeychain
    );
}

#[test]
fn reads_are_watched_only_when_someone_listens() {
    let (heard, announce) = listener();
    let quiet = Watch {
        announce: None,
        after: Duration::ZERO,
        os: "macos",
    };
    assert_eq!(quiet.read("x", &|| 1), 1);
    let listening = Watch {
        announce: Some(announce),
        after: Duration::from_millis(5),
        os: "linux",
    };
    let slow = listening.read("item", &|| {
        std::thread::sleep(Duration::from_millis(100));
        2
    });
    assert_eq!(slow, 2);
    assert_eq!(
        *heard.lock().unwrap(),
        [
            "Reading a model provider's key from the OS credential store (item): approve the \
             system prompt if one appears."
        ]
    );
    let quick = Watch {
        after: Duration::from_secs(60),
        ..listening
    };
    assert_eq!(quick.read("item", &|| 3), 3);
    assert_eq!(heard.lock().unwrap().len(), 1);
    assert_eq!(
        slow_read_text("dev.leviath.lev, provider/meta", "macos"),
        "Reading a model provider's key from the keychain (dev.leviath.lev, provider/meta): \
         approve the macOS prompt if one appears."
    );
}

#[test]
fn a_watched_leviath_store_reads_writes_and_deletes_through() {
    let inner = Arc::new(MemoryStore::new());
    let watched = WatchedStore {
        inner: Arc::clone(&inner) as Arc<dyn leviath_core::CredentialStore>,
        watch: Watch {
            announce: None,
            after: SLOW_READ,
            os: "linux",
        },
    };
    use leviath_core::CredentialStore as _;
    watched.set("a", "1").unwrap();
    assert_eq!(watched.get("a"), Ok(Some("1".to_string())));
    assert_eq!(watched.delete("a"), Ok(true));
    assert_eq!(inner.get("a"), Ok(None));
}

#[test]
fn the_platform_store_answers_on_every_system() {
    // Building the handle reads nothing; on a machine with no store it says why.
    let _ = stores::platform_store();
    assert!(stores::opened(None, Some(store())).is_ok());
    assert_eq!(
        stores::opened(Some("no D-Bus".to_string()), None).err(),
        Some("no D-Bus".to_string())
    );
    assert_eq!(
        stores::opened(None, None).err(),
        Some("this system has no OS credential store".to_string())
    );
    temp_env::with_var("POLYWRIGHT_LLM_ENV_TEST", Some("set"), || {
        assert_eq!(
            stores::process_env("POLYWRIGHT_LLM_ENV_TEST").as_deref(),
            Some("set")
        );
    });
    let opens = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&opens);
    let home = home(None, None);
    let creds = LayeredCredentials::new(
        scope(&home, true),
        Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Err("closed".to_string())
        }),
        env(&[]),
        None,
    );
    assert!(creds.provider_key("openrouter").is_err());
    assert_eq!(opens.load(Ordering::SeqCst), 1);
}

#[test]
fn deleting_from_a_locked_store_says_so() {
    let store = store();
    lock(&store, "openrouter");
    assert!(delete_password(store.as_ref(), OWN, "provider/openrouter").is_err());
}

#[test]
fn polywrights_own_keys_are_read_from_the_store_once_until_refreshed() {
    let home = home(None, None);
    let store = store();
    put(&store, "openrouter", "or-own");
    let opens = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&opens);
    let held = Arc::clone(&store);
    let creds = LayeredCredentials::new(
        scope(&home, false),
        Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::clone(&held))
        }),
        env(&[]),
        None,
    );
    let first = creds.secrets().unwrap();
    let reads = opens.load(Ordering::SeqCst);
    assert_eq!(reads, 1, "openrouter once, and the hidden provider never");
    assert_eq!(creds.secrets().unwrap(), first);
    assert_eq!(opens.load(Ordering::SeqCst), reads, "nothing read again");
    // Changed elsewhere: unseen until refreshed.
    put(&store, "openrouter", "or-changed");
    assert_eq!(creds.provider_key("openrouter").unwrap().expose(), "or-own");
    creds.refresh();
    assert_eq!(
        creds.provider_key("openrouter").unwrap().expose(),
        "or-changed"
    );
    // A store through these credentials is seen at once.
    creds
        .store_for("openrouter", &Secret::new("or-stored".to_string()))
        .unwrap();
    assert_eq!(
        creds.provider_key("openrouter").unwrap().expose(),
        "or-stored"
    );
    creds.forget("openrouter").unwrap();
    assert!(creds.provider_key("openrouter").is_err());
}

#[test]
fn the_kept_keys_survive_a_poisoned_lock() {
    let home = home(None, None);
    let creds = creds_without_keychain(&home);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = creds.own.lock().unwrap();
        panic!("poison the lock");
    }));
    assert!(creds.provider_key("openrouter").is_err());
}
