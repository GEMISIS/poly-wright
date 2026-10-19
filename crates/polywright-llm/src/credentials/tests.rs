//! The lookup orders, the store, and the honest status details, against
//! keyring-core's in-memory mock store and a fake environment. Nothing here
//! reads the OS credential store or the process environment's keys.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use keyring_core::{Error, mock};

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

/// Put `value` in `store` under `service`.
fn put(store: &Arc<CredentialStore>, service: &str, value: &str) {
    store
        .build(service, META_ACCOUNT, None)
        .and_then(|e| e.set_password(value))
        .expect("set a mock item");
}

/// What `store` holds under `service`, if anything.
fn get(store: &Arc<CredentialStore>, service: &str) -> Option<String> {
    store
        .build(service, META_ACCOUNT, None)
        .and_then(|e| e.get_password())
        .ok()
}

/// Make the next operation on `service`'s item fail as a locked store would.
fn lock(store: &Arc<CredentialStore>, service: &str) {
    let entry = store.build(service, META_ACCOUNT, None).expect("an entry");
    let cred: &mock::Cred = entry.as_any().downcast_ref().expect("a mock credential");
    cred.set_error(Error::NoStorageAccess(Box::new(std::io::Error::other(
        "the keychain is locked",
    ))));
}

fn creds(store: &Arc<CredentialStore>, vars: &[(&str, &str)]) -> KeyringCredentials {
    KeyringCredentials::with_store(Arc::clone(store), env(vars))
}

/// Credentials whose store can never be opened, counting how often it is tried.
fn unopenable(opens: &Arc<AtomicUsize>, vars: &[(&str, &str)]) -> KeyringCredentials {
    let opens = Arc::clone(opens);
    KeyringCredentials::new(
        Box::new(move || {
            opens.fetch_add(1, Ordering::SeqCst);
            Err("no Secret Service is running".to_string())
        }),
        env(vars),
    )
}

#[test]
fn leviath_mode_prefers_leviaths_item_and_says_how_leviath_reads_it() {
    let store = store();
    put(&store, LEVIATH_SERVICE, "  lev-key\n");
    let creds = creds(&store, &[(SHARED_KEY_ENV, "env-key")]);

    assert_eq!(
        creds
            .key(CredentialSource::Leviath)
            .map(|k| k.expose().to_string()),
        Ok("lev-key".to_string()),
        "the item wins, trimmed"
    );
    let status = creds.status(CredentialSource::Leviath);
    assert_eq!(status.source, CredentialSource::Leviath);
    assert_eq!(status.found, Some(KeyOrigin::LeviathKeychain));
    assert_eq!(
        status.detail,
        "Using Leviath's key from the OS credential store (dev.leviath.lev, provider/meta). \
         Leviath itself reads this item only when its `[security] credential_store = \
         \"keychain\"`; `lev auth migrate` moves its keys there."
    );
}

#[test]
fn leviath_mode_falls_back_to_meta_ai_api_key() {
    let store = store();
    let creds = creds(&store, &[(SHARED_KEY_ENV, "env-key"), (OWN_KEY_ENV, "own")]);
    assert_eq!(
        creds
            .key(CredentialSource::Leviath)
            .map(|k| k.expose().to_string()),
        Ok("env-key".to_string())
    );
    let status = creds.status(CredentialSource::Leviath);
    assert_eq!(
        status.found,
        Some(KeyOrigin::Environment("META_AI_API_KEY".to_string()))
    );
    assert_eq!(status.detail, "Using the key in META_AI_API_KEY.");
}

#[test]
fn leviath_mode_with_nothing_explains_where_leviath_keeps_keys() {
    let store = store();
    // A PolyWright-only key is not where Leviath mode looks.
    let creds = creds(&store, &[(OWN_KEY_ENV, "own"), (SHARED_KEY_ENV, "   ")]);
    let expected = "No API key found: there is no Leviath item in the OS credential store \
         (dev.leviath.lev, provider/meta) and META_AI_API_KEY is not set. Leviath keeps its \
         keys in its own config file unless `[security] credential_store = \"keychain\"` is \
         set in ~/.leviath/config.toml; `lev auth migrate` moves them into the OS credential \
         store, where PolyWright can share them. Or enter a key in Settings.";
    assert_eq!(
        creds.key(CredentialSource::Leviath),
        Err(CredentialError::Missing(expected.to_string()))
    );
    assert_eq!(
        creds.status(CredentialSource::Leviath),
        CredentialStatus {
            source: CredentialSource::Leviath,
            found: None,
            detail: expected.to_string(),
        }
    );
}

