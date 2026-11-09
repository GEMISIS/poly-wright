use super::*;
use crate::tests::fixtures::{codex_row, new_user, not_connected, openrouter_row, signed_in};

#[test]
fn a_sign_in_provider_is_offered_by_its_account() {
    let codex = providers::entry("codex").unwrap();
    assert_eq!(sign_in_label(codex), "Sign in with ChatGPT");
}

#[test]
fn a_sign_in_keeps_waiting_until_the_report_shows_it() {
    let mut state = ConnectUi {
        signing_in: Some("codex".to_string()),
        ..ConnectUi::default()
    };
    state.settle(&new_user());
    assert_eq!(state.signing_in.as_deref(), Some("codex"));
    assert!(!state.connected);
    let signed = UserSetup {
        connected: true,
        providers: vec![openrouter_row(not_connected()), codex_row(signed_in())],
        ..new_user()
    };
    state.settle(&signed);
    assert_eq!(state.signing_in, None);
    assert!(state.connected && state.saved);
    assert!(state.key_ready(Some(&signed)));
    state.sign_in_refused("No.".to_string());
    assert_eq!(state.sign_in_refusal.as_deref(), Some("No."));
}

#[test]
fn a_key_not_found_after_saving_leaves_the_card_unconnected() {
    let mut state = ConnectUi {
        saving: Some("openrouter".to_string()),
        ..ConnectUi::default()
    };
    state.settle(&new_user());
    assert_eq!(state.saving, None);
    assert!(!state.connected);
}
