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
fn the_texts_name_only_shown_providers() {
    let codex = entry("codex");
    assert!(sign_in_failed(codex).contains("ChatGPT"));
    assert!(sign_out_failed(codex).contains("ChatGPT"));
    let openrouter = entry("openrouter");
    assert!(key_not_forgotten(openrouter).contains("OpenRouter"));
    assert!(leviath_keeps_key(openrouter).contains("OpenRouter"));
    assert!(not_preferred("openrouter").contains("use OpenRouter."));
    assert!(not_preferred("meta").contains("use your key."));
    let added = |ids: &[&str]| PreferenceChange {
        standing: ProviderPreference::Preferred { made_default: true },
        added: ids.iter().map(ToString::to_string).collect(),
    };
    assert_eq!(
        filled_notice(&added(&["openrouter"])).as_deref(),
        Some("Specialists will use OpenRouter, since Leviath had no provider preference yet.")
    );
    assert_eq!(filled_notice(&added(&["meta"])), None, "never named");
    assert_eq!(filled_notice(&added(&[])), None);
}

/// Leviath and a store, scripted, remembering where keys went.
struct Ops {
    ready: bool,
    share: Result<PreferenceChange, String>,
    store: Result<(), String>,
    calls: RefCell<Vec<&'static str>>,
}

impl ProviderOps for Ops {
    fn leviath_ready(&self) -> bool {
        self.ready
    }
    fn share_key(&self, _provider: &str, _key: &Secret) -> Result<PreferenceChange, String> {
        self.calls.borrow_mut().push("share");
        self.share.clone()
    }
    fn store_own(&self, _provider: &str, _key: &Secret) -> Result<(), String> {
        self.calls.borrow_mut().push("store");
        self.store.clone()
    }
}

fn ops(ready: bool, share: Result<(), &str>, store: Result<(), &str>) -> Ops {
    Ops {
        ready,
        share: share
            .map(|()| PreferenceChange::unchanged(ProviderPreference::NotSetUp))
            .map_err(str::to_string),
        store: store.map_err(str::to_string),
        calls: RefCell::new(Vec::new()),
    }
}

#[test]
fn a_key_goes_to_leviath_first_and_to_polywright_s_item_otherwise() {
    let openrouter = entry("openrouter");
    let k = key("sk-or-v1-0123456789");
    let leviath = ops(true, Ok(()), Ok(()));
    let stored = store_key(&leviath, "openrouter", &k);
    assert!(matches!(stored, KeyStored::InLeviath(_)));
    assert_eq!(stored.problem(openrouter), None);
    assert!(stored.errors().is_empty());
    assert_eq!(*leviath.calls.borrow(), ["share"]);

    let not_ready = ops(false, Ok(()), Ok(()));
    let stored = store_key(&not_ready, "openrouter", &k);
    assert_eq!(stored, KeyStored::Own { refused: None });
    assert_eq!(stored.problem(openrouter), None);
    assert_eq!(*not_ready.calls.borrow(), ["store"]);

    let refused = ops(true, Err("lev is gone"), Ok(()));
    let stored = store_key(&refused, "openrouter", &k);
    let said = stored.problem(openrouter).unwrap();
    assert!(
        said.starts_with("Leviath didn’t take your OpenRouter key"),
        "{said}"
    );
    assert!(said.contains("saved for the Project Agent"), "it was saved");
    assert_eq!(stored.errors(), ["lev is gone"]);
    assert_eq!(*refused.calls.borrow(), ["share", "store"]);

    let lost = ops(true, Err("lev is gone"), Err("locked"));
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
fn letting_specialists_use_a_provider_names_it_and_asks_first() {
    assert_eq!(
        let_specialists_use("OpenRouter"),
        "Let specialists use OpenRouter"
    );
    let ask = let_specialists_use_confirm("OpenRouter");
    assert!(ask.starts_with("This adds OpenRouter to the end"), "{ask}");
    assert!(ask.contains("can’t undo"), "{ask}");
    let why = specialists_left_out("OpenRouter");
    assert!(
        why.starts_with("Specialists can’t use OpenRouter yet"),
        "{why}"
    );
    assert!(why.ends_with("OpenRouter isn’t one of them."), "{why}");
}