#[test]
fn a_locked_store_is_not_a_missing_key() {
    let store = store();
    put(&store, LEVIATH_SERVICE, "lev-key");
    lock(&store, LEVIATH_SERVICE);
    let creds = creds(&store, &[]);
    let expected = "The OS credential store could not be read (Couldn't access platform \
         storage: the keychain is locked), and META_AI_API_KEY is not set. Unlock the \
         credential store, or set META_AI_API_KEY.";
    assert_eq!(
        creds.key(CredentialSource::Leviath),
        Err(CredentialError::StoreUnavailable(expected.to_string()))
    );

    lock(&store, LEVIATH_SERVICE);
    assert_eq!(
        creds.status(CredentialSource::Leviath),
        CredentialStatus {
            source: CredentialSource::Leviath,
            found: None,
            detail: expected.to_string(),
        }
    );
}

#[test]
fn a_locked_store_still_lets_the_environment_answer_and_says_so() {
    let store = store();
    lock(&store, LEVIATH_SERVICE);
    let creds = creds(&store, &[(SHARED_KEY_ENV, "env-key")]);
    let status = creds.status(CredentialSource::Leviath);
    assert_eq!(
        status.found,
        Some(KeyOrigin::Environment("META_AI_API_KEY".to_string()))
    );
    assert_eq!(
        status.detail,
        "Using the key in META_AI_API_KEY. The OS credential store could not be read \
         (Couldn't access platform storage: the keychain is locked)."
    );
}

#[test]
fn a_store_that_cannot_open_is_unavailable_in_either_mode() {
    let opens = Arc::new(AtomicUsize::new(0));
    let creds = unopenable(&opens, &[]);
    assert_eq!(
        creds.key(CredentialSource::Leviath),
        Err(CredentialError::StoreUnavailable(
            "The OS credential store could not be read (no Secret Service is running), and \
             META_AI_API_KEY is not set. Unlock the credential store, or set META_AI_API_KEY."
                .to_string()
        ))
    );
    assert_eq!(
        creds.key(CredentialSource::PolyWright),
        Err(CredentialError::StoreUnavailable(
            "POLYWRIGHT_META_AI_API_KEY is not set, and the OS credential store could not be \
             read (no Secret Service is running). Unlock the credential store, or set \
             POLYWRIGHT_META_AI_API_KEY."
                .to_string()
        ))
    );
    assert_eq!(
        creds.store(&Secret::new("k".to_string())),
        Err(CredentialError::StoreUnavailable(
            "could not save the key in the OS credential store (dev.polywright.app, \
             provider/meta): no Secret Service is running"
                .to_string()
        ))
    );
    assert_eq!(
        creds.forget(),
        Err(CredentialError::StoreUnavailable(
            "could not delete the key in the OS credential store (dev.polywright.app, \
             provider/meta): no Secret Service is running"
                .to_string()
        ))
    );
    assert_eq!(opens.load(Ordering::SeqCst), 4);
}

#[test]
fn polywright_mode_reads_its_variable_first_without_touching_the_store() {
    let opens = Arc::new(AtomicUsize::new(0));
    let creds = unopenable(
        &opens,
        &[(OWN_KEY_ENV, "own-key"), (SHARED_KEY_ENV, "shared")],
    );
    assert_eq!(
        creds
            .key(CredentialSource::PolyWright)
            .map(|k| k.expose().to_string()),
        Ok("own-key".to_string())
    );
    assert_eq!(
        creds.status(CredentialSource::PolyWright),
        CredentialStatus {
            source: CredentialSource::PolyWright,
            found: Some(KeyOrigin::Environment(
                "POLYWRIGHT_META_AI_API_KEY".to_string()
            )),
            detail: "Using the key in POLYWRIGHT_META_AI_API_KEY.".to_string(),
        }
    );
    assert_eq!(opens.load(Ordering::SeqCst), 0, "no keychain prompt");
}

