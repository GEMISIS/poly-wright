use polywright_core::setup::{KeyOrigin, ProviderCredential};

use super::*;
use crate::tests::fixtures::{codex_row, openrouter_row, signed_in, stored_key};

#[test]
fn every_origin_reads_as_where_the_key_is() {
    assert_eq!(
        origin_text(&KeyOrigin::LeviathFile),
        "from Leviath’s settings"
    );
    assert_eq!(
        origin_text(&KeyOrigin::LeviathKeychain),
        "from Leviath’s settings"
    );
    assert_eq!(
        origin_text(&KeyOrigin::PolyWrightKeychain),
        "in this computer’s password storage"
    );
    assert_eq!(
        origin_text(&KeyOrigin::Environment("OPENROUTER_API_KEY".to_string())),
        "from OPENROUTER_API_KEY"
    );
}

#[test]
fn every_state_reads_as_a_short_status() {
    let missing = openrouter_row(ProviderCredential::Missing {
        detail: "add one".to_string(),
    });
    assert_eq!(status_text(&missing), "Not connected");
    assert_eq!(
        status_text(&openrouter_row(stored_key())),
        "Connected from Leviath’s settings"
    );
    assert_eq!(
        status_text(&codex_row(signed_in())),
        "Signed in to ChatGPT as me@example.com (Plus)"
    );
    let bare = codex_row(ProviderCredential::Grant {
        account: None,
        plan: None,
    });
    assert_eq!(status_text(&bare), "Signed in to ChatGPT");
    let locked = openrouter_row(ProviderCredential::StoreUnavailable {
        detail: "Unlock your keychain.".to_string(),
    });
    assert_eq!(status_text(&locked), "Unlock your keychain.");
    assert!(!is_connected(&locked.state));
}

#[test]
fn a_provider_outside_the_catalog_is_called_by_its_name() {
    let mut row = codex_row(signed_in());
    row.id = "acme".to_string();
    row.name = "Acme".to_string();
    assert_eq!(account_name(&row), "Acme");
}

#[test]
fn the_found_title_names_the_first_connection_or_none() {
    let key = openrouter_row(stored_key());
    let grant = codex_row(signed_in());
    let none = openrouter_row(ProviderCredential::Missing {
        detail: String::new(),
    });
    assert_eq!(
        found_title(&[key.clone(), grant.clone()]),
        "We found your OpenRouter key"
    );
    assert_eq!(
        found_title(&[none.clone(), grant.clone()]),
        "You’re signed in to ChatGPT"
    );
    assert_eq!(found_title(std::slice::from_ref(&none)), "You’re connected");
    assert_eq!(
        connected_names(&[key, none, grant]),
        ["OpenRouter", "ChatGPT (OpenAI)"]
    );
}

#[test]
fn a_preference_is_named_by_what_polywright_calls_each_provider() {
    let named = preference_details(
        &["openrouter".to_string(), "anthropic".to_string()],
        "ChatGPT",
    );
    assert!(named.contains("it: OpenRouter, Anthropic."), "{named}");
    assert!(named.ends_with("ChatGPT goes at the end, so your own order still comes first."));
    let none = preference_details(&["meta".to_string()], "OpenRouter");
    assert!(none.starts_with("Specialists use providers PolyWright doesn’t offer."));
}
