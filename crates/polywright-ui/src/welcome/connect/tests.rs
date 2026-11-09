use super::*;
use crate::model::setup::{SIGN_IN_NOT_SEEN, STOPPED_WAITING};
use crate::tests::fixtures::{codex_row, new_user, not_connected, openrouter_row, signed_in};

#[test]
fn a_sign_in_provider_is_offered_by_its_account() {
    let codex = providers::entry("codex").unwrap();
    assert_eq!(sign_in_label(codex), "Sign in with ChatGPT");
}

#[test]
fn a_sign_in_ends_with_its_grant_or_says_it_cannot_see_it() {
    let mut state = ConnectUi {
        signing_in: Some("codex".to_string()),
        ..ConnectUi::default()
    };
    state.provider_done("openrouter", None, Some(&new_user()));
    assert_eq!(
        state.signing_in.as_deref(),
        Some("codex"),
        "another provider's"
    );
    state.provider_done("codex", None, Some(&new_user()));
    assert_eq!(state.signing_in, None);
    assert_eq!(state.notice.as_deref(), Some(SIGN_IN_NOT_SEEN));
    assert!(!state.connected);
    let signed = UserSetup {
        connected: true,
        providers: vec![openrouter_row(not_connected()), codex_row(signed_in())],
        ..new_user()
    };
    state.signing_in = Some("codex".to_string());
    state.trying();
    state.provider_done("codex", None, Some(&signed));
    assert!(state.connected && state.saved);
    assert_eq!(state.notice, None);
    assert!(state.key_ready(Some(&signed)));
}

#[test]
fn a_sign_in_the_user_stops_waiting_for_can_be_checked_again() {
    let mut state = ConnectUi {
        signing_in: Some("codex".to_string()),
        ..ConnectUi::default()
    };
    state.stop_waiting();
    assert_eq!(state.signing_in, None);
    assert_eq!(state.notice.as_deref(), Some(STOPPED_WAITING));
    state.rechecking = true;
    state.settle();
    assert!(!state.rechecking);
}

#[test]
fn a_note_with_a_saved_key_is_said() {
    let mut state = ConnectUi {
        saving: Some("openrouter".to_string()),
        ..ConnectUi::default()
    };
    let user = crate::tests::fixtures::ready_user();
    state.provider_done(
        "openrouter",
        Some("Leviath refused it.".to_string()),
        Some(&user),
    );
    assert!(state.connected);
    assert_eq!(state.notice.as_deref(), Some("Leviath refused it."));
    state.preferring = Some("openrouter".to_string());
    state.provider_done("openrouter", None, None);
    assert_eq!(state.preferring, None);
    state.provider_refused("acme".to_string(), "No.".to_string());
    assert_eq!(
        state.refusal.as_deref(),
        Some("No."),
        "a key provider by default"
    );
}