#[test]
fn polywright_mode_then_reads_its_own_item() {
    let store = store();
    put(&store, POLYWRIGHT_SERVICE, "pw-key");
    put(&store, LEVIATH_SERVICE, "lev-key");
    let creds = creds(&store, &[(SHARED_KEY_ENV, "shared")]);
    assert_eq!(
        creds
            .key(CredentialSource::PolyWright)
            .map(|k| k.expose().to_string()),
        Ok("pw-key".to_string())
    );
    let status = creds.status(CredentialSource::PolyWright);
    assert_eq!(status.found, Some(KeyOrigin::PolyWrightKeychain));
    assert_eq!(
        status.detail,
        "Using PolyWright's own key from the OS credential store (dev.polywright.app, \
         provider/meta)."
    );
}

#[test]
fn polywright_mode_with_nothing_says_where_to_put_a_key() {
    let store = store();
    put(&store, POLYWRIGHT_SERVICE, " ");
    let creds = creds(&store, &[(SHARED_KEY_ENV, "shared")]);
    assert_eq!(
        creds.key(CredentialSource::PolyWright),
        Err(CredentialError::Missing(
            "No API key found: POLYWRIGHT_META_AI_API_KEY is not set and there is no \
             PolyWright item in the OS credential store (dev.polywright.app, provider/meta). \
             Enter a key in Settings, or set POLYWRIGHT_META_AI_API_KEY."
                .to_string()
        ))
    );
}

#[test]
fn storing_writes_only_polywrights_item() {
    let store = store();
    let creds = creds(&store, &[]);
    creds
        .store(&Secret::new(" first\n".to_string()))
        .expect("stored");
    assert_eq!(get(&store, POLYWRIGHT_SERVICE).as_deref(), Some("first"));
    assert_eq!(get(&store, LEVIATH_SERVICE), None, "never Leviath's item");
    creds
        .store(&Secret::new("second".to_string()))
        .expect("stored");
    assert_eq!(get(&store, POLYWRIGHT_SERVICE).as_deref(), Some("second"));
    assert_eq!(
        creds
            .key(CredentialSource::PolyWright)
            .map(|k| k.expose().to_string()),
        Ok("second".to_string())
    );
}

#[test]
fn an_empty_key_is_refused_before_anything_is_written() {
    let store = store();
    let creds = creds(&store, &[]);
    assert_eq!(
        creds.store(&Secret::new("  ".to_string())),
        Err(CredentialError::Missing(
            "the key is empty, so nothing was saved".to_string()
        ))
    );
    assert_eq!(get(&store, POLYWRIGHT_SERVICE), None);
}

#[test]
fn a_failed_write_names_the_item_it_could_not_save() {
    let store = store();
    let creds = creds(&store, &[]);
    lock(&store, POLYWRIGHT_SERVICE);
    assert_eq!(
        creds.store(&Secret::new("k".to_string())),
        Err(CredentialError::StoreUnavailable(
            "could not save the key in the OS credential store (dev.polywright.app, \
             provider/meta): Couldn't access platform storage: the keychain is locked"
                .to_string()
        ))
    );
}

#[test]
fn forgetting_deletes_only_polywrights_own_item() {
    let store = store();
    put(&store, POLYWRIGHT_SERVICE, "pw-key");
    put(&store, LEVIATH_SERVICE, "lev-key");
    let creds = creds(&store, &[]);
    assert_eq!(creds.forget(), Ok(true));
    assert_eq!(get(&store, POLYWRIGHT_SERVICE), None);
    assert_eq!(get(&store, LEVIATH_SERVICE).as_deref(), Some("lev-key"));
    assert_eq!(creds.forget(), Ok(false), "nothing left to delete");
    put(&store, POLYWRIGHT_SERVICE, "pw-key");
    lock(&store, POLYWRIGHT_SERVICE);
    assert_eq!(
        creds.forget(),
        Err(CredentialError::StoreUnavailable(
            "could not delete the key in the OS credential store (dev.polywright.app, \
             provider/meta): Couldn't access platform storage: the keychain is locked"
                .to_string()
        ))
    );
}

