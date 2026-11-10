use std::cell::RefCell;

use super::*;
use crate::setup::ProviderPreference;

fn entry(id: &str) -> &'static ProviderEntry {
    providers::entry(id).unwrap()
}

fn key(text: &str) -> Secret {
    Secret::new(text.to_string())
}

#[test]
fn a_key_command_names_a_shown_key_provider_and_a_key() {
    let (entry, trimmed) = key_command("openrouter", &key("  sk-or-v1-0123456789\n")).unwrap();
    assert_eq!(entry.id, "openrouter");
    assert_eq!(trimmed.expose(), "sk-or-v1-0123456789");
    assert_eq!(
        key_command("meta", &key("sk-or-v1-0123456789")).unwrap_err(),
        UNKNOWN_PROVIDER
    );
    assert_eq!(
        key_command("codex", &key("sk-or-v1-0123456789")).unwrap_err(),
        "ChatGPT (OpenAI) connects with a sign-in, not a key."
    );
    assert!(
        key_command("openrouter", &key("short"))
            .unwrap_err()
            .contains("too short")
    );
}

#[test]
fn a_sign_in_command_names_a_shown_sign_in_provider() {
    assert_eq!(sign_in_command("codex").unwrap().id, "codex");
    assert_eq!(sign_in_command("meta").unwrap_err(), UNKNOWN_PROVIDER);
    assert_eq!(
        sign_in_command("openrouter").unwrap_err(),
        "OpenRouter connects with a key, not a sign-in."
    );
}

#[test]
fn specialists_may_be_let_use_any_provider_but_a_hidden_one() {
    // An xAI key the user gave Leviath themselves: not PolyWright's
    // provider, still theirs to let specialists use.
    assert_eq!(let_use_target("openrouter"), Ok(()));
    assert_eq!(let_use_target("xai"), Ok(()));
    assert_eq!(let_use_target("meta"), Err(UNKNOWN_PROVIDER.to_string()));
    assert_eq!(let_use_target("  "), Err(UNKNOWN_PROVIDER.to_string()));
    // The texts call one outside the catalog by its id.
    assert!(nothing_set_up("xai").contains("set up for xai yet"));
    assert!(not_preferred("xai").contains("use xai."));
}

#[test]
fn the_texts_name_only_shown_providers() {
    let codex = entry("codex");
    assert!(sign_in_failed(codex).contains("ChatGPT"));
    assert!(sign_out_failed(codex).contains("ChatGPT"));
    let openrouter = entry("openrouter");
    assert!(key_not_forgotten(openrouter).contains("OpenRouter"));
    assert!(leviath_keeps_key(openrouter).contains("OpenRouter"));
    assert!(not_preferred("openrouter").contains("use OpenRouter."));
    assert!(not_preferred("meta").contains("use your key."));
}

/// Leviath and a store, scripted, remembering where keys went.
struct Ops {
    ready: bool,
    share: Result<PreferenceChange, LeviathError>,
    store: Result<(), String>,
    own: Vec<&'static str>,
    calls: RefCell<Vec<String>>,
    remembered: RefCell<Vec<BackendStatus>>,
    /// What PolyWright recorded as its own in the preference.
    ours: RefCell<Vec<String>>,
    withdraw: Result<bool, LeviathError>,
}

