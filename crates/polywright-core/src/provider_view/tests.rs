use super::*;
use crate::settings::CredentialSource;

fn info(id: &str, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: id.to_string(),
        auth: ProviderAuth::ApiKey,
        configured,
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

fn missing() -> ProviderCredential {
    ProviderCredential::Missing {
        detail: "nothing".to_string(),
    }
}

fn key() -> ProviderCredential {
    ProviderCredential::Key {
        origin: KeyOrigin::LeviathKeychain,
    }
}

fn status(found: Option<KeyOrigin>) -> CredentialStatus {
    CredentialStatus {
        source: CredentialSource::PolyWright,
        found,
        detail: "about Meta".to_string(),
    }
}

#[test]
fn a_view_never_read_knows_no_standing() {
    let view = LeviathView::default();
    assert_eq!(view.standing("openrouter"), ProviderPreference::Unknown);
    let reports = reports(&|_| missing(), "openrouter", &view);
    assert_eq!(reports.legacy_standing, ProviderPreference::Unknown);
    assert!(reports.specialists.is_empty());
    assert_eq!(reports.connected, None);
    let ids: Vec<&str> = reports
        .providers
        .iter()
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(
        ids,
        ["openrouter", "codex"],
        "only shown providers get a row"
    );
    assert!(reports.providers[0].is_default);
    assert!(!reports.providers[1].is_default);
}

#[test]
fn a_left_out_standing_names_no_hidden_provider() {
    let view = LeviathView::of(
        vec![info("openrouter", true), info("meta", true)],
        names(&["meta", "anthropic"]),
    );
    assert_eq!(
        view.standing("openrouter"),
        ProviderPreference::LeftOut {
            preference: names(&["anthropic"])
        }
    );
    assert_eq!(
        view.standing("meta"),
        ProviderPreference::Preferred {
            made_default: false
        }
    );
}

#[test]
fn a_connected_provider_left_out_is_offered_to_specialists() {
    let view = LeviathView::of(
        vec![info("openrouter", true), info("anthropic", true)],
        names(&["anthropic"]),
    );
    let found = |id: &str| match id {
        "openrouter" => key(),
        _ => missing(),
    };
    let reports = reports(&found, "codex", &view);
    assert_eq!(
        reports.specialists,
        vec![SpecialistStanding {
            provider: "openrouter".to_string(),
            name: "OpenRouter".to_string(),
            standing: ProviderPreference::LeftOut {
                preference: names(&["anthropic"])
            },
        }]
    );
    assert_eq!(reports.connected, Some(KeyOrigin::LeviathKeychain));
    assert_eq!(reports.legacy_standing, ProviderPreference::NotSetUp);
    assert!(!reports.providers[0].is_ready_for_specialists);
}

#[test]
fn a_preferred_provider_is_ready_for_specialists() {
    let view = LeviathView::of(vec![info("openrouter", true)], names(&["openrouter"]));
    let reports = reports(&|_| key(), "openrouter", &view);
    assert!(reports.providers[0].is_ready_for_specialists);
    assert!(reports.specialists.is_empty());
}

#[test]
fn a_left_out_provider_with_nothing_found_is_not_offered() {
    let view = LeviathView::of(vec![info("openrouter", true)], names(&["anthropic"]));
    assert!(
        reports(&|_| missing(), "openrouter", &view)
            .specialists
            .is_empty()
    );
}

#[test]
fn a_sign_in_leviath_holds_is_a_grant() {
    let mut view = LeviathView::of(Vec::new(), Vec::new());
    view.states = vec![
        ProviderState {
            provider: "codex".to_string(),
            enabled: true,
            signed_in: true,
            account: Some("me@example.com".to_string()),
            plan: Some("plus".to_string()),
        },
        ProviderState {
            provider: "other".to_string(),
            enabled: true,
            signed_in: false,
            account: None,
            plan: None,
        },
    ];
    let reports = reports(&|_| missing(), "openrouter", &view);
    assert_eq!(
        reports.providers[1].state,
        ProviderCredential::Grant {
            account: Some("me@example.com".to_string()),
            plan: Some("plus".to_string()),
        }
    );
    assert_eq!(reports.connected, Some(KeyOrigin::LeviathFile));
    // What the credential provider found wins over Leviath's state.
    let stored = reports_with_key(&view);
    assert_eq!(stored.providers[1].state, key());
}

fn reports_with_key(view: &LeviathView) -> ProviderReports {
    reports(&|_| key(), "openrouter", view)
}

#[test]
fn a_hidden_provider_counts_as_connected_but_is_never_named() {
    let view = LeviathView::of(vec![info("meta", true)], names(&["meta"]));
    let found = |id: &str| match id {
        "meta" => key(),
        _ => ProviderCredential::StoreUnavailable {
            detail: "locked".to_string(),
        },
    };
    let reports = reports(&found, "openrouter", &view);
    assert_eq!(reports.connected, Some(KeyOrigin::LeviathKeychain));
    let text = format!("{reports:?}").to_lowercase();
    assert!(!text.contains("meta"), "{text}");
    let legacy = reports.legacy_credentials(status(None));
    assert_eq!(legacy.found, Some(KeyOrigin::LeviathKeychain));
    assert_eq!(legacy.detail, "");
    assert_eq!(legacy.source, CredentialSource::PolyWright);
}

fn status_with(found: Option<KeyOrigin>, detail: &str) -> CredentialStatus {
    CredentialStatus {
        source: CredentialSource::PolyWright,
        found,
        detail: detail.to_string(),
    }
}

#[test]
fn legacy_credentials_keep_their_detail_and_say_how_to_connect_only_when_nothing_is_wrong() {
    let view = LeviathView::default();
    let reports = reports(&|_| missing(), "openrouter", &view);
    let found = reports.legacy_credentials(status_with(
        Some(KeyOrigin::PolyWrightKeychain),
        "found in your keychain",
    ));
    assert_eq!(found.found, Some(KeyOrigin::PolyWrightKeychain));
    assert_eq!(
        found.detail, "found in your keychain",
        "the origin hint stays"
    );
    let locked = reports.legacy_credentials(status_with(None, "the keychain is locked"));
    assert_eq!(
        locked.detail, "the keychain is locked",
        "the store's error stays"
    );
    let none = reports.legacy_credentials(status_with(None, ""));
    assert_eq!(none.found, None);
    assert_eq!(none.detail, providers::connect_sentence());
    // A store that refused for a provider is said when the status says
    // nothing.
    let refused = |_: &str| ProviderCredential::StoreUnavailable {
        detail: "locked".to_string(),
    };
    let reports = super::reports(&refused, "openrouter", &view);
    assert_eq!(reports.store_problem.as_deref(), Some("locked"));
    assert_eq!(
        reports.legacy_credentials(status_with(None, "")).detail,
        "locked"
    );
}

#[test]
fn the_legacy_standing_is_the_legacy_provider_s() {
    let view = LeviathView::of(
        vec![info("meta", true), info("openrouter", true)],
        names(&["openrouter"]),
    );
    let reports = reports(&|_| missing(), "openrouter", &view);
    assert_eq!(
        reports.legacy_standing,
        ProviderPreference::LeftOut {
            preference: names(&["openrouter"])
        }
    );
}

#[test]
fn only_shown_providers_are_offered() {
    assert_eq!(
        offered("openrouter").map(|entry| entry.id),
        Some("openrouter")
    );
    assert!(offered("meta").is_none());
    assert!(offered("anthropic").is_none());
    assert!(signs_in("codex"));
    assert!(!signs_in("openrouter"));
    assert!(!signs_in("meta"));
}