/// A sandbox profile named `name`, allowing env keys when `env` is set.
fn sandbox(name: &str, env: bool) -> KeyScope {
    let dirs = polywright_core::profile::BaseDirs {
        data: Some(std::path::PathBuf::from("/data")),
        ..Default::default()
    };
    let name = polywright_core::profile::ProfileName::parse(name).unwrap();
    KeyScope::for_profile(&Profile::sandbox(name, env, dirs).unwrap())
}

const SANDBOX_SERVICE: &str = "dev.polywright.app.profile.try";

#[test]
fn the_real_scope_reads_both_items_and_the_environment() {
    let real = KeyScope::for_profile(&Profile::real(Default::default()));
    assert_eq!(real, KeyScope::real());
    assert_eq!(real.own_service(), POLYWRIGHT_SERVICE);
    assert_eq!(real.services(), vec![POLYWRIGHT_SERVICE, LEVIATH_SERVICE]);
}

#[test]
fn a_sandbox_scope_never_names_the_real_items() {
    for env in [false, true] {
        let scope = sandbox("try", env);
        assert_eq!(scope.own_service(), SANDBOX_SERVICE);
        assert_eq!(scope.services(), vec![SANDBOX_SERVICE]);
        assert!(!scope.services().contains(&POLYWRIGHT_SERVICE));
        assert!(!scope.services().contains(&LEVIATH_SERVICE));
    }
}

#[test]
fn a_sandbox_never_reads_or_writes_the_real_items_or_env_keys() {
    let store = store();
    put(&store, POLYWRIGHT_SERVICE, "real-pw");
    put(&store, LEVIATH_SERVICE, "real-lev");
    let vars = [(SHARED_KEY_ENV, "env-shared"), (OWN_KEY_ENV, "env-own")];
    let creds = creds(&store, &vars).in_scope(sandbox("try", false));

    let leviath = "No API key found: a sandbox profile doesn't read Leviath's item in the OS \
         credential store or keys in the environment. Enter a key in Settings.";
    assert_eq!(
        creds.key(CredentialSource::Leviath),
        Err(CredentialError::Missing(leviath.to_string()))
    );
    let own = "No API key found: there is no PolyWright item for this sandbox profile in the \
         OS credential store (dev.polywright.app.profile.try, provider/meta). Enter a key in \
         Settings.";
    assert_eq!(creds.status(CredentialSource::PolyWright).detail, own);

    creds
        .store(&Secret::new("sandbox-key".to_string()))
        .unwrap();
    assert_eq!(get(&store, SANDBOX_SERVICE).as_deref(), Some("sandbox-key"));
    assert_eq!(get(&store, POLYWRIGHT_SERVICE).as_deref(), Some("real-pw"));
    assert_eq!(get(&store, LEVIATH_SERVICE).as_deref(), Some("real-lev"));
    let status = creds.status(CredentialSource::PolyWright);
    assert_eq!(status.found, Some(KeyOrigin::PolyWrightKeychain));
    assert_eq!(
        status.detail,
        "Using PolyWright's own key from the OS credential store \
         (dev.polywright.app.profile.try, provider/meta)."
    );
    assert_eq!(creds.forget(), Ok(true));
    assert_eq!(get(&store, SANDBOX_SERVICE), None);
    assert_eq!(get(&store, POLYWRIGHT_SERVICE).as_deref(), Some("real-pw"));
    assert_eq!(get(&store, LEVIATH_SERVICE).as_deref(), Some("real-lev"));
}