impl Ops {
    fn call(&self, what: &str) {
        self.calls.borrow_mut().push(what.to_string());
    }

    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl ProviderOps for Ops {
    fn leviath_can_serve(&self) -> bool {
        self.ready
    }
    fn own_only_key(&self, provider: &str) -> Option<Secret> {
        self.call(&format!("own {provider}"));
        self.own
            .contains(&provider)
            .then(|| key("sk-or-v1-old0123456789"))
    }
    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, LeviathError> {
        self.call(&format!("share {provider} {}", key.expose()));
        self.share.clone()
    }
    fn store_own(&self, _provider: &str, _key: &Secret) -> Result<(), String> {
        self.call("store");
        self.store.clone()
    }
    fn took(&self, change: &PreferenceChange) {
        self.call("took");
        let mut ours = self.ours.borrow_mut();
        for name in &change.added {
            if !ours.contains(name) {
                ours.push(name.clone());
            }
        }
    }
    fn by_polywright(&self) -> Vec<String> {
        self.ours.borrow().clone()
    }
    fn withdraw(&self, provider: &str) -> Result<bool, LeviathError> {
        self.call(&format!("withdraw {provider}"));
        self.withdraw.clone()
    }
    fn withdrawn(&self, provider: &str) {
        self.call(&format!("withdrawn {provider}"));
        self.ours.borrow_mut().retain(|name| name != provider);
    }
    fn remember(&self, status: BackendStatus) {
        self.remembered.borrow_mut().push(status);
    }
    fn recheck(&self) {
        self.call("recheck");
    }
}

fn ops(ready: bool, share: Result<(), LeviathError>, store: Result<(), &str>) -> Ops {
    Ops {
        ready,
        share: share.map(|()| PreferenceChange::unchanged(ProviderPreference::NotSetUp)),
        store: store.map_err(str::to_string),
        own: Vec::new(),
        calls: RefCell::new(Vec::new()),
        remembered: RefCell::new(Vec::new()),
        ours: RefCell::new(Vec::new()),
        withdraw: Ok(true),
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

#[test]
fn a_provider_taken_away_leaves_the_preference_only_when_polywright_put_it_there() {
    let mut ops = ops(true, Ok(()), Ok(()));
    withdraw(&ops, "openrouter");
    assert!(ops.calls().is_empty(), "the user's own entry stays");
    ops.ours
        .borrow_mut()
        .extend(names(&["openrouter", "codex"]));
    withdraw(&ops, "openrouter");
    assert_eq!(ops.calls(), ["withdraw openrouter", "withdrawn openrouter"]);
    assert_eq!(*ops.ours.borrow(), ["codex"]);
    // Leviath can still use it (a key from the environment, a copy it
    // kept): nothing is dropped.
    ops.withdraw = Ok(false);
    withdraw(&ops, "codex");
    assert_eq!(*ops.ours.borrow(), ["codex"]);
    // Refused: still recorded as PolyWright's, so it is tried again.
    ops.withdraw = Err(outdated());
    withdraw(&ops, "codex");
    assert_eq!(*ops.ours.borrow(), ["codex"]);
    assert_eq!(*ops.remembered.borrow(), [outdated_status()]);
}

fn gone() -> LeviathError {
    LeviathError::from("lev is gone")
}

fn outdated() -> LeviathError {
    LeviathError::Outdated {
        needs: "sign out of a provider".to_string(),
    }
}

const NEW: &str = "sk-or-v1-0123456789";

#[test]
fn a_key_goes_to_leviath_first_and_to_polywright_s_item_otherwise() {
    let openrouter = entry("openrouter");
    let k = key(NEW);
    let leviath = ops(true, Ok(()), Ok(()));
    let stored = store_key(&leviath, "openrouter", &k);
    assert!(matches!(stored, KeyStored::InLeviath(_)));
    assert_eq!(stored.problem(openrouter), None);
    assert!(stored.errors().is_empty());
    assert_eq!(leviath.calls(), [format!("share openrouter {NEW}")]);

    let not_ready = ops(false, Ok(()), Ok(()));
    let stored = store_key(&not_ready, "openrouter", &k);
    assert_eq!(stored, KeyStored::Own { refused: None });
    assert_eq!(stored.problem(openrouter), None);
    assert_eq!(not_ready.calls(), ["store"]);

    let refused = ops(true, Err(gone()), Ok(()));
    let stored = store_key(&refused, "openrouter", &k);
    let said = stored.problem(openrouter).unwrap();
    assert!(
        said.starts_with("Leviath didn’t take your OpenRouter key"),
        "{said}"
    );
    assert!(said.contains("saved for the Project Agent"), "it was saved");
    assert_eq!(stored.errors(), ["lev is gone"]);

    let lost = ops(true, Err(gone()), Err("locked"));
    let stored = store_key(&lost, "openrouter", &k);
    let said = stored.problem(openrouter).unwrap();
    assert!(
        said.starts_with("Couldn’t save your OpenRouter key"),
        "{said}"
    );
    assert!(!said.contains("saved for"), "never claims it was saved");
    assert_eq!(stored.errors(), ["lev is gone", "locked"]);
}

#[test]
fn letting_specialists_use_a_provider_names_it_and_says_it_goes_last() {
    assert_eq!(
        let_specialists_use("OpenRouter"),
        "Let specialists use OpenRouter"
    );
    let why = specialists_left_out("OpenRouter");
    assert!(
        why.starts_with("Specialists can’t use OpenRouter yet"),
        "{why}"
    );
    assert!(why.contains("puts it last"), "{why}");
    assert!(
        why.ends_with("your other providers still come first."),
        "{why}"
    );
}

#[test]
fn a_leviath_too_old_for_a_change_is_a_typed_refusal_and_a_setup_item() {
    let openrouter = entry("openrouter");
    assert_eq!(
        outdated().to_string(),
        "Leviath (lev) is too old to sign out of a provider"
    );
    assert_eq!(gone().to_string(), "lev is gone");
    assert_eq!(
        LeviathError::from("x".to_string()),
        LeviathError::Failed("x".to_string())
    );
    let BackendStatus::NeedsAttention { problem, remedy } = outdated_status() else {
        panic!("an update is a setup item");
    };
    assert_eq!(problem, LEVIATH_OUTDATED);
    assert_eq!(remedy, LEVIATH_UPDATE_REMEDY);
    assert_eq!(
        outdated_message("sign out of a provider"),
        format!(
            "{LEVIATH_OUTDATED}: this lev is too old to sign out of a provider. \
             {LEVIATH_UPDATE_REMEDY}"
        )
    );
    let stored = KeyStored::Own {
        refused: Some(outdated()),
    };
    let said = stored.problem(openrouter).unwrap();
    assert!(said.starts_with(LEVIATH_OUTDATED), "{said}");
    assert!(said.contains("saved for the Project Agent"), "{said}");

    // Only the typed refusal is remembered; its text decides nothing.
    let leviath = ops(true, Ok(()), Ok(()));
    let failed = LeviathError::Failed(LEVIATH_OUTDATED.to_string());
    assert_eq!(
        refusal_text(&leviath, &failed, "generic".to_string()),
        "generic"
    );
    assert!(leviath.remembered.borrow().is_empty());
    let said = refusal_text(&leviath, &outdated(), "generic".to_string());
    assert_eq!(said, outdated_message("sign out of a provider"));
    assert_eq!(*leviath.remembered.borrow(), [outdated_status()]);
}

#[test]
fn keys_only_polywright_keeps_are_offered_to_a_leviath_that_can_serve() {
    let _trace = polywright_testkit::tracing_guard();
    let mut serving = ops(true, Ok(()), Ok(()));
    serving.own = vec!["openrouter", "meta", "codex"];
    assert!(offer_own_keys(&serving, None));
    assert_eq!(
        serving.calls(),
        [
            "own openrouter".to_string(),
            "share openrouter sk-or-v1-old0123456789".to_string(),
            "took".to_string()
        ],
        "shown key providers only"
    );
    offer_and_recheck(&serving, None);
    assert_eq!(serving.calls().last().unwrap(), "recheck");

    let mut refusing = ops(true, Err(outdated()), Ok(()));
    refusing.own = vec!["openrouter"];
    assert!(!offer_own_keys(&refusing, None));
    assert_eq!(*refusing.remembered.borrow(), [outdated_status()]);
    offer_and_recheck(&refusing, None);
    assert!(!refusing.calls().contains(&"recheck".to_string()));

    let nothing_kept = ops(true, Ok(()), Ok(()));
    assert!(!offer_own_keys(&nothing_kept, None));
    assert_eq!(nothing_kept.calls(), ["own openrouter"]);

    let mut not_serving = ops(false, Ok(()), Ok(()));
    not_serving.own = vec!["openrouter"];
    assert!(!offer_own_keys(&not_serving, None));
    assert!(not_serving.calls().is_empty(), "nothing asked");
}

#[test]
fn a_new_key_replaces_the_old_one_never_offering_it_first() {
    let _trace = polywright_testkit::tracing_guard();
    let mut leviath = ops(true, Ok(()), Ok(()));
    leviath.own = vec!["openrouter"];
    let stored = store_new_key(&leviath, "openrouter", &key(NEW));
    assert!(matches!(stored, KeyStored::InLeviath(_)));
    assert_eq!(
        leviath.calls(),
        [
            format!("share openrouter {NEW}"),
            "took".to_string(),
            "recheck".to_string()
        ],
        "the old key is never looked up or sent; one check at the end"
    );

    let refusing = ops(true, Err(outdated()), Ok(()));
    let stored = store_new_key(&refusing, "openrouter", &key(NEW));
    assert!(matches!(stored, KeyStored::Own { refused: Some(_) }));
    assert_eq!(*refusing.remembered.borrow(), [outdated_status()]);
    assert!(!refusing.calls().contains(&"recheck".to_string()));

    let lost = ops(true, Err(outdated()), Err("locked"));
    let stored = store_new_key(&lost, "openrouter", &key(NEW));
    assert!(matches!(stored, KeyStored::Lost { .. }));
    assert_eq!(*lost.remembered.borrow(), [outdated_status()]);

    let not_serving = ops(false, Ok(()), Ok(()));
    let stored = store_new_key(&not_serving, "openrouter", &key(NEW));
    assert_eq!(stored, KeyStored::Own { refused: None });
    assert_eq!(not_serving.calls(), ["store"]);
}

#[test]
fn letting_specialists_use_a_provider_says_what_to_do_about_each_answer() {
    let _trace = polywright_testkit::tracing_guard();
    let ops = ops(true, Ok(()), Ok(()));
    let added = PreferenceChange {
        standing: ProviderPreference::Preferred,
        added: names(&["codex"]),
    };
    assert_eq!(let_use_answer(&ops, "codex", Ok(added.clone())), Ok(added));
    assert_eq!(*ops.ours.borrow(), ["codex"], "what was added is recorded");
    // Nothing set up in Leviath: the fix is connecting it.
    let nothing = PreferenceChange::unchanged(ProviderPreference::NotSetUp);
    let said = let_use_answer(&ops, "openrouter", Ok(nothing)).unwrap_err();
    assert_eq!(said, nothing_set_up("openrouter"));
    assert_eq!(
        said,
        "Leviath has nothing set up for OpenRouter yet, so specialists can’t use it. Connect it \
         first."
    );
    assert!(!nothing_set_up("meta").contains("Meta"), "never named");
    assert_eq!(*ops.ours.borrow(), ["codex"], "nothing more recorded");
    // Leviath refused: check it, or update it when it is too old.
    assert_eq!(
        let_use_answer(&ops, "openrouter", Err(gone())),
        Err(not_preferred("openrouter"))
    );
    assert_eq!(
        let_use_answer(&ops, "openrouter", Err(outdated())),
        Err(outdated_message("sign out of a provider"))
    );
    assert_eq!(*ops.remembered.borrow(), [outdated_status()]);
}
