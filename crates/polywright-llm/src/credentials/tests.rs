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

/// The sandbox's scope.
fn sandbox() -> KeyScope {
    let dirs = polywright_core::profile::BaseDirs {
        data: Some(std::path::PathBuf::from("/data")),
        ..Default::default()
    };
    KeyScope::for_profile(&Profile::sandbox(dirs).unwrap())
}

const SANDBOX_SERVICE: &str = "dev.polywright.app.profile.sandbox";

#[test]
fn the_real_scope_reads_both_items_and_the_environment() {
    let real = KeyScope::for_profile(&Profile::real(Default::default()));
    assert_eq!(real, KeyScope::real());
    assert_eq!(real.own_service(), POLYWRIGHT_SERVICE);
    assert_eq!(real.services(), vec![POLYWRIGHT_SERVICE, LEVIATH_SERVICE]);
}

#[test]
fn a_sandbox_scope_never_names_the_real_items() {
    let scope = sandbox();
    assert_eq!(scope.own_service(), SANDBOX_SERVICE);
    assert_eq!(scope.services(), vec![SANDBOX_SERVICE]);
    assert!(!scope.services().contains(&POLYWRIGHT_SERVICE));
    assert!(!scope.services().contains(&LEVIATH_SERVICE));
}

#[test]
fn a_sandbox_never_reads_or_writes_the_real_items_or_env_keys() {
    let store = store();
    put(&store, POLYWRIGHT_SERVICE, "real-pw");
    put(&store, LEVIATH_SERVICE, "real-lev");
    let vars = [(SHARED_KEY_ENV, "env-shared"), (OWN_KEY_ENV, "env-own")];
    let creds = creds(&store, &vars).in_scope(sandbox());

    let leviath = "No API key found: the sandbox doesn't read Leviath's item in the OS \
         credential store or keys in the environment. Enter a key in Settings.";
    assert_eq!(
        creds.key(CredentialSource::Leviath),
        Err(CredentialError::Missing(leviath.to_string()))
    );
    let own = "No API key found: there is no PolyWright item for the sandbox in the OS \
         credential store (dev.polywright.app.profile.sandbox, provider/meta). Enter a key in \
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
         (dev.polywright.app.profile.sandbox, provider/meta)."
    );
    assert_eq!(creds.forget(), Ok(true));
    assert_eq!(get(&store, SANDBOX_SERVICE), None);
    assert_eq!(get(&store, POLYWRIGHT_SERVICE).as_deref(), Some("real-pw"));
    assert_eq!(get(&store, LEVIATH_SERVICE).as_deref(), Some("real-lev"));
}

#[test]
fn a_sandbox_says_when_its_store_is_locked() {
    let opens = Arc::new(AtomicUsize::new(0));
    let locked = unopenable(&opens, &[]).in_scope(sandbox());
    assert_eq!(
        locked.key(CredentialSource::PolyWright),
        Err(CredentialError::StoreUnavailable(
            "The OS credential store could not be read (no Secret Service is running). Unlock \
             the credential store."
                .to_string()
        ))
    );
    assert_eq!(
        locked.key(CredentialSource::Leviath),
        Err(CredentialError::Missing(
            "No API key found: the sandbox doesn't read Leviath's item in the OS \
             credential store or keys in the environment. Enter a key in Settings."
                .to_string()
        ))
    );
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
    let _sandbox = KeyringCredentials::system_in(sandbox());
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

/// Collects what a slow read announces.
fn listener() -> (Arc<Mutex<Vec<String>>>, SlowRead) {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&heard);
    (heard, Arc::new(move |text| sink.lock().unwrap().push(text)))
}

#[test]
fn a_slow_read_from_the_store_is_announced() {
    let store = store();
    put(&store, LEVIATH_SERVICE, "lev-key");
    // Opening the store takes far longer than the creds wait to announce.
    let slow = Arc::clone(&store);
    let creds = KeyringCredentials::new(
        Box::new(move || {
            std::thread::sleep(Duration::from_millis(200));
            Ok(Arc::clone(&slow))
        }),
        env(&[]),
    )
    .slow_after(Duration::from_millis(5), "macos");
    let (heard, announce) = listener();
    creds.announce_slow_reads(announce);
    assert_eq!(
        creds
            .key(CredentialSource::Leviath)
            .map(|k| k.expose().to_string()),
        Ok("lev-key".to_string())
    );
    assert_eq!(
        *heard.lock().unwrap(),
        [slow_read_text(LEVIATH_SERVICE, "macos")]
    );
}

#[test]
fn a_quick_read_a_key_in_the_environment_and_an_unasked_read_announce_nothing() {
    let store = store();
    put(&store, POLYWRIGHT_SERVICE, "own-key");
    let (heard, announce) = listener();
    // Never asked to announce: the read just happens.
    let unasked = creds(&store, &[]).slow_after(Duration::ZERO, "macos");
    assert!(unasked.key(CredentialSource::PolyWright).is_ok());
    // Asked, but the read is quick.
    let quick = creds(&store, &[]).slow_after(Duration::from_secs(60), "macos");
    quick.announce_slow_reads(Arc::clone(&announce));
    assert!(quick.key(CredentialSource::PolyWright).is_ok());
    // A key in the environment comes first: the store is never read.
    let env_first = creds(&store, &[(OWN_KEY_ENV, "env-key")]).slow_after(Duration::ZERO, "macos");
    env_first.announce_slow_reads(announce);
    assert!(env_first.key(CredentialSource::PolyWright).is_ok());
    assert!(heard.lock().unwrap().is_empty());
}

#[test]
fn a_slow_read_says_how_to_let_it_through_on_each_system() {
    assert_eq!(
        slow_read_text("dev.leviath.lev", "macos"),
        "Reading the Meta key from the keychain (dev.leviath.lev): approve the macOS prompt \
         if one appears."
    );
    assert_eq!(
        slow_read_text("dev.polywright.app", "linux"),
        "Reading the Meta key from the OS credential store (dev.polywright.app): approve the \
         system prompt if one appears."
    );
}

#[test]
fn a_watched_read_is_announced_only_when_it_runs_long() {
    let (heard, announce) = listener();
    let say = |announce: &SlowRead| {
        let announce = Arc::clone(announce);
        Box::new(move || announce("slow".to_string())) as Box<dyn FnOnce() + Send>
    };
    let slow = watched(Duration::from_millis(5), say(&announce), &|| {
        std::thread::sleep(Duration::from_millis(200));
        1
    });
    let quick = watched(Duration::from_secs(60), say(&announce), &|| 2);
    assert_eq!((slow, quick), (1, 2));
    assert_eq!(*heard.lock().unwrap(), ["slow"]);
}

#[test]
fn announcing_survives_a_poisoned_lock() {
    let creds = creds(&store(), &[]);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = creds.announce.lock().unwrap();
        panic!("poison the lock");
    }));
    let (_heard, announce) = listener();
    creds.announce_slow_reads(announce);
    assert!(creds.key(CredentialSource::PolyWright).is_err());
}

#[test]
fn a_key_in_leviaths_own_file_is_described_by_that_file() {
    let creds = creds(&store(), &[]);
    assert_eq!(
        creds.describe(
            CredentialSource::Leviath,
            Some(&KeyOrigin::LeviathFile),
            None
        ),
        "Using the key in Leviath's own credentials file."
    );
}