#[test]
fn a_sandbox_with_env_keys_reads_them_but_never_leviaths_item() {
    let store = store();
    put(&store, LEVIATH_SERVICE, "real-lev");
    let creds = creds(&store, &[(SHARED_KEY_ENV, "env-shared")]).in_scope(sandbox("try", true));
    assert_eq!(
        creds
            .key(CredentialSource::Leviath)
            .map(|k| k.expose().to_string()),
        Ok("env-shared".to_string())
    );
    let bare = creds_in(&store, &[], sandbox("try", true));
    assert_eq!(
        bare.status(CredentialSource::Leviath).detail,
        "No API key found: a sandbox profile doesn't read Leviath's item in the OS credential \
         store, and META_AI_API_KEY is not set. Enter a key in Settings."
    );
    assert_eq!(
        bare.status(CredentialSource::PolyWright).detail,
        "No API key found: POLYWRIGHT_META_AI_API_KEY is not set and there is no PolyWright \
         item in the OS credential store (dev.polywright.app.profile.try, provider/meta). \
         Enter a key in Settings, or set POLYWRIGHT_META_AI_API_KEY."
    );
}

#[test]
fn a_sandbox_says_when_its_store_is_locked() {
    let opens = Arc::new(AtomicUsize::new(0));
    let without_env = unopenable(&opens, &[]).in_scope(sandbox("try", false));
    assert_eq!(
        without_env.key(CredentialSource::PolyWright),
        Err(CredentialError::StoreUnavailable(
            "The OS credential store could not be read (no Secret Service is running). Unlock \
             the credential store."
                .to_string()
        ))
    );
    let with_env = unopenable(&opens, &[]).in_scope(sandbox("try", true));
    assert_eq!(
        with_env.key(CredentialSource::PolyWright),
        Err(CredentialError::StoreUnavailable(
            "POLYWRIGHT_META_AI_API_KEY is not set, and the OS credential store could not be \
             read (no Secret Service is running). Unlock the credential store, or set \
             POLYWRIGHT_META_AI_API_KEY."
                .to_string()
        ))
    );
    assert_eq!(
        without_env.key(CredentialSource::Leviath),
        Err(CredentialError::Missing(
            "No API key found: a sandbox profile doesn't read Leviath's item in the OS \
             credential store or keys in the environment. Enter a key in Settings."
                .to_string()
        ))
    );
}

fn creds_in(
    store: &Arc<CredentialStore>,
    vars: &[(&str, &str)],
    scope: KeyScope,
) -> KeyringCredentials {
    creds(store, vars).in_scope(scope)
}

#[test]
fn a_secret_that_is_not_text_is_a_store_failure() {
    assert_eq!(
        interpret_get(Err(Error::BadEncoding(vec![0xff]))),
        Err("Password data is not valid UTF-8".to_string())
    );
    assert_eq!(interpret_get(Err(Error::NoEntry)), Ok(None));
}

#[test]
fn an_opened_store_is_the_installed_one_or_a_reason() {
    let installed = store();
    assert!(Arc::ptr_eq(
        &opened(Some("ignored".to_string()), Some(Arc::clone(&installed))).expect("opened"),
        &installed
    ));
    assert_eq!(
        opened(Some("no dbus".to_string()), None).map(drop),
        Err("no dbus".to_string())
    );
    assert_eq!(
        opened(None, None).map(drop),
        Err("this system has no OS credential store".to_string())
    );
}

/// The real platform store is opened, never read: building the handle reads
/// no item and shows no prompt. Either answer is legitimate (a CI runner may
/// have no Secret Service), so all that is asserted is that it answers.
#[test]
fn the_platform_store_opens_without_reading_anything() {
    let _ = platform_store();
    // Leave nothing that could reach the OS installed as the default.
    keyring_core::set_default_store(store());
    let _system = KeyringCredentials::system();
    let _sandbox = KeyringCredentials::system_in(sandbox("try", false));
}

#[test]
fn the_process_environment_is_read_through_the_seam() {
    temp_env::with_var("POLYWRIGHT_LLM_ENV_TEST", Some("set"), || {
        assert_eq!(
            process_env("POLYWRIGHT_LLM_ENV_TEST").as_deref(),
            Some("set")
        );
    });
    temp_env::with_var_unset("POLYWRIGHT_LLM_ENV_TEST", || {
        assert_eq!(process_env("POLYWRIGHT_LLM_ENV_TEST"), None);
    });
}
